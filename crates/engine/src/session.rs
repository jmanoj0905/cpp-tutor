//! Owned facade over one recording for the desktop player.

use crate::analysis::Analyses;
use crate::decode::{Inputs, StepDecoder};
use crate::frames::{CallSites, FrameId};
use crate::model::{CellArena, VisualMemory};
use crate::program::{LoadError, Program};
use crate::steps::{Event, FrameKey, Label, StepRow};
use crate::store::{IndexError, Trace};
use runner::Recording;

use std::borrow::Cow;
use std::fmt;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use crate::{blocks::Blocks, output::Output, LiveSession};

/// An owned frame key retained by [`SessionRow`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionFrameKey {
    pub func: Option<crate::dwarf::FuncId>,
    pub name: Arc<str>,
    pub frame_id: FrameId,
    pub line: i32,
}

/// The outer frames are commonly identical for an entire invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameStack {
    pub(crate) callers: Arc<[SessionFrameKey]>,
    pub(crate) top: SessionFrameKey,
}

impl FrameStack {
    pub fn len(&self) -> usize {
        self.callers.len() + 1
    }
    pub fn is_empty(&self) -> bool {
        false
    }
    pub fn last(&self) -> Option<&SessionFrameKey> {
        Some(&self.top)
    }
    pub fn get(&self, i: usize) -> Option<&SessionFrameKey> {
        if i == self.callers.len() {
            Some(&self.top)
        } else {
            self.callers.get(i)
        }
    }
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &SessionFrameKey> {
        self.callers.iter().chain(std::iter::once(&self.top))
    }
}
impl std::ops::Index<usize> for FrameStack {
    type Output = SessionFrameKey;
    fn index(&self, i: usize) -> &Self::Output {
        self.get(i).unwrap()
    }
}

