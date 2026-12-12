//! The visual model: a Rust mirror of `NormalizedMemory` in
//! `frontend/src/viz/memoryModel.ts`, field for field except the
//! presentational `charView*` fields, which stay in the UI layer.
//!
//! | TS                          | Rust                              |
//! |-----------------------------|-----------------------------------|
//! | `NormalizedMemory.globals`  | [`VisualMemory::globals`]         |
//! | `NormalizedMemory.frames`   | [`VisualMemory::frames`]          |
//! | `NormalizedMemory.heap`     | [`VisualMemory::heap`]            |
//! | `NormalizedMemory.links`    | [`VisualMemory::links`]           |
//! | `NormalizedFrame`           | [`VisualFrame`] (`id name cells`) |
//! | `NormalizedCell`            | [`Cell`]                          |
//! | `MemoryLink`                | [`Link`]                          |
//!
//! Hot-path layout: cells live in a per-step [`CellArena`]; a cell's
//! children are a contiguous [`CellRange`] in it, strings are [`Str`] spans
//! of the arena's text buffers (type names interned across steps), and
//! addresses stay `u64` until [`write_memory_json`] formats them. The arena
//! is reused: [`CellArena::clear`] keeps every allocation.
//!
//! An optional TS field (`targetAddress?`) is an `Option` here and is left
//! out of the JSON when `None`, as `JSON.stringify` leaves out `undefined`.
//! `address` and `type` are `string | null` in TS: `None` writes `null`.

pub mod ids;

use crate::fxhash::FxHashMap;
use crate::json::JsonWriter;
use std::fmt::Write as _;

/// `MemorySource`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Source {
    #[default]
    Stack,
    Global,
    Heap,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Stack => "stack",
            Source::Global => "global",
            Source::Heap => "heap",
        }
    }
}

/// `MemoryCellKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Scalar,
    Reference,
    Struct,
    Array,
    Summary,
    Container,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Scalar => "scalar",
            Kind::Reference => "reference",
            Kind::Struct => "struct",
            Kind::Array => "array",
            Kind::Summary => "summary",
            Kind::Container => "container",
        }
    }
}

/// `heapKind` of a `priority_queue` cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeapKind {
    Min,
    Max,
    Custom,
}

impl HeapKind {
    pub fn as_str(self) -> &'static str {
        match self {
            HeapKind::Min => "min",
            HeapKind::Max => "max",
            HeapKind::Custom => "custom",
        }
    }
}

/// A span of one of the arena's text buffers. The top bit of `off` selects
/// the interned buffer, which survives [`CellArena::clear`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Str {
    off: u32,
    len: u32,
}

const INTERNED: u32 = 1 << 31;

impl Str {
    /// Bytes `off..off + len` of this span (char boundaries are the
    /// caller's to keep).
    pub fn sub(self, off: u32, len: u32) -> Str {
        debug_assert!(off + len <= self.len);
        Str {
            off: self.off + off,
            len,
        }
    }

    pub fn len(self) -> u32 {
        self.len
    }

    pub fn is_empty(self) -> bool {
        self.len == 0
    }
}

/// An address as the trace shows it: a number (`0x{:X}` on output) or a
/// non-numeric token such as `<register>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Addr {
    Num(u64),
    Text(Str),
}

/// `rawValue`: the OPT-encoded value the cell was decoded from (or the
/// derived scalar a container decoder puts there).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Raw {
    /// `undefined`: left out of the JSON.
    #[default]
    Absent,
    Null,
    Bool(bool),
    Int(i64),
    UInt(u64),
    Float(f64),
    Str(Str),
    /// Already-serialised JSON (an OPT tagged array), copied verbatim.
    Json(Str),
    /// `["C_ARRAY", "0x{addr}", …kids' raw values]`, spelled out on output
    /// (a heap buffer's raw value is rarely shown: a container that inlines
    /// the buffer hides it). A kid's raw value other than [`Raw::Json`] or
    /// [`Raw::Array`] reads `null`, as the old printer's arrays did.
    Array { addr: u64, kids: CellRange },
}

/// Cells `start..start + len` of the arena.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CellRange {
    pub start: u32,
    pub len: u32,
}

