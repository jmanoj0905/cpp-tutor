//! Loading a recording: the executable's DWARF model and symbols at the
//! run's load bias, and the seed image the trace store starts from.
//!
//! ```ignore
//! let p = Program::load(&exe, &log)?;
//! let trace = p.trace(&log)?;
//! ```

use crate::dwarf::{seed_segments, DwarfError, DwarfModel, SeedImage};
use crate::frames::Symbols;
use crate::store::{IndexError, Trace};
use std::fmt;
use tracelog::{LogReader, Record};

/// How many leading STEP ips the bias fallback looks at.
const BIAS_IPS: usize = 64;

#[derive(Debug)]
pub enum LoadError {
    Dwarf(DwarfError),
    Index(IndexError),
    /// No log header load base and the ips fit two biases equally well.
    NoLoadBias,
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Dwarf(e) => write!(f, "dwarf: {e}"),
            LoadError::Index(e) => write!(f, "log: {e}"),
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
}

impl Program {
    /// Loads `exe` at the bias of the run that wrote `log`:
    /// [`DwarfModel::resolve_load_bias`] over the header's `load_base` and
    /// the first STEP ips.
    pub fn load(exe: &[u8], log: &[u8]) -> Result<Program, LoadError> {
        let mut model = DwarfModel::load(exe)?;
        // Header and the first STEP ips only: no full index.
        let r = LogReader::new(log).map_err(IndexError::from)?;
        let base = r.header().load_base;
        let ips: Vec<u64> = r
            .records()
            .filter_map(|rec| match rec {
                Record::Step { ip, .. } => Some(ip),
                _ => None,
            })
            .take(BIAS_IPS)
            .collect();
        let bias = model
            .resolve_load_bias(base, &ips)
            .ok_or(LoadError::NoLoadBias)?;
        model.set_load_bias(bias);
        let syms = Symbols::load(exe, bias)?;
        let seed = seed_segments(exe, bias)?;
        Ok(Program {
            model,
            syms,
            seed,
            bias,
        })
    }

    /// Indexes `log` over this program's seed image.
    pub fn trace<'l>(&self, log: &'l [u8]) -> Result<Trace<'l>, IndexError> {
        Trace::index_with_seed(log, &self.seed.segments())
    }
}
