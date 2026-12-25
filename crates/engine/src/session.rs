//! Owned facade over one recording for the desktop player.

use crate::analysis::Analyses;
use crate::decode::{Inputs, StepDecoder};
use crate::frames::{CallSites, FrameId};
use crate::model::{CellArena, VisualMemory};
use crate::program::{LoadError, Program};
use crate::steps::{self, Event, FrameKey, Label, StepRow};
use crate::store::{IndexError, Trace};
use runner::Recording;

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use yoke::Yoke;

type OwnedTrace = Yoke<Trace<'static>, Arc<[u8]>>;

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
/// The trace borrows its immutable log cart through `Yoke`; this keeps the
/// lifetime relationship safe without pinning a self-reference. All other
/// state is owned. The type is consequently movable between worker threads.
pub struct Session {
    trace: OwnedTrace,
    stdout: String,
    stdout_ends: Vec<usize>,
    program: Program,
    sites: CallSites,
    rows: crate::blocks::Blocks<SessionRow>,
    label: Option<String>,
    source: String,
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
        let log: Arc<[u8]> = read_bytes(&rec.log)?.into();
        let exe = read_bytes(&rec.exe)?;
        let program = Program::loader(&exe)?.load(&log, true)?;
        let seed_segments = program.seed.segments();
        let trace: OwnedTrace = Yoke::try_attach_to_cart(log, |log| {
            Trace::index_with_seed(log, &seed_segments).map_err(SessionError::Index)
        })?;
        let sites = CallSites::build(trace.get(), &program.syms);
        let (rows, label) = steps::stream::collect(
            Inputs {
                trace: trace.get(),
                model: &program.model,
                syms: &program.syms,
                sites: &sites,
            },
            &source,
            rec.end_error.as_deref(),
            rec.limits,
            rec.stopped,
        );
        // Decode each distinct stdout range once. Rows may revisit an earlier
        // prefix, so index in byte order and store only valid string offsets.
        let mut stdout = String::new();
        let mut stdout_ends = vec![0; rows.len()];
        let mut order: Vec<_> = (0..rows.len()).collect();
        order.sort_unstable_by_key(|&i| rows[i].stdout_len);
        let mut consumed = 0;
        for i in order {
            let bytes = trace.get().stdout_at(rows[i].raw as usize);
            if bytes.len() > consumed {
                stdout.push_str(&String::from_utf8_lossy(&bytes[consumed..]));
                consumed = bytes.len();
            }
            stdout_ends[i] = stdout.len();
        }
        let label = label.map(Label::message);
        Ok(Session {
            trace,
            stdout,
            stdout_ends,
            program,
            sites,
            rows,
            label,
            source,
            decoder: Mutex::new(StepDecoder::default()),
            analyses: OnceLock::new(),
        })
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
        let pc = self.trace.get().step(raw).ip;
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
        let trace = self.trace.get();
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
        &self.stdout[..self.stdout_ends[i]]
    }

    pub fn error_at(&self, i: usize) -> Option<&str> {
        self.rows[i].error.as_deref()
    }

    /// Decode one row into the caller's reusable arena.
    pub fn model_at(&self, i: usize, arena: &mut CellArena) -> VisualMemory {
        let row = self.rows[i].borrowed();
        self.decoder
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .decode_row(
                Inputs {
                    trace: self.trace.get(),
                    model: &self.program.model,
                    syms: &self.program.syms,
                    sites: &self.sites,
                },
                &row,
                arena,
            )
    }

    pub(crate) fn trace(&self) -> &Trace<'_> {
        self.trace.get()
    }

    /// A new frame, a snapped prologue or a lexical scope transition can
    /// expose new tables even when the backing bytes did not change.
    pub(crate) fn same_scope(&self, i: usize) -> bool {
        let (a, b) = (self.row(i - 1), self.row(i));
        if a.frames.len() != b.frames.len() || a.raw > b.raw {
            return false;
        }
        let model = &self.program.model;
        a.frames
            .iter()
            .zip(b.frames.iter())
            .enumerate()
            .all(|(depth, (x, y))| {
                if x.frame_id != y.frame_id || x.func != y.func {
                    return false;
                }
                let Some(func) = x.func else { return false };
                let ar = a.frame_source.get(depth).copied().unwrap_or(a.raw);
                let br = b.frame_source.get(depth).copied().unwrap_or(b.raw);
                if ar == br {
                    return true;
                }
                if ar != a.raw || br != b.raw {
                    return false;
                }
                let first = self.trace().step(ar as usize);
                let next = self.trace().step(br as usize);
                first.sp == next.sp
                    && first.fp == next.fp
                    && model
                        .vars_in_scope(func, first.ip)
                        .map(std::ptr::from_ref)
                        .eq(model.vars_in_scope(func, next.ip).map(std::ptr::from_ref))
            })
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
