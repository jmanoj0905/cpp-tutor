//! Owned facade over one recording for the desktop player.

use crate::analysis::{calls::CallResult, Analyses};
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
    pub location: crate::steps::FrameLocation,
    pub func: Option<crate::dwarf::FuncId>,
    pub name: Arc<str>,
    pub frame_id: FrameId,
    pub line: i32,
}

/// A row's frames, outermost first. The callers are kept in pieces that rows
/// share: they are commonly identical for an entire invocation, and differ
/// only at the inner end when the depth changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameStack {
    /// Full pieces, but for the last.
    callers: Arc<[Arc<[SessionFrameKey]>]>,
    pub(crate) top: SessionFrameKey,
}

const PIECE: usize = 64;

impl FrameStack {
    /// The stack of `len` frames whose first `same` are `prev`'s; `own`
    /// makes the others.
    pub(crate) fn new(
        prev: Option<&FrameStack>,
        same: usize,
        len: usize,
        mut own: impl FnMut(usize) -> SessionFrameKey,
    ) -> Self {
        let n = len - 1;
        let same = same.min(n);
        let callers = match prev {
            Some(p) if same == n && p.len() == len => p.callers.clone(),
            _ => (0..n.div_ceil(PIECE))
                .map(|k| {
                    let (lo, hi) = (k * PIECE, ((k + 1) * PIECE).min(n));
                    let old = prev.filter(|_| lo < same);
                    match old.and_then(|p| p.callers.get(k)) {
                        Some(piece) if hi <= same && piece.len() == hi - lo => piece.clone(),
                        _ => (lo..hi)
                            .map(|i| match old {
                                Some(p) if i < same => p[i].clone(),
                                _ => own(i),
                            })
                            .collect(),
                    }
                })
                .collect(),
        };
        FrameStack {
            callers,
            top: own(n),
        }
    }

    /// The innermost caller.
    pub(crate) fn caller(&self) -> Option<&SessionFrameKey> {
        self.callers.last()?.last()
    }

    /// How many outermost frames are the same as `other`'s, as far as shared
    /// storage tells: at least this many.
    pub(crate) fn shared(&self, other: &FrameStack) -> usize {
        if Arc::ptr_eq(&self.callers, &other.callers) {
            return self.len() - 1;
        }
        self.callers
            .iter()
            .zip(other.callers.iter())
            .take_while(|(a, b)| Arc::ptr_eq(a, b))
            .map(|(a, _)| a.len())
            .sum()
    }

    /// How many outermost frames of both are the same callers, still in the
    /// same calls. Neither's top frame counts.
    pub(crate) fn same_callers(&self, other: &FrameStack) -> usize {
        let most = self.len().min(other.len()) - 1;
        let known = self.shared(other);
        (known..most).find(|&i| self[i] != other[i]).unwrap_or(most)
    }