/// Only a call's top frame can have a different source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameSources {
    pub(crate) raw: u32,
    pub(crate) top: u32,
    pub(crate) depth: usize,
}
impl FrameSources {
    pub fn get(&self, i: usize) -> Option<&u32> {
        (i < self.depth).then(|| {
            if i + 1 == self.depth {
                &self.top
            } else {
                &self.raw
            }
        })
    }
    pub fn iter(&self) -> impl Iterator<Item = &u32> {
        (0..self.depth).map(|i| &self[i])
    }
}
impl std::ops::Index<usize> for FrameSources {
    type Output = u32;
    fn index(&self, i: usize) -> &u32 {
        self.get(i).unwrap()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRow {
    pub raw: u32,
    pub line: i32,
    pub event: Event,
    pub frames: FrameStack,
    pub frame_source: FrameSources,
    pub ret_value: Option<i32>,
    pub error: Option<String>,
    pub stdout_len: u32,
}

impl SessionRow {
    pub fn borrowed(&self) -> StepRow<'_> {
        self.with_names(|name| name)
    }
    pub(crate) fn with_names<'a, 'b>(
        &'a self,
        mut name: impl FnMut(&'a str) -> &'b str,
    ) -> StepRow<'b> {
        StepRow {
            raw: self.raw,
            line: self.line,
            event: self.event,
            frames: self
                .frames
                .iter()
                .map(|f| FrameKey {
                    func: f.func,
                    name: name(&f.name),
                    frame_id: f.frame_id,
                    line: f.line,
                })
                .collect(),
            frame_source: self.frame_source.iter().copied().collect(),
            ret_value: self.ret_value,
            error: self.error.clone(),
            stdout_len: self.stdout_len,
        }
    }
}

/// Why a recording could not be opened as a visualizer session.
#[derive(Debug)]
pub enum SessionError {
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    CompileError(String),
    Load(LoadError),
    Index(IndexError),
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SessionError::Io { path, source } => write!(f, "{}: {source}", path.display()),
            SessionError::CompileError(message) => write!(f, "compile error: {message}"),
            SessionError::Load(e) => write!(f, "{e}"),
            SessionError::Index(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for SessionError {}

impl From<LoadError> for SessionError {
    fn from(value: LoadError) -> Self {
        Self::Load(value)
    }
}

impl From<IndexError> for SessionError {
    fn from(value: IndexError) -> Self {
        Self::Index(value)
    }
}

/// Indexed recording plus the state needed to decode any visible row.
///
pub struct Session {
    trace: Trace<'static>,
    stdout: OnceLock<String>,
    output: Output,
    revision: u64,
    is_final: bool,
    program: Arc<Program>,
    sites: CallSites,
    rows: Blocks<SessionRow>,
    label: Option<String>,
    source: Arc<str>,
    decoder: Mutex<StepDecoder>,
    analyses: OnceLock<Analyses>,
}

impl Session {
    /// Read, index, and prepare a recorder result.
    pub fn open(rec: &Recording) -> Result<Session, SessionError> {
        if let Some(error) = &rec.compile_error {
            return Err(SessionError::CompileError(error.message.clone()));
        }
        let source_path = source_path(&rec.dir).ok_or_else(|| SessionError::Io {
            path: rec.dir.clone(),
            source: std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "recording has no source file",
            ),
        })?;
        let source = read_text(&source_path)?;
        let log = fs::File::open(&rec.log).map_err(|source| SessionError::Io {
            path: rec.log.clone(),
            source,
        })?;
        let files = Arc::new(runner::LiveFiles {
            exe: read_bytes(&rec.exe)?,
            log,
        });
        LiveSession::new(source.into(), files, rec.limits).finish(rec)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        source: Arc<str>,
        program: Arc<Program>,
        trace: Trace<'static>,
        sites: CallSites,
        rows: Blocks<SessionRow>,
        output: Output,
        label: Option<Label>,
        revision: u64,
        is_final: bool,
    ) -> Self {
        Self {
            source,
            program,
            trace,
            sites,
            rows,
            output,
            label: label.map(Label::message),
            revision,
            is_final,
            stdout: OnceLock::new(),
            decoder: Mutex::new(StepDecoder::default()),
            analyses: OnceLock::new(),
        }
    }

    pub fn is_final(&self) -> bool {
        self.is_final
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Opening a recording and seeking through memory never start analyses.
    pub fn analyses(&self) -> &Analyses {
        self.analyses.get_or_init(Analyses::default)
    }

    pub fn rows(&self) -> usize {
        self.rows.len()
    }

    pub fn row(&self, i: usize) -> &SessionRow {
        &self.rows[i]
    }

    /// The row of the `occurrence`-th (1-based) visible point with this line
    /// and event, in trace order.
    pub fn find_point(&self, line: i32, event: Event, occurrence: usize) -> Option<usize> {
        let n = occurrence.checked_sub(1)?;
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.line == line && r.event == event)
            .nth(n)
            .map(|(i, _)| i)
    }

    /// DWARF formal parameters for a visible frame, in declaration order.
    /// Uses the frame's source raw step so a call row observes the callee's
    /// entry location after `fix_call_frames`.
    pub fn parameter_names(&self, step: usize, depth: usize) -> Vec<String> {
        let Some(frame) = self.rows.get(step).and_then(|row| row.frames.get(depth)) else {
            return Vec::new();
        };
        let Some(func) = frame.func else {
            return Vec::new();
        };
        let row = &self.rows[step];
        let raw = row.frame_source.get(depth).copied().unwrap_or(row.raw) as usize;
        let pc = self.trace.step(raw).ip;
        self.program
            .model
            .vars_in_scope(func, pc)
            .filter(|var| var.is_param)
            .map(|var| self.program.model.name(var.name).to_owned())
            .collect()
    }

    /// Fast path for fully defined int parameters. Other types, missing
    /// locations and partially initialized slots use the full visual decoder.
    pub(crate) fn integer_parameters(
        &self,
        step: usize,
        depth: usize,
        names: &[String],
    ) -> Option<Vec<i32>> {
        use crate::{
            frames::{frames_at, innermost_at},
            memory::Access,
        };
        let row = self.row(step);
        let raw = row.frame_source.get(depth).copied().unwrap_or(row.raw) as usize;
        let trace = &self.trace;
        let mem = trace.seek(raw);
        let model = &self.program.model;
        let key = row.frames.get(depth)?;
        // fix_call_frames only substitutes a callee at the same stack depth.
        // For an outer frame we still need to unwind from the instruction.
        let frame = if depth + 1 == row.frames.len() {
            innermost_at(
                trace,
                model,
                &self.program.syms,
                &self.sites,
                raw,
                &mem,
                key.frame_id.depth,
            )?
        } else {
            frames_at(trace, model, &self.program.syms, &self.sites, raw, &mem)
                .into_iter()
                .nth(depth)?
        };
        if frame.frame_id != key.frame_id || frame.func != key.func {
            return None;
        }
        names
            .iter()
            .map(|name| {
                let v = frame
                    .vars
                    .iter()
                    .find(|v| v.var.is_param && v.name == name)?;
                if model.type_name(v.var.ty) != "int" {
                    return None;
                }
                let mut bytes = [0u8; 4];
                (mem.read(v.addr?, &mut bytes) == Access::Ok).then(|| i32::from_le_bytes(bytes))
            })
            .collect()
    }

    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    pub fn stdout_at(&self, i: usize) -> &str {
        let end = self.output_len(i);
        let all = self.stdout.get_or_init(|| {
            self.output.range(
                &self.trace,
                self.row(self.rows() - 1).stdout_len,
                0..usize::MAX,
            )
        });
        &all[..end]
    }

    pub fn output_len(&self, row: usize) -> usize {
        self.output.len(self.row(row).stdout_len)
    }
    /// UTF-8 byte offsets in the lossy text. Clamp to this row and omit
    /// incomplete characters at either edge.
    pub fn output_range(&self, row: usize, bytes: Range<usize>) -> Cow<'_, str> {
        Cow::Owned(
            self.output
                .range(&self.trace, self.row(row).stdout_len, bytes),
        )
    }
    /// Zero-based lines. Empty output and a trailing newline have an empty last line.
    pub fn output_line_count(&self, row: usize) -> usize {
        self.output.lines(self.row(row).stdout_len)
    }
    pub fn output_line_start(&self, row: usize, line: usize) -> Option<usize> {
        self.output
            .line_start(&self.trace, self.row(row).stdout_len, line)
    }

