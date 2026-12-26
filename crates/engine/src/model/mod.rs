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
    Array {
        addr: u64,
        kids: CellRange,
    },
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

/// Typed resolution for the memory view. Kept separate from the legacy
/// export, where even a dead allocation can have a historical target id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PointerState {
    #[default]
    None,
    Null,
    Unknown,
    Freed {
        raw: u32,
    },
    OnePast,
    /// Valid memory that no drawn cell stands for: a temporary, a string
    /// literal, a function, the inside of a live block.
    Unnamed,
    Target(u32),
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
    pub is_param: bool,
    pub is_reference: bool,
    /// Interned spelling including *, & or &&. Also a container's that was
    /// not constructed yet.
    pub pointer_type: Str,
    pub pointer: PointerState,
    /// Decoder-only type identity and the exact logical end of a sequence.
    pub type_id: u32,
    pub sequence_end: u64,
    /// Decoder-only: what an iterator or smart pointer points at (its own
    /// type does not say), or 0.
    pub pointee: u32,
    /// The sequence whose end is this pointer's address. Next to a
    /// [`PointerState::Target`] both readings of the address are possible.
    pub end_of: Option<u32>,
    /// What an [`PointerState::Unnamed`] target holds, when it can be said.
    pub detail: Str,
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
    /// The position in the call stack of each of `frames`.
    pub depths: Vec<u32>,
    pub heap_use: HeapUse,
}

/// The allocator's side of the heap, which the drawn cells do not show.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct HeapUse {
    /// Live blocks, and whether there was ever one.
    pub live: u32,
    pub ever: bool,
    /// Live blocks shown inside the container that owns them.
    pub inlined: u32,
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