    pub fn len(&self) -> usize {
        self.callers
            .split_last()
            .map_or(1, |(last, full)| full.len() * PIECE + last.len() + 1)
    }
    pub fn is_empty(&self) -> bool {
        false
    }
    pub fn last(&self) -> Option<&SessionFrameKey> {
        Some(&self.top)
    }
    pub fn get(&self, i: usize) -> Option<&SessionFrameKey> {
        match self.callers.get(i / PIECE).and_then(|p| p.get(i % PIECE)) {
            None if i + 1 == self.len() => Some(&self.top),
            caller => caller,
        }
    }
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &SessionFrameKey> {
        let callers = self.callers.iter().flat_map(|p| p.iter());
        callers.chain(std::iter::once(&self.top))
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
        name: impl FnMut(&'a str) -> &'b str,
    ) -> StepRow<'b> {
        self.inner_with_names(0, name)
    }
    /// The row with all but its `outside` outermost frames.
    fn inner_with_names<'a, 'b>(
        &'a self,
        outside: usize,
        mut name: impl FnMut(&'a str) -> &'b str,
    ) -> StepRow<'b> {
        let inner = outside..self.frames.len();
        StepRow {
            raw: self.raw,
            line: self.line,
            event: self.event,
            frames: inner
                .clone()
                .map(|i| &self.frames[i])
                .map(|f| FrameKey {
                    location: f.location,
                    func: f.func,
                    name: name(&f.name),
                    frame_id: f.frame_id,
                    line: f.line,
                })
                .collect(),
            frame_source: inner.map(|i| self.frame_source[i]).collect(),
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
    /// Recorded at the old site's limits, to be compared with it.
    as_site: bool,
    program: Arc<Program>,
    sites: CallSites,
    rows: Blocks<SessionRow>,
    label: Option<String>,
    source: Arc<str>,
    /// The source lines that belong to a return statement.
    returning: OnceLock<Vec<bool>>,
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
        as_site: bool,
    ) -> Self {
        Self {
            source,
            program,
            trace,
            sites,
            rows,
            output,
            label: label.map(if as_site {
                Label::message
            } else {
                Label::plain
            }),
            revision,
            is_final,
            as_site,
            stdout: OnceLock::new(),
            returning: OnceLock::new(),
            decoder: Mutex::new(StepDecoder::default()),
            analyses: OnceLock::new(),
        }
    }

    /// Whether the analyses answer as the old site's did, for the gates.
    pub fn as_site(&self) -> bool {
        self.as_site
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
        self.parameters_of(func, raw)
    }
    fn parameters_of(&self, func: crate::dwarf::FuncId, raw: usize) -> Vec<String> {
        let model = &self.program.model;
        model
            .vars_in_scope(func, self.trace.step(raw).ip)
            .filter(|var| var.is_param)
            .map(|var| model.name(var.name).to_owned())
            .collect()
    }

    /// The raw step where the body of the call that entered at row `step`
    /// begins, its parameters in place; none if that was not recorded by
    /// row `last`.
    pub(crate) fn body_step(&self, step: usize, depth: usize, last: usize) -> Option<usize> {
        let row = self.row(step);
        if depth + 1 != row.frames.len() {
            return None;
        }
        crate::frames::body_step(
            &self.trace,
            &self.program.syms,
            step.checked_sub(1).map(|i| self.row(i).raw as usize),
            row.raw as usize,
            self.row(last).raw as usize,
        )
    }
    /// The parameters in scope at raw step `raw` of the frame at `depth` of
    /// row `step`.
    pub(crate) fn parameters_at(&self, step: usize, depth: usize, raw: usize) -> Vec<String> {
        let func = self.row(step).frames.get(depth).and_then(|f| f.func);
        func.map_or(Vec::new(), |f| self.parameters_of(f, raw))
    }
    /// That frame alone, decoded from raw step `raw`.
    pub(crate) fn frame_at(
        &self,
        step: usize,
        depth: usize,
        raw: usize,
        arena: &mut CellArena,
    ) -> VisualMemory {
        let r = self.row(step);
        let mem = self.trace.seek(raw);
        let mut row = StepRow {
            raw: raw as u32,
            line: r.line,
            event: Event::StepLine,
            ret_value: None,
            error: None,
            stdout_len: r.stdout_len,
            frames: Default::default(),
            frame_source: Default::default(),
        };
        let inp = Inputs {
            trace: &self.trace,
            model: &self.program.model,
            syms: &self.program.syms,
            sites: &self.sites,
        };
        let f = &r.frames[depth];
        let at = crate::frames::innermost_at(
            inp.trace,
            inp.model,
            inp.syms,
            inp.sites,
            raw,
            &mem,
            f.frame_id.depth,
        );
        row.frames.push(match &at {
            Some(at) => at.into(),
            None => FrameKey {
                location: f.location,
                func: f.func,
                name: &f.name,
                frame_id: f.frame_id,
                line: f.line,
            },
        });
        row.frame_source.push(raw as u32);
        let mut decoder = self.decoder.lock().unwrap_or_else(|p| p.into_inner());
        decoder.decode_indexed(inp, &row, &mem, arena, true, false)
    }

    /// Whether the frame's first parameter is the `this` of C++.
    pub(crate) fn has_implicit_object(&self, step: usize, depth: usize) -> bool {
        let row = &self.rows[step];
        let Some(func) = row.frames.get(depth).and_then(|f| f.func) else {
            return false;
        };
        let raw = row.frame_source.get(depth).copied().unwrap_or(row.raw) as usize;
        let mut vars = self
            .program
            .model
            .vars_in_scope(func, self.trace.step(raw).ip);
        vars.find(|v| v.is_param).is_some_and(|v| v.is_artificial)
    }

    /// What the call on top of the stack gave back at `step`, the last it
    /// ran. `ran_return` says whether it reached a return statement: one
    /// that ran off its end leaves something meaningless in the register.
    pub(crate) fn call_result(&self, step: usize, ran_return: bool) -> CallResult {
        let row = self.row(step);
        let Some(func) = row.frames.top.func else {
            return CallResult::Unknown;
        };
        let model = &self.program.model;
        let ty = model.func(func).ret;
        let core = model.strip_typedefs(ty);
        // The definition of an `auto` function that returns nothing has no
        // type of its own, only the declaration's.
        if matches!(model.ty(core), crate::dwarf::Type::Void)
            || matches!(model.type_name(core), "auto" | "decltype(auto)")
        {
            return CallResult::Void;
        }
        let last = self.trace.step(row.raw as usize);
        // One that threw never came to its `ret`.
        let returned = last.flags & tracelog::format::FLAG_RET != 0;
        (returned && ran_return)
            .then(|| crate::decode::returned_value(model, ty, last.ret_reg))
            .flatten()
            .map_or(CallResult::Unknown, CallResult::Value)
    }

    /// Whether the source line is part of a return statement. One that
    /// spans lines may run on its last line only.
    pub(crate) fn line_returns(&self, line: i32) -> bool {
        self.returning
            .get_or_init(|| {
                let part = |c: char| c.is_alphanumeric() || c == '_';
                let mut open = false;
                let lines = self.source.split('\n').map(|line| {
                    let code = line.split("//").next().unwrap_or(line);
                    let last = code.split(|c| !part(c)).rfind(|w| *w == "return");
                    let from = last.map(|w| w.as_ptr() as usize - code.as_ptr() as usize);
                    let found = open || from.is_some();
                    open = found && !code[from.unwrap_or(0)..].contains(';');
                    found
                });
                lines.collect()
            })
            .get((line as usize).wrapping_sub(1))
            .is_some_and(|&r| r)
    }

    /// The parameters `names` of the call on top of the stack at `step`, as
    /// they are at raw step `raw`. `None` when that takes the decoder.
    pub(crate) fn briefs_at(
        &self,
        step: usize,
        depth: usize,
        raw: usize,
        names: &[String],
    ) -> Option<Vec<crate::decode::brief::Brief>> {
        let row = self.row(step);
        let (trace, model) = (&self.trace, &self.program.model);
        let key = row.frames.get(depth)?;
        if depth + 1 != row.frames.len() {
            return None;
        }
        let mem = trace.seek(raw);
        let frame = crate::frames::innermost_at(
            trace,
            model,
            &self.program.syms,
            &self.sites,
            raw,
            &mem,
            key.frame_id.depth,
        )?;
        if frame.func != key.func {
            return None;
        }
        let value = |name: &String| {
            let mut vars = frame.vars.iter();
            let v = vars.find(|v| v.var.is_param && v.name == name)?;
            crate::decode::brief::brief(model, &mem, v.var.ty, v.addr?)
        };
        let unknown = || crate::decode::brief::Brief {
            value: "?".into(),
            label: Some("?".into()),
        };
        let each = names.iter().map(|n| value(n).unwrap_or_else(unknown));
        Some(each.collect())
    }

    /// Fast path for fully defined int parameters. Other types, missing
    /// locations and partially initialized slots use the full visual decoder.
    pub(crate) fn integer_parameters(
        &self,
        step: usize,
        depth: usize,
        names: &[String],
    ) -> Option<Vec<i32>> {
        let row = self.row(step);
        let raw = row.frame_source.get(depth).copied().unwrap_or(row.raw) as usize;
        self.integers_at(step, depth, raw, names)
    }
    pub(crate) fn integers_at(
        &self,
        step: usize,
        depth: usize,
        raw: usize,
        names: &[String],
    ) -> Option<Vec<i32>> {
        use crate::{
            frames::{frames_at, innermost_at},
            memory::Access,
        };
        let row = self.row(step);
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
        // A call's own first row can come before its frame pointer is set.
        let entering = row.event == Event::Call && depth + 1 == row.frames.len();
        if frame.func != key.func || !entering && frame.frame_id != key.frame_id {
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

    /// Whether the call on top of the stack at `step` began after the
    /// previous step although the same function was on top there too.
    pub(crate) fn top_was_called_again(&self, step: usize) -> bool {
        let Some(previous) = step.checked_sub(1) else {
            return false;
        };
        crate::frames::called_again(
            &self.trace,
            &self.program.syms,
            self.row(previous).frame_source.top as usize,
            self.row(step).frame_source.top as usize,
        )
    }

    /// Whether what `pointer` (or reference) is declared to lead to is the
    /// type of `target`, or a base class of it.
    pub fn points_to(&self, pointer: &crate::model::Cell, target: &crate::model::Cell) -> bool {
        use crate::{decode, dwarf::TypeId};
        let model = &self.program.model;
        let want = match pointer.pointee {
            0 => decode::pointee_type(model, TypeId(pointer.type_id)),
            t => Some(TypeId(t)),
        };
        target.type_id != 0
            && want.is_some_and(|w| {
                let is = TypeId(target.type_id);
                decode::is_self_or_base(model, is, model.strip_typedefs(w))
            })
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

    /// First displayed row whose memory includes the event.
    pub fn event_step(&self, raw: u32) -> Option<usize> {
        let i = self.rows.partition_point(|r| r.raw < raw);
        (i < self.rows()).then_some(i)
    }

    /// The memory view of row `i`: `main`, the running function, and the
    /// callers at stack positions `callers` and `also`. A frame a shown
    /// pointer leads into comes along. The frames' positions are in
    /// [`VisualMemory::depths`].
    pub fn memory_page(
        &self,
        i: usize,
        callers: Range<usize>,
        also: &[u32],
        arena: &mut CellArena,
    ) -> VisualMemory {
        /// Frames brought in for the pointers into them.
        const EXTRA: usize = 16;
        let r = self.row(i);
        let top = r.frames.len() - 1;
        let mut depths = smallvec::SmallVec::<[usize; 32]>::new();
        depths.push(0);
        depths.extend(callers.start.max(1)..callers.end.min(top));
        depths.extend(also.iter().map(|&d| d as usize).filter(|&d| d < top));
        if top > 0 {
            depths.push(top);
        }
        depths.sort_unstable();
        depths.dedup();
        let inp = Inputs {
            trace: &self.trace,
            model: &self.program.model,
            syms: &self.program.syms,
            sites: &self.sites,
        };
        let mem = self.trace.seek(r.raw as usize);
        let mut decoder = self.decoder.lock().unwrap_or_else(|p| p.into_inner());
        let limit = depths.len() + EXTRA;
        // The frames brought in have pointers of their own: follow those
        // once more, never a whole chain of callers.
        for round in 0.. {
            let whole = depths.len() == top + 1;
            let mut page = if whole {
                decoder.decode_indexed(inp, &r.borrowed(), &mem, arena, false, true)
            } else {
                let mut row = StepRow {
                    raw: r.raw,
                    line: r.line,
                    event: r.event,
                    ret_value: r.ret_value,
                    error: None,
                    stdout_len: r.stdout_len,
                    frames: Default::default(),
                    frame_source: Default::default(),
                };
                for &d in &depths {
                    let f = &r.frames[d];
                    row.frames.push(FrameKey {
                        location: f.location,
                        func: f.func,
                        name: &f.name,
                        frame_id: f.frame_id,
                        line: f.line,
                    });
                    row.frame_source.push(r.frame_source[d]);
                }
                decoder.decode_indexed(inp, &row, &mem, arena, true, true)
            };
            page.depths = depths.iter().map(|&d| d as u32).collect();
            if whole {
                return page;
            }
            let last = round == 2 || depths.len() >= limit;
            let count = depths.len();
            // On both recorder architectures SP decreases toward the callee.
            // The search only chooses a frame to decode. As on a short stack,
            // an arrow still requires a decoded cell at the exact address.
            for i in 0..page.cells.len() as u32 {
                use crate::model::{Addr, PointerState};
                let c = page.cells.cell(i);
                let (PointerState::Unknown | PointerState::Unnamed, Some(Addr::Num(t))) =
                    (c.pointer, c.target_address)
                else {
                    continue;
                };
                if t < r.frames[top].location.sp || t >= r.frames[0].location.sp {
                    continue;
                }
                let (mut lo, mut hi) = (1, top);
                while lo < hi {
                    let mid = (lo + hi) / 2;
                    if r.frames[mid].location.sp > t {
                        lo = mid + 1;
                    } else {
                        hi = mid;
                    }
                }
                let loc = r.frames[lo].location;
                if loc.sp == 0 || !loc.cfa.is_some_and(|end| t < end) {
                    continue;
                }
                let Err(ix) = depths.binary_search(&lo) else {
                    continue;
                };
                if last {
                    // It leads somewhere, just not on this page.
                    page.cells.cell_mut(i).pointer = PointerState::Unnamed;
                } else if depths.len() < limit {
                    depths.insert(ix, lo);
                }
            }
            if depths.len() == count {
                return page;
            }
            // The new frames' own pointers can lead further.
            *arena = page.into_arena();
        }
        unreachable!("the last round returns")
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
    pub(crate) fn program(&self) -> &Program {
        &self.program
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

    /// Brings `model`, which holds the globals and some outer frames as they
    /// are at row `i`, to the whole row: see [`StepDecoder::decode_inner`].
    pub(crate) fn decode_inner_from(
        &self,
        i: usize,
        mem: &crate::memory::MemoryView,
        decoder: &mut StepDecoder,
        model: &mut VisualMemory,
    ) -> bool {
        let row = self.row(i);
        decoder.decode_inner(
            Inputs {
                trace: &self.trace,
                model: &self.program.model,
                syms: &self.program.syms,
                sites: &self.sites,
            },
            &row.inner_with_names(model.frames.len(), |name| name),
            mem,
            model,
        )
    }

    /// Whether rows `i` and `j` show the same variables of the same frames, in
    /// the same places, each read from its own row's step. A new frame, a
    /// snapped prologue or a lexical scope transition can expose new tables
    /// even when the backing bytes did not change. A caller's scope goes by where it made
    /// its call, which memory does not always tell: a leaf function keeps
    /// its return address in a register.
    ///
    /// The places can depend on the instruction too. Callers are safe: their
    /// keys hold the pc, so equal ones are at the same instruction. The top
    /// frame moves on. If its variables have location lists, only the same
    /// instruction will do. Its frame base nearly always has one, as DWARF 2
    /// follows the stack pointer that way, so there the entries are compared.
    pub(crate) fn same_scope_between(&self, i: usize, j: usize) -> bool {
        let (a, b) = (self.row(i), self.row(j));
        let (x, y) = (&a.frames, &b.frames);
        if x.len() != y.len()
            || (x.top.frame_id, x.top.func) != (y.top.frame_id, y.top.func)
            || x.top.location.progress.saved != y.top.location.progress.saved
            || x.same_callers(y) + 1 != x.len()
        {
            return false;
        }
        let Some(func) = x.top.func else { return false };
        let first = self.trace.step(a.raw as usize);
        let next = self.trace.step(b.raw as usize);
        let model = &self.program.model;
        let of = model.func(func);
        let vars = |pc| model.vars_in_scope(func, pc).map(std::ptr::from_ref);
        first.sp == next.sp
            && first.fp == next.fp
            && (first.ip == next.ip
                || !of.vars_move
                    && of.frame_base.at(first.ip) == of.frame_base.at(next.ip)
                    && vars(first.ip).eq(vars(next.ip)))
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