    pub fn error_at(&self, i: usize) -> Option<&str> {
        self.rows[i].error.as_deref()
    }

    /// Decode one row into the caller's reusable arena.
    pub fn model_at(&self, i: usize, arena: &mut CellArena) -> VisualMemory {
        self.decode_with(
            i,
            &mut self.decoder.lock().unwrap_or_else(|p| p.into_inner()),
            arena,
        )
    }

    /// Use a caller-owned decoder for work independent of model_at.
    pub fn decode_with(
        &self,
        i: usize,
        decoder: &mut StepDecoder,
        arena: &mut CellArena,
    ) -> VisualMemory {
        decoder.decode_row(
            Inputs {
                trace: &self.trace,
                model: &self.program.model,
                syms: &self.program.syms,
                sites: &self.sites,
            },
            &self.row(i).borrowed(),
            arena,
        )
    }

    pub fn trace(&self) -> &Trace<'_> {
        &self.trace
    }

    /// [`Self::decode_with`] from memory that already stands at the row's
    /// raw step.
    pub(crate) fn decode_from(
        &self,
        i: usize,
        mem: &crate::memory::MemoryView,
        decoder: &mut StepDecoder,
        arena: &mut CellArena,
    ) -> VisualMemory {
        decoder.decode_row_from(
            Inputs {
                trace: &self.trace,
                model: &self.program.model,
                syms: &self.program.syms,
                sites: &self.sites,
            },
            &self.row(i).borrowed(),
            mem,
            arena,
        )
    }

    /// Whether rows `i` and `j` show the same variables of the same frames,
    /// each read from its own row's step. A new frame, a snapped prologue or
    /// a lexical scope transition can expose new tables even when the
    /// backing bytes did not change. An outer frame's scope is fixed by its
    /// return address, which is memory.
    pub(crate) fn same_scope_between(&self, i: usize, j: usize) -> bool {
        let (a, b) = (self.row(i), self.row(j));
        let same_frame =
            |x: &SessionFrameKey, y: &SessionFrameKey| x.frame_id == y.frame_id && x.func == y.func;
        let (x, y) = (&a.frames, &b.frames);
        let callers = Arc::ptr_eq(&x.callers, &y.callers)
            || x.callers.len() == y.callers.len()
                && x.callers
                    .iter()
                    .zip(y.callers.iter())
                    .all(|(x, y)| same_frame(x, y));
        if !callers || !same_frame(&x.top, &y.top) {
            return false;
        }
        let Some(func) = x.top.func else { return false };
        let first = self.trace.step(a.raw as usize);
        let next = self.trace.step(b.raw as usize);
        let vars = |pc| {
            self.program
                .model
                .vars_in_scope(func, pc)
                .map(std::ptr::from_ref)
        };
        first.sp == next.sp
            && first.fp == next.fp
            && (first.ip == next.ip || vars(first.ip).eq(vars(next.ip)))
    }

    pub(crate) fn same_scope(&self, i: usize) -> bool {
        self.same_scope_between(i - 1, i)
    }

    pub fn source(&self) -> &str {
        &self.source
    }
}

fn source_path(dir: &Path) -> Option<PathBuf> {
    ["usercode.cpp", "usercode.c"]
        .into_iter()
        .map(|name| dir.join(name))
        .find(|path| path.is_file())
}

fn read_bytes(path: &Path) -> Result<Vec<u8>, SessionError> {
    fs::read(path).map_err(|source| SessionError::Io {
        path: path.to_owned(),
        source,
    })
}

fn read_text(path: &Path) -> Result<String, SessionError> {
    fs::read_to_string(path).map_err(|source| SessionError::Io {
        path: path.to_owned(),
        source,
    })
}