pub fn write_cell(a: &CellArena, c: &Cell, out: &mut JsonWriter) {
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

// ------------------------------------------------------------ hashing --

/// A word-at-a-time hash over a byte stream: bytes are packed into 64-bit
/// words in stream order whatever the call boundaries, so equal streams
/// hash equal however they were fed.
struct Fnv {
    h: u64,
    word: u64,
    n: u32,
}

impl Fnv {
    fn new() -> Fnv {
        Fnv {
            h: 0xcbf2_9ce4_8422_2325,
            word: 0,
            n: 0,
        }
    }
    #[inline]
    fn mix(&mut self, w: u64) {
        self.h = (self.h.rotate_left(5) ^ w).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
    #[inline]
    fn bytes(&mut self, mut b: &[u8]) {
        while self.n != 0 && !b.is_empty() {
            self.word |= (b[0] as u64) << (8 * self.n);
            self.n += 1;
            b = &b[1..];
            if self.n == 8 {
                let w = self.word;
                self.mix(w);
                self.word = 0;
                self.n = 0;
            }
        }
        let mut chunks = b.chunks_exact(8);
        for c in &mut chunks {
            self.mix(u64::from_le_bytes(c.try_into().unwrap()));
        }
        for &x in chunks.remainder() {
            self.word |= (x as u64) << (8 * self.n);
            self.n += 1;
        }
    }
    #[inline]
    fn byte(&mut self, x: u8) {
        self.bytes(&[x]);
    }
    fn finish(mut self) -> u64 {
        let w = self.word ^ ((self.n as u64) << 59);
        self.mix(w);
        // A final avalanche, so nearby inputs spread over the whole word.
        let mut h = self.h;
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^= h >> 33;
        h
    }
    /// A length-prefixed string (an injective encoding of any text).
    #[inline]
    fn str(&mut self, s: &str) {
        self.bytes(&(s.len() as u32).to_le_bytes());
        self.bytes(s.as_bytes());
    }
    fn opt_str(&mut self, a: &CellArena, s: Option<Str>) {
        match s {
            Some(s) => {
                self.byte(1);
                self.str(a.get(s));
            }
            None => self.byte(0),
        }
    }
    fn opt_bool(&mut self, b: Option<bool>) {
        self.byte(match b {
            None => 0,
            Some(false) => 1,
            Some(true) => 2,
        });
    }
}

/// `0x` and upper-case hex digits of `n`, on the stack.
fn hex(n: u64) -> ([u8; 18], usize) {
    let mut buf = [0u8; 18];
    buf[0] = b'0';
    buf[1] = b'x';
    let d = if n == 0 {
        1
    } else {
        (64 - n.leading_zeros()).div_ceil(4) as usize
    };
    for i in 0..d {
        buf[2 + i] = b"0123456789ABCDEF"[((n >> (4 * (d - 1 - i))) & 0xf) as usize];
    }
    (buf, d + 2)
}

/// An address as its output text (`0x…` upper-case hex, or the token), so
/// two addresses hash equal exactly when they print equal.
fn hash_addr(h: &mut Fnv, a: &CellArena, addr: Addr) {
    match addr {
        Addr::Num(n) => {
            let (buf, len) = hex(n);
            h.bytes(&(len as u32).to_le_bytes());
            h.bytes(&buf[..len]);
        }
        Addr::Text(s) => h.str(a.get(s)),
    }
}

/// The bytes [`crate::json::escape_into`] writes for `s`.
fn hash_json_string(h: &mut Fnv, s: &str) {
    h.byte(b'"');
    for c in s.chars() {
        match c {
            '"' => h.bytes(b"\\\""),
            '\\' => h.bytes(b"\\\\"),
            '\n' => h.bytes(b"\\n"),
            '\r' => h.bytes(b"\\r"),
            '\t' => h.bytes(b"\\t"),
            '\u{8}' => h.bytes(b"\\b"),
            '\u{c}' => h.bytes(b"\\f"),
            c if (c as u32) < 0x20 => {
                let mut b = *b"\\u00XX";
                b[4] = b"0123456789abcdef"[(c as usize) >> 4];
                b[5] = b"0123456789abcdef"[(c as usize) & 0xf];
                h.bytes(&b);
            }
            c => {
                let mut b = [0u8; 4];
                h.bytes(c.encode_utf8(&mut b).as_bytes());
            }
        }
    }
    h.byte(b'"');
}

/// A raw value as the bytes of its JSON text, then a NUL (JSON text never
/// holds one), so values that print the same hash the same whatever their
/// variant ([`Raw::Json`] against [`Raw::Array`], `Int` against `UInt`).
fn hash_raw(h: &mut Fnv, a: &CellArena, raw: Raw) {
    /// The text an enclosing array embeds (see [`CellArena::push_raw`]).
    fn embedded(h: &mut Fnv, a: &CellArena, raw: Raw) {
        match raw {
            Raw::Json(s) => h.bytes(a.get(s).as_bytes()),
            Raw::Array { addr, kids } => {
                h.bytes(b"[\"C_ARRAY\",\"");
                let (buf, len) = hex(addr);
                h.bytes(&buf[..len]);
                h.bytes(b"\"");
                for k in kids.indices() {
                    h.bytes(b",");
                    embedded(h, a, a.cells[k].raw);
                }
                h.bytes(b"]");
            }
            _ => h.bytes(b"null"),
        }
    }
    if raw == Raw::Absent {
        h.byte(0);
        return;
    }
    h.byte(1);
    let mut nb = crate::decode::StackBuf::<64>::new();
    match raw {
        Raw::Absent => {}
        Raw::Null => h.bytes(b"null"),
        Raw::Bool(b) => h.bytes(if b { b"true" } else { b"false" }),
        Raw::Int(v) => {
            let _ = write!(nb, "{v}");
            h.bytes(nb.as_str().as_bytes());
        }
        Raw::UInt(v) => {
            let _ = write!(nb, "{v}");
            h.bytes(nb.as_str().as_bytes());
        }
        Raw::Float(v) => {
            // `JsonWriter::f64`.
            if !v.is_finite() {
                h.bytes(b"null");
            } else if v == v.trunc() && v.abs() < 1e21 {
                let _ = write!(nb, "{}", v as i128);
                h.bytes(nb.as_str().as_bytes());
            } else if write!(nb, "{v}").is_ok() {
                h.bytes(nb.as_str().as_bytes());
            } else {
                h.bytes(format!("{v}").as_bytes());
            }
        }
        Raw::Str(s) => hash_json_string(h, a.get(s)),
        Raw::Json(_) | Raw::Array { .. } => embedded(h, a, raw),
    }
    h.byte(0);
}

fn hash_cells(h: &mut Fnv, a: &CellArena, r: CellRange) {
    h.bytes(&r.len.to_le_bytes());
    for i in r.indices() {
        hash_cell(h, a, &a.cells[i]);
    }
}

fn hash_cell(h: &mut Fnv, a: &CellArena, c: &Cell) {
    h.str(a.get(c.id));
    h.str(a.get(c.name));
    h.str(c.source.as_str());
    h.str(c.kind.as_str());
    match c.address {
        Some(x) => {
            h.byte(1);
            hash_addr(h, a, x);
        }
        None => h.byte(0),
    }
    h.opt_str(a, c.ty);
    h.str(a.get(c.display_value));
    hash_raw(h, a, c.raw);
    match c.target_address {
        Some(x) => {
            h.byte(1);
            hash_addr(h, a, x);
        }
        None => h.byte(0),
    }
    h.opt_str(a, c.target_id);
    h.opt_bool(c.unresolved);
    match c.children {
        Some(ch) => {
            h.byte(1);
            hash_cells(h, a, ch);
        }
        None => h.byte(0),
    }
    match c.length {
        Some(n) => {
            h.byte(1);
            h.bytes(&n.to_le_bytes());
        }
        None => h.byte(0),
    }
    h.opt_str(a, c.element_type);
    h.opt_str(a, c.container_kind);
    match c.heap_kind {
        Some(k) => {
            h.byte(1);
            h.str(k.as_str());
        }
        None => h.byte(0),
    }
    h.opt_bool(c.placeholders);
    h.opt_str(a, c.note);
    h.opt_bool(c.internal);
}

/// A hash of `m` taken from the cells directly, without writing JSON: two
/// models hash equal exactly when [`write_memory_json`] writes them equal
/// (up to 64-bit collisions). Every field is fed as the text it prints as,
/// length-prefixed or terminated, in the writer's order.
pub fn hash_memory(m: &VisualMemory) -> u64 {
    let a = &m.cells;
    let mut h = Fnv::new();
    hash_cells(&mut h, a, m.globals);
    h.bytes(&(m.frames.len() as u32).to_le_bytes());
    for f in &m.frames {
        h.str(a.get(f.id));
        h.str(a.get(f.name));
        hash_cells(&mut h, a, f.cells);
    }
    hash_cells(&mut h, a, m.heap);
    h.bytes(&(m.links.len() as u32).to_le_bytes());
    for l in &m.links {
        h.str(a.get(l.from_id));
        h.str(a.get(l.from_name));
        h.str(a.get(l.to_id));
        hash_addr(&mut h, a, l.target_address);
    }
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::Fnv;

    /// The stream hash depends on the bytes alone, not on how they were split.
    #[test]
    fn stream_hash_ignores_call_boundaries() {
        let text: Vec<u8> = (0..61u8).map(|i| i.wrapping_mul(37)).collect();
        let whole = {
            let mut h = Fnv::new();
            h.bytes(&text);
            h.finish()
        };
        for split in 0..text.len() {
            for split2 in split..text.len() {
                let mut h = Fnv::new();
                h.bytes(&text[..split]);
                h.bytes(&text[split..split2]);
                for &b in &text[split2..] {
                    h.byte(b);
                }
                assert_eq!(h.finish(), whole, "{split} {split2}");
            }
        }
        let mut h = Fnv::new();
        h.bytes(&text[..60]);
        assert_ne!(h.finish(), whole);
    }
}