impl CellRange {
    pub fn indices(self) -> std::ops::Range<usize> {
        self.start as usize..(self.start + self.len) as usize
    }
}

/// `NormalizedCell`, without `charViewToggle` / `charViewGroup`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Cell {
    pub id: Str,
    pub name: Str,
    pub source: Source,
    pub kind: Kind,
    /// `address: string | null`.
    pub address: Option<Addr>,
    /// `type: string | null`.
    pub ty: Option<Str>,
    pub display_value: Str,
    pub raw: Raw,
    pub target_address: Option<Addr>,
    pub target_id: Option<Str>,
    pub unresolved: Option<bool>,
    /// `children?`: `None` is absent, an empty range is `[]`.
    pub children: Option<CellRange>,
    pub length: Option<u32>,
    pub element_type: Option<Str>,
    pub container_kind: Option<Str>,
    pub heap_kind: Option<HeapKind>,
    pub placeholders: Option<bool>,
    pub note: Option<Str>,
    pub internal: Option<bool>,
}

/// `NormalizedFrame`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VisualFrame {
    pub id: Str,
    pub name: Str,
    pub cells: CellRange,
}

/// `MemoryLink`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Link {
    pub from_id: Str,
    pub from_name: Str,
    pub to_id: Str,
    pub target_address: Addr,
}

/// Per-step cell storage, reused across steps.
#[derive(Debug, Clone)]
pub struct CellArena {
    cells: Vec<Cell>,
    text: String,
    interned: String,
    intern_map: FxHashMap<Box<str>, Str>,
    /// Identifies this arena's interned strings (a clone shares them), so
    /// callers can cache interned [`Str`]s across steps.
    generation: u64,
}

impl Default for CellArena {
    fn default() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        CellArena {
            cells: Vec::new(),
            text: String::new(),
            interned: String::new(),
            intern_map: FxHashMap::default(),
            generation: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        }
    }
}

impl CellArena {
    /// See the field: interned [`Str`]s cached under one generation stay
    /// valid for every arena with that generation.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Drops this step's cells and text; keeps allocations and interned
    /// strings.
    pub fn clear(&mut self) {
        self.cells.clear();
        self.text.clear();
    }

    /// Appends `n` default cells (a contiguous children range).
    pub fn alloc(&mut self, n: u32) -> CellRange {
        let start = self.cells.len() as u32;
        self.cells
            .resize(self.cells.len() + n as usize, Cell::default());
        CellRange { start, len: n }
    }

    pub fn cell(&self, i: u32) -> &Cell {
        &self.cells[i as usize]
    }

    pub fn cell_mut(&mut self, i: u32) -> &mut Cell {
        &mut self.cells[i as usize]
    }

    pub fn cells(&self, r: CellRange) -> &[Cell] {
        &self.cells[r.indices()]
    }

