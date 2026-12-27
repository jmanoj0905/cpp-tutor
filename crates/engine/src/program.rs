//! Loading a recording: the executable's DWARF model and symbols at the
//! run's load bias, and the seed image the trace store starts from.
//!
//! ```text
//! let p = Program::load(&exe, &log)?;
//! let trace = p.trace(&log)?;
//! ```

use crate::dwarf::{needs_libstdcxx, seed_segments, DwarfError, DwarfModel, SeedImage};
use crate::frames::Symbols;
use crate::store::{IndexError, Trace};
use std::fmt;
use tracelog::{LogReader, Parsed, PrefixCursor, Record};

/// How many leading STEP ips the bias fallback looks at.
const BIAS_IPS: usize = 64;

#[derive(Debug)]
pub enum LoadError {
    Dwarf(DwarfError),
    Index(IndexError),
    /// No log header load base and the ips fit two biases equally well.
    NoLoadBias,
    /// Additional complete STEPs required unless the producer signals EOF.
    NeedMoreIps(usize),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Dwarf(e) => write!(f, "dwarf: {e}"),
            LoadError::Index(e) => write!(f, "log: {e}"),
            LoadError::NeedMoreIps(n) => write!(
                f,
                "waiting for {n} more instruction addresses or end of recording"
            ),
            LoadError::NoLoadBias => write!(f, "cannot determine the executable's load bias"),
        }
    }
}

impl std::error::Error for LoadError {}

impl From<DwarfError> for LoadError {
    fn from(e: DwarfError) -> Self {
        LoadError::Dwarf(e)
    }
}

impl From<IndexError> for LoadError {
    fn from(e: IndexError) -> Self {
        LoadError::Index(e)
    }
}

/// An executable prepared for one recording of it.
pub struct Program {
    pub model: DwarfModel,
    pub syms: Symbols,
    pub seed: SeedImage,
    pub bias: u64,
    /// The library's own block is made before `main` then.
    pub(crate) needs_libstdcxx: bool,
}

impl Program {
    /// Loads `exe` at the bias of the run that wrote `log`:
    /// [`DwarfModel::resolve_load_bias`] over the header's `load_base` and
    /// the first STEP ips, of which a complete `log` may have only a few.
    pub fn load(exe: &[u8], log: &[u8]) -> Result<Program, LoadError> {
        Self::loader(exe)?.load(log, true)
    }

    pub fn loader(exe: &[u8]) -> Result<ProgramLoader<'_>, LoadError> {
        Ok(ProgramLoader {
            exe,
            state: LoaderState::new(exe)?,
        })
    }

    /// Indexes `log` over this program's seed image.
    pub fn trace<'l>(&self, log: &'l [u8]) -> Result<Trace<'l>, IndexError> {
        Trace::index_with_seed(log, &self.seed.segments())
    }
}

/// Supply successive prefixes of one log. The DWARF model and sample are
/// retained across NeedMoreIps. A successful load consumes the model.
pub struct ProgramLoader<'e> {
    exe: &'e [u8],
    state: LoaderState,
}

impl ProgramLoader<'_> {
    pub fn load(&mut self, log: &[u8], eof: bool) -> Result<Program, LoadError> {
        self.state.load(self.exe, log, eof)
    }
}

pub(crate) struct LoaderState {
    model: Option<DwarfModel>,
    cursor: PrefixCursor,
    ips: [u64; BIAS_IPS],
    count: usize,
}

impl LoaderState {
    pub fn new(exe: &[u8]) -> Result<Self, LoadError> {
        Ok(Self {
            model: Some(DwarfModel::load(exe)?),
            cursor: PrefixCursor::new(),
            ips: [0; BIAS_IPS],
            count: 0,
        })
    }
    pub fn load(&mut self, exe: &[u8], log: &[u8], eof: bool) -> Result<Program, LoadError> {
        let reader = LogReader::new(log).map_err(IndexError::from)?;
        let base = reader.header().load_base;
        let model = self.model.as_ref().ok_or(LoadError::NoLoadBias)?;
        if base == 0 && model.is_pie() {
            while self.count < BIAS_IPS {
                let bytes = log
                    .get(self.cursor.offset() as usize..)
                    .ok_or(IndexError::NonContiguous)?;
                match self.cursor.push(bytes) {
                    Ok(Parsed::Record(Record::Step { ip, .. })) => {
                        self.ips[self.count] = ip;
                        self.count += 1;
                    }
                    Ok(Parsed::NeedMore { .. }) if !eof => {
                        return Err(LoadError::NeedMoreIps(BIAS_IPS - self.count))
                    }
                    Ok(Parsed::Record(Record::MaxSteps | Record::End { .. }))
                    | Ok(Parsed::NeedMore { .. })
                    | Err(_) => break,
                    _ => {}
                }
            }
        }
        let bias = model
            .resolve_load_bias(base, &self.ips[..self.count])
            .ok_or(LoadError::NoLoadBias)?;
        let syms = Symbols::load(exe, bias)?;
        let seed = seed_segments(exe, bias)?;
        let mut model = self.model.take().unwrap();
        model.set_load_bias(bias);
        Ok(Program {
            model,
            syms,
            seed,
            bias,
            needs_libstdcxx: needs_libstdcxx(exe),
        })
    }
}