    pub fn len(&self) -> usize {
        self.cells.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    /// Copies `s` into this step's text.
    pub fn str(&mut self, s: &str) -> Str {
        let off = self.text.len() as u32;
        self.text.push_str(s);
        Str {
            off,
            len: s.len() as u32,
        }
    }

    /// Formats into this step's text without an intermediate `String`.
    pub fn fmt(&mut self, args: std::fmt::Arguments) -> Str {
        let off = self.text.len() as u32;
        let _ = self.text.write_fmt(args);
        Str {
            off,
            len: self.text.len() as u32 - off,
        }
    }

    /// Appends to this step's text through `f` (for the id builders in
    /// [`ids`]).
    pub fn build(&mut self, f: impl FnOnce(&mut String)) -> Str {
        let off = self.text.len() as u32;
        f(&mut self.text);
        Str {
            off,
            len: self.text.len() as u32 - off,
        }
    }

    /// The current end of this step's text, for [`Self::since`].
    pub fn mark(&self) -> u32 {
        self.text.len() as u32
    }

    /// The text appended since `mark` (through [`Self::push`],
    /// [`Self::push_fmt`], [`Self::push_copy`] or [`Self::text_mut`]).
    pub fn since(&self, mark: u32) -> Str {
        Str {
            off: mark,
            len: self.text.len() as u32 - mark,
        }
    }

    /// The text between two marks (`from <= to <= current end`).
    pub fn span(&self, from: u32, to: u32) -> Str {
        debug_assert!(from <= to && to as usize <= self.text.len());
        Str {
            off: from,
            len: to - from,
        }
    }

    /// Appends `s` to this step's text (see [`Self::mark`]).
    pub fn push(&mut self, s: &str) {
        self.text.push_str(s);
    }

    /// Appends formatted text (see [`Self::mark`]).
    pub fn push_fmt(&mut self, args: std::fmt::Arguments) {
        let _ = self.text.write_fmt(args);
    }

    /// Appends a copy of `s` (a span of this step's text or an interned
    /// string) without an intermediate buffer.
    pub fn push_copy(&mut self, s: Str) {
        let (off, len) = (s.off & !INTERNED, s.len);
        let r = off as usize..(off + len) as usize;
        if s.off & INTERNED != 0 {
            self.text.push_str(&self.interned[r]);
        } else {
            // SAFETY: `r` is a span this arena handed out, so it starts and
            // ends on char boundaries of `text`, and copying whole UTF-8
            // sequences keeps `text` valid UTF-8.
            unsafe { self.text.as_mut_vec() }.extend_from_within(r);
        }
    }

    /// Appends `raw` as the JSON an enclosing raw value embeds: a
    /// [`Raw::Json`] span verbatim, a [`Raw::Array`] spelled out, anything
    /// else `null`.
    pub fn push_raw(&mut self, raw: Raw) {
        match raw {
            Raw::Json(s) => self.push_copy(s),
            Raw::Array { addr, kids } => {
                self.text.push_str("[\"C_ARRAY\",\"");
                crate::decode::push_addr(&mut self.text, addr);
                self.text.push('"');
                for k in kids.indices() {
                    self.text.push(',');
                    let r = self.cells[k].raw;
                    self.push_raw(r);
                }
                self.text.push(']');
            }
            _ => self.text.push_str("null"),
        }
    }

    /// [`Self::push_raw`] into another buffer.
    fn raw_into(&self, raw: Raw, out: &mut String) {
        match raw {
            Raw::Json(s) => out.push_str(self.get(s)),
            Raw::Array { addr, kids } => {
                out.push_str("[\"C_ARRAY\",\"");
                crate::decode::push_addr(out, addr);
                out.push('"');
                for k in kids.indices() {
                    out.push(',');
                    self.raw_into(self.cells[k].raw, out);
                }
                out.push(']');
            }
            _ => out.push_str("null"),
        }
    }

    /// This step's text buffer, for writers that append directly (see
    /// [`Self::mark`]).
    pub fn text_mut(&mut self) -> &mut String {
        &mut self.text
    }

    /// The cells allocated so far this step.
    pub fn all_cells(&self) -> &[Cell] {
        &self.cells
    }

    /// A string kept across steps (type names); one copy per distinct value.
    pub fn intern(&mut self, s: &str) -> Str {
        if let Some(&r) = self.intern_map.get(s) {
            return r;
        }
        let off = self.interned.len() as u32;
        self.interned.push_str(s);
        let r = Str {
            off: off | INTERNED,
            len: s.len() as u32,
        };
        self.intern_map.insert(s.into(), r);
        r
    }

    pub fn get(&self, s: Str) -> &str {
        let (buf, off) = if s.off & INTERNED != 0 {
            (&self.interned, s.off & !INTERNED)
        } else {
            (&self.text, s.off)
        };
        &buf[off as usize..(off + s.len) as usize]
    }
}

/// `NormalizedMemory`, plus the arena its cells and strings live in.
#[derive(Debug, Default, Clone)]
pub struct VisualMemory {
    pub globals: CellRange,
    pub frames: Vec<VisualFrame>,
    pub heap: CellRange,
    pub links: Vec<Link>,
    pub cells: CellArena,
}

impl VisualMemory {
    /// Gives the arena back for the next step's
    /// [`decode_step`](crate::decode::decode_step).
    pub fn into_arena(self) -> CellArena {
        self.cells
    }
}

fn write_addr(a: &CellArena, addr: Addr, out: &mut JsonWriter) {
    match addr {
        Addr::Num(n) => out.string_fmt(format_args!("0x{n:X}")),
        Addr::Text(s) => out.string(a.get(s)),
    }
}

fn write_raw(a: &CellArena, raw: Raw, out: &mut JsonWriter) {
    match raw {
        Raw::Absent => {}
        Raw::Null => out.null(),
        Raw::Bool(b) => out.bool(b),
        Raw::Int(v) => out.i64(v),
        Raw::UInt(v) => out.u64(v),
        Raw::Float(v) => out.f64(v),
        Raw::Str(s) => out.string(a.get(s)),
        Raw::Json(s) => out.raw(a.get(s)),
        Raw::Array { .. } => out.raw_with(|buf| a.raw_into(raw, buf)),
    }
}

fn write_cells(a: &CellArena, r: CellRange, out: &mut JsonWriter) {
    out.begin_array();
    for i in r.indices() {
        write_cell(a, &a.cells[i], out);
    }
    out.end_array();
}

fn write_cell(a: &CellArena, c: &Cell, out: &mut JsonWriter) {
    out.begin_object();
    out.key("id");
    out.string(a.get(c.id));
    out.key("name");
    out.string(a.get(c.name));
    out.key("source");
    out.string(c.source.as_str());
    out.key("kind");
    out.string(c.kind.as_str());
    out.key("address");
    match c.address {
        Some(addr) => write_addr(a, addr, out),
        None => out.null(),
    }
    out.key("type");
    match c.ty {
        Some(t) => out.string(a.get(t)),
        None => out.null(),
    }
    out.key("displayValue");
    out.string(a.get(c.display_value));
    if c.raw != Raw::Absent {
        out.key("rawValue");
        write_raw(a, c.raw, out);
    }
    if let Some(t) = c.target_address {
        out.key("targetAddress");
        write_addr(a, t, out);
    }
    if let Some(t) = c.target_id {
        out.key("targetId");
        out.string(a.get(t));
    }
    if let Some(u) = c.unresolved {
        out.key("unresolved");
        out.bool(u);
    }
    if let Some(ch) = c.children {
        out.key("children");
        write_cells(a, ch, out);
    }
    if let Some(n) = c.length {
        out.key("length");
        out.u64(n as u64);
    }
    if let Some(s) = c.element_type {
        out.key("elementType");
        out.string(a.get(s));
    }
    if let Some(s) = c.container_kind {
        out.key("containerKind");
        out.string(a.get(s));
    }
    if let Some(h) = c.heap_kind {
        out.key("heapKind");
        out.string(h.as_str());
    }
    if let Some(p) = c.placeholders {
        out.key("placeholders");
        out.bool(p);
    }
    if let Some(s) = c.note {
        out.key("note");
        out.string(a.get(s));
    }
    if let Some(i) = c.internal {
        out.key("internal");
        out.bool(i);
    }
    out.end_object();
}

/// Writes `m` as `JSON.stringify(normalizeMemory(point))` would, up to
/// object key order.
pub fn write_memory_json(m: &VisualMemory, out: &mut JsonWriter) {
    let a = &m.cells;
    out.begin_object();
    out.key("globals");
    write_cells(a, m.globals, out);
    out.key("frames");
    out.begin_array();
    for f in &m.frames {
        out.begin_object();
        out.key("id");
        out.string(a.get(f.id));
        out.key("name");
        out.string(a.get(f.name));
        out.key("cells");
        write_cells(a, f.cells, out);
        out.end_object();
    }
    out.end_array();
    out.key("heap");
    write_cells(a, m.heap, out);
    out.key("links");
    out.begin_array();
    for l in &m.links {
        out.begin_object();
        out.key("fromId");
        out.string(a.get(l.from_id));
        out.key("fromName");
        out.string(a.get(l.from_name));
        out.key("toId");
        out.string(a.get(l.to_id));
        out.key("targetAddress");
        write_addr(a, l.target_address, out);
        out.end_object();
    }
    out.end_array();
    out.end_object();
}
