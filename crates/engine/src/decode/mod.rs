//! Value decoders: replayed memory plus DWARF types to the visual model,
//! reproducing what today's pipeline shows (the old tracer's encoding of a
//! value, then `memoryModel.ts`'s `normalizeMemory`).
//!
//! # What today's pipeline shows, and where it is reproduced
//!
//! | today                                                | here                     |
//! |------------------------------------------------------|--------------------------|
//! | base / enum values, `<UNALLOCATED>`, `<UNINITIALIZED>` | [`scalar`]             |
//! | pointers and references, heap blocks they reach      | [`mod@pointer`]          |
//! | structs, unions, 1-D and multi-dimensional arrays    | [`aggregate`]            |
//! | `resolveReferences`, heap hiding, links              | [`links`]                |
//!
//! Every cell carries its old OPT encoding as `rawValue` (`["C_DATA", …]`,
//! `["C_STRUCT", …]`, …), built bottom-up in the arena's text.
//!
//! # Definedness, as Memcheck's printer saw it
//!
//! A leaf value (scalar or pointer) is checked over its size, like the old
//! printer's `pg_is_mem_defined`:
//! - any byte not addressable: `<UNALLOCATED>`. Stack bytes below the
//!   step's SP (minus the amd64 red zone) are not addressable, and neither
//!   is memory the replay never saw or a freed block ([`Access::Unmapped`]).
//! - every byte fully undefined: `<UNINITIALIZED>`;
//! - otherwise (defined, or only partly undefined) the value.
//!
//! # Heap blocks
//!
//! A pointer whose value lies in a heap block (live or freed:
//! [`MemoryView::allocation_at`], never the line map) claims that block for
//! the step, first claim wins, in the old printer's order: globals, then the
//! frames innermost first, each value depth first. A live block becomes a
//! heap entry: its bytes read as an array of the pointer's target type,
//! `size / sizeof(target)` elements. A freed block's entry has no elements
//! (Memcheck's scan stopped at its first unaddressable byte): today's view
//! hides it, but its first resolution pass has already pointed references
//! at it, so a pointer to a freed block's base keeps that `targetId` (and
//! its link) while being `unresolved` (see [`links`]). A pointer to memory
//! in no block stays unresolved with no `targetId`. Nothing outside a live
//! block is ever read through a pointer.

pub mod aggregate;
pub mod links;
pub mod pointer;
pub mod registry;
pub mod scalar;

pub use registry::Registry;

use crate::dwarf::{eval_location, DwarfModel, LocExpr, Regs, Type, TypeId};
use crate::frames::{frames_at, CallSites, Frame, Symbols};
use crate::fxhash::{FxHashMap, FxHashSet};
use crate::memory::{Access, MemoryView};
use crate::model::ids::{push_sanitised_part, write_child_prefix};
use crate::model::{
    Addr, Cell, CellArena, CellRange, Kind, Raw, Source, Str, VisualFrame, VisualMemory,
};
use crate::steps::{StepRow, StepSequence};
use crate::store::Trace;
use smallvec::SmallVec;
use std::cmp::Ordering;
use std::fmt::Write as _;
use tracelog::format::FLAG_RET;
use tracelog::Arch;

/// Index of a cell in the step's [`CellArena`].
pub type CellId = u32;

/// One value decoder. [`Registry`] asks each in priority order whether it
/// `matches` a type (the declared type, typedefs and qualifiers included).
///
/// Children are contiguous [`CellRange`]s, so the caller reserves the cell:
/// `decode` fills the slot `at` (allocated with [`CellArena::alloc`]) with
/// the value of type `ty` at `addr`, named `name`, and allocates any
/// children itself. It starts with [`DecodeCx::begin`], which sets the id
/// from the current source and id prefix. (The plan sketched `decode(…) ->
/// CellId`; a decoder that allocated its own cell could not place it in its
/// parent's contiguous children range without a copy.)
///
/// STL decoders (Tasks 9–11) register with [`Registry::register`], ahead of
/// the generic struct decoder, and can build on
/// [`aggregate::decode_struct`] for the raw `C_STRUCT` view, on
/// [`DecodeCx::claim_heap`] for heap buffers, and mark a buffer they inline
/// in [`Scratch::consumed`] so the heap hides it.
pub trait Decoder: Send + Sync {
    fn matches(&self, model: &DwarfModel, ty: TypeId) -> bool;
    fn decode(&self, cx: &mut DecodeCx, at: CellId, addr: u64, ty: TypeId, name: &str);
}

/// Memcheck's view of a leaf value's bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Defined {
    /// Some byte is not addressable: `<UNALLOCATED>`.
    NoAccess,
    /// Every byte fully undefined: `<UNINITIALIZED>`.
    Uninit,
    /// Defined, or partly defined (printed as a value).
    Value,
}

/// Heap blocks nested deeper than this (a pointer in a block reaching a new
/// block, …) are decoded after the current root value instead of
/// recursively, so a long linked list cannot exhaust the thread's stack.
/// The claim order can then differ from the old printer's, which only
/// matters when two differently typed pointers reach the same block.
const MAX_HEAP_DEPTH: u32 = 128;

/// An address more than this far below the stack floor is not a stack
/// address (heap and globals sit far lower), so it is not "below SP".
const STACK_SPAN: u64 = 1 << 30;

/// Buffers reused across steps.
#[derive(Default)]
pub struct Scratch {
    /// The current `childPrefix` chain.
    prefix: String,
    /// `prefix` with each part sanitised for ids (see
    /// [`push_sanitised_part`]); kept in step with `prefix`.
    prefix_id: String,
    /// Saved prefixes while a heap block is decoded inside another value.
    prefix_pool: Vec<(String, String)>,
    /// Heap block bases claimed this step.
    claimed: FxHashSet<u64>,
    /// Heap roots decoded this step: (base, cell).
    pub(crate) heap: Vec<(u64, CellId)>,
    /// Heap blocks consumed by a container decoder (hidden from the heap).
    pub consumed: FxHashSet<u64>,
    /// Blocks past [`MAX_HEAP_DEPTH`], decoded after the current root.
    deferred: Vec<(crate::memory::Allocation, TypeId)>,
    heap_depth: u32,
    /// Per type: 0 unknown, `i + 1` the registry index, `u16::MAX` none.
    dispatch: Vec<u16>,
    dispatch_model: usize,
    /// Per type: its shown name and that name as a JSON string, interned in
    /// the arena of generation `names_gen`.
    type_names: Vec<Option<(Str, Str)>>,
    names_gen: u64,
    /// Address → cell id, for link resolution.
    pub(crate) addr_map: FxHashMap<u64, CellId>,
    /// Pre-order walk stack.
    pub(crate) walk: Vec<(u32, u32)>,
    /// Frame variable labels this step.
    names: String,
}

/// What a decoder works with for one root value.
pub struct DecodeCx<'a, 't> {
    pub model: &'a DwarfModel,
    pub mem: &'a MemoryView<'t>,
    pub arena: &'a mut CellArena,
    pub registry: &'a Registry,
    pub st: &'a mut Scratch,
    /// The source of the cells being decoded (heap inside a heap block).
    pub source: Source,
    /// Stack addressability at the source step.
    stack: StackState<'a, 't>,
    /// Whether pointers claim heap blocks (off for a frame decoded from
    /// another step's memory: today's heap came from this step's frames).
    collect_heap: bool,
}

impl<'a, 't> DecodeCx<'a, 't> {
    /// Decodes `ty` at `addr` into `at` with the first matching decoder.
    pub fn decode(&mut self, at: CellId, addr: u64, ty: TypeId, name: &str) {
        let reg = self.registry;
        match self.decoder_for(ty) {
            Some(i) => reg.get(i).decode(self, at, addr, ty, name),
            None => self.summary(at, name),
        }
    }

    fn decoder_for(&mut self, ty: TypeId) -> Option<usize> {
        let key = self.model as *const DwarfModel as usize;
        if self.st.dispatch_model != key {
            self.st.dispatch.clear();
            self.st.type_names.clear();
            self.st.dispatch_model = key;
        }
        let i = ty.0 as usize;
        if i >= self.st.dispatch.len() {
            self.st
                .dispatch
                .resize(self.model.types().len().max(i + 1), 0);
        }
        match self.st.dispatch[i] {
            0 => {
                let d = self.registry.find(self.model, ty);
                self.st.dispatch[i] = d.map_or(u16::MAX, |d| d as u16 + 1);
                d
            }
            u16::MAX => None,
            d => Some(d as usize - 1),
        }
    }

    /// `decodeMemoryValue`'s fallback for an encoding it does not know.
    fn summary(&mut self, at: CellId, name: &str) {
        self.begin(at, name);
        let dv = self.arena.intern("...");
        let c = self.arena.cell_mut(at);
        c.kind = Kind::Summary;
        c.display_value = dv;
        c.raw = Raw::Null;
    }

    /// Starts cell `at`: id (`toCellId(source, prefix, name)`), name and
    /// source. Everything else is the decoder's.
    pub fn begin(&mut self, at: CellId, name: &str) {
        let (source, prefix) = (self.source, &self.st.prefix_id);
        let id = self.arena.build(|s| {
            s.push_str(source.as_str());
            s.push('-');
            s.push_str(prefix);
            s.push('-');
            push_sanitised_part(s, name);
        });
        let name = self.arena.str(name);
        let c = self.arena.cell_mut(at);
        *c = Cell {
            id,
            name,
            source,
            ..Cell::default()
        };
    }

    /// Enters `childPrefix(prefix, name)`; returns what [`Self::pop_prefix`]
    /// restores.
    pub fn push_prefix(&mut self, name: &str) -> (usize, usize) {
        let len = (self.st.prefix.len(), self.st.prefix_id.len());
        self.st.prefix.push('-');
        self.st.prefix.push_str(name);
        self.st.prefix_id.push('-');
        push_sanitised_part(&mut self.st.prefix_id, name);
        len
    }

    pub fn pop_prefix(&mut self, len: (usize, usize)) {
        self.st.prefix.truncate(len.0);
        self.st.prefix_id.truncate(len.1);
    }

    /// The current id prefix.
    pub fn prefix(&self) -> &str {
        &self.st.prefix
    }

    /// `name` interned, and as a JSON string, cached for type `ty` (the
    /// caller passes the name it shows for `ty`, always the same one).
    pub fn type_strs(&mut self, ty: TypeId, name: &str) -> (Str, Str) {
        let g = self.arena.generation();
        if self.st.names_gen != g {
            self.st.type_names.clear();
            self.st.names_gen = g;
        }
        let i = ty.0 as usize;
        if let Some(Some(v)) = self.st.type_names.get(i) {
            return *v;
        }
        let shown = self.arena.intern(name);
        // Once per type per arena.
        let mut q = String::with_capacity(name.len() + 2);
        push_json_str(&mut q, name);
        let quoted = self.arena.intern(&q);
        if i >= self.st.type_names.len() {
            self.st
                .type_names
                .resize(self.model.types().len().max(i + 1), None);
        }
        self.st.type_names[i] = Some((shown, quoted));
        (shown, quoted)
    }

    /// Memcheck's verdict on `[addr, addr + out.len())`, with the bytes.
    pub fn check(&self, addr: u64, out: &mut [u8]) -> Defined {
        if out.is_empty() {
            return Defined::Value;
        }
        let floor = self.stack.floor;
        if addr < floor && floor - addr <= STACK_SPAN {
            out.fill(0);
            return Defined::NoAccess;
        }
        let acc = self.mem.read(addr, out);
        match (acc, self.stack.popped) {
            (Access::Uninit | Access::PartialUninit, Some(p))
                if addr < p.hi
                    && addr.saturating_add(out.len() as u64) > p.lo
                    && out.len() <= 16 =>
            {
                popped_validity(self.mem, &p, addr, out)
            }
            (Access::Unmapped, _) => Defined::NoAccess,
            (Access::Uninit, _) => Defined::Uninit,
            (Access::Ok | Access::PartialUninit, _) => Defined::Value,
        }
    }

    /// The byte size the old printer stepped by for `ty` (`pg_get_elt_size`;
    /// `void` counts as one byte).
    pub fn elem_size(&self, ty: TypeId) -> u64 {
        type_size(self.model, ty)
    }

    /// A pointer's target lies in heap block `a`: claim it (first claim
    /// wins) and, when live, decode it as an array of `target`.
    pub fn claim_heap(&mut self, a: crate::memory::Allocation, target: TypeId) {
        if !self.collect_heap || !self.st.claimed.insert(a.base) {
            return;
        }
        if !a.live {
            // An empty `["C_ARRAY", base]`: hidden, but today's first
            // resolution pass still points references at it.
            pointer::decode_block(self, a, target);
            return;
        }
        if self.st.heap_depth >= MAX_HEAP_DEPTH {
            self.st.deferred.push((a, target));
            return;
        }
        self.st.heap_depth += 1;
        pointer::decode_block(self, a, target);
        self.st.heap_depth -= 1;
    }

    /// Runs the deferred heap blocks (see [`MAX_HEAP_DEPTH`]).
    fn drain_deferred(&mut self) {
        while let Some((a, t)) = self.st.deferred.pop() {
            pointer::decode_block(self, a, t);
        }
    }

    /// Swaps in a fresh prefix (from the pool) set to `p`; returns the old.
    pub(crate) fn enter_prefix(&mut self, p: &str) -> (String, String) {
        let (mut a, mut b) = self.st.prefix_pool.pop().unwrap_or_default();
        a.clear();
        a.push_str(p);
        b.clear();
        push_sanitised_part(&mut b, p);
        (
            std::mem::replace(&mut self.st.prefix, a),
            std::mem::replace(&mut self.st.prefix_id, b),
        )
    }

    pub(crate) fn leave_prefix(&mut self, old: (String, String)) {
        let a = std::mem::replace(&mut self.st.prefix, old.0);
        let b = std::mem::replace(&mut self.st.prefix_id, old.1);
        self.st.prefix_pool.push((a, b));
    }

    /// Resets the prefix to `p` (a root: `globals`, a frame id).
    pub(crate) fn set_prefix(&mut self, p: &str) {
        self.st.prefix.clear();
        self.st.prefix.push_str(p);
        self.st.prefix_id.clear();
        push_sanitised_part(&mut self.st.prefix_id, p);
    }
}

/// `pg_get_elt_size`: byte size of `t`, `void` (and function types) as 1.
pub fn type_size(m: &DwarfModel, t: TypeId) -> u64 {
    let mut t = t;
    for _ in 0..64 {
        match m.ty(t) {
            Type::Base { size, .. } | Type::Pointer { size, .. } => return *size,
            Type::Struct { size, .. } | Type::Enum { size, .. } => return *size,
            Type::Reference { .. } => return 8,
            Type::Array { elem, dims } => {
                let n: u64 = dims.iter().product();
                return n.saturating_mul(type_size(m, *elem));
            }
            Type::Typedef { target, .. } | Type::Qual { target } => t = *target,
            Type::Void => return 1,
        }
    }
    0
}

/// The validity of `out` (read from `mem`) with its popped bytes rebuilt
/// (see [`StackState`]).
fn popped_validity(mem: &MemoryView, p: &Popped, addr: u64, out: &[u8]) -> Defined {
    const LINE: u64 = tracelog::format::LINE_SIZE as u64;
    let n = out.len();
    let (mut v, mut pv, mut pd) = ([0u8; 16], [0u8; 16], [0u8; 16]);
    mem.read_vbits(addr, &mut v[..n]);
    p.prev.read(addr, &mut pd[..n]);
    p.prev.read_vbits(addr, &mut pv[..n]);
    let stored = |a: u64| p.trace.lines_at(p.step).any(|l| l == a & !(LINE - 1));
    let (mut all_def, mut all_undef) = (true, true);
    for k in 0..n {
        let a = addr + k as u64;
        let mut b = v[k];
        if (p.lo..p.hi).contains(&a) && b != 0xff {
            b = if pd[k] != out[k] || stored(a) {
                0xff
            } else {
                pv[k]
            };
        }
        all_def &= b == 0xff;
        all_undef &= b == 0;
    }
    if all_undef && !all_def {
        Defined::Uninit
    } else {
        Defined::Value
    }
}

// ------------------------------------------------------------- formatting --

/// Appends `v` as a JSON string (`JSON.stringify` escaping).
pub fn push_json_str(out: &mut String, v: &str) {
    if !v.bytes().any(|b| b < 0x20 || b == b'"' || b == b'\\') {
        out.push('"');
        out.push_str(v);
        out.push('"');
        return;
    }
    out.push('"');
    for c in v.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Appends JavaScript's `String(v)` (`Number.prototype.toString`) of a
/// finite `v`; also its `JSON.stringify` form.
pub fn push_js_number(out: &mut String, v: f64) {
    if v == 0.0 {
        out.push('0');
        return;
    }
    if !v.is_finite() {
        out.push_str(if v.is_nan() {
            "NaN"
        } else if v > 0.0 {
            "Infinity"
        } else {
            "-Infinity"
        });
        return;
    }
    if v < 0.0 {
        out.push('-');
    }
    // Shortest round-trip digits and exponent: "d.ddde±x".
    let mut sb = StackBuf::<40>::new();
    let _ = write!(sb, "{:e}", v.abs());
    let buf = sb.as_str();
    let (mant, exp) = buf.split_once('e').unwrap_or((buf, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let digits: SmallVec<[u8; 24]> = mant.bytes().filter(u8::is_ascii_digit).collect();
    let k = digits.len() as i32;
    let n = exp + 1;
    let d = |r: std::ops::Range<i32>| -> &str {
        std::str::from_utf8(&digits[r.start as usize..r.end as usize]).unwrap_or("")
    };
    if k <= n && n <= 21 {
        out.push_str(d(0..k));
        for _ in 0..n - k {
            out.push('0');
        }
    } else if 0 < n && n <= 21 {
        out.push_str(d(0..n));
        out.push('.');
        out.push_str(d(n..k));
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        for _ in 0..-n {
            out.push('0');
        }
        out.push_str(d(0..k));
    } else {
        out.push_str(d(0..1));
        if k > 1 {
            out.push('.');
            out.push_str(d(1..k));
        }
        let e = n - 1;
        let _ = write!(out, "e{}{}", if e < 0 { '-' } else { '+' }, e.abs());
    }
}

/// A fixed-size `fmt::Write` target, for formatting without allocating.
pub struct StackBuf<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> StackBuf<N> {
    pub fn new() -> Self {
        StackBuf {
            buf: [0; N],
            len: 0,
        }
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl<const N: usize> Default for StackBuf<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> std::fmt::Write for StackBuf<N> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let b = s.as_bytes();
        if self.len + b.len() > N {
            return Err(std::fmt::Error);
        }
        self.buf[self.len..self.len + b.len()].copy_from_slice(b);
        self.len += b.len();
        Ok(())
    }
}

/// `%p` as the old tracer printed it: `0x` and upper-case hex.
pub fn push_addr(out: &mut String, a: u64) {
    let n = hex_digits(a) as usize;
    let mut buf = [0u8; 18];
    buf[0] = b'0';
    buf[1] = b'x';
    for i in 0..n {
        buf[2 + i] = b"0123456789ABCDEF"[((a >> (4 * (n - 1 - i))) & 0xf) as usize];
    }
    push_ascii(out, &buf[..2 + n]);
}

/// Appends bytes this module produced from `0-9A-F[]x-`.
#[inline]
fn push_ascii(out: &mut String, b: &[u8]) {
    debug_assert!(b.is_ascii());
    // SAFETY: callers pass ASCII bytes only (digits, hex letters, `0x`,
    // brackets), which are valid UTF-8 on their own.
    out.push_str(unsafe { std::str::from_utf8_unchecked(b) });
}

/// An integer in decimal, without the formatting machinery.
pub fn push_u64(out: &mut String, mut v: u64) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    push_ascii(out, &buf[i..]);
}

pub fn push_i64(out: &mut String, v: i64) {
    if v < 0 {
        out.push('-');
    }
    push_u64(out, v.unsigned_abs());
}

fn hex_digits(a: u64) -> u32 {
    if a == 0 {
        1
    } else {
        (64 - a.leading_zeros()).div_ceil(4)
    }
}

/// Orders two addresses as their `0x…` strings sort (Python's `sort` of
/// the old JSON keys): numeric when the digit counts match.
pub fn addr_str_cmp(a: u64, b: u64) -> Ordering {
    if hex_digits(a) == hex_digits(b) {
        return a.cmp(&b);
    }
    let (mut x, mut y) = ([0u8; 16], [0u8; 16]);
    let fmt = |v: u64, buf: &mut [u8; 16]| -> usize {
        let n = hex_digits(v) as usize;
        for (i, d) in buf.iter_mut().take(n).enumerate() {
            *d = b"0123456789ABCDEF"[((v >> (4 * (n - 1 - i))) & 0xf) as usize];
        }
        n
    };
    let (nx, ny) = (fmt(a, &mut x), fmt(b, &mut y));
    x[..nx].cmp(&y[..ny])
}

/// `[i]`, formatted into `buf`.
pub fn index_name(i: u64, buf: &mut [u8; 24]) -> &str {
    let mut d = [0u8; 20];
    let (mut k, mut v) = (d.len(), i);
    loop {
        k -= 1;
        d[k] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    let n = d.len() - k;
    buf[0] = b'[';
    buf[1..1 + n].copy_from_slice(&d[k..]);
    buf[1 + n] = b']';
    std::str::from_utf8(&buf[..n + 2]).unwrap_or("[?]")
}

// ----------------------------------------------------------------- steps --

/// Everything a step decode reads, for one recording.
#[derive(Clone, Copy)]
pub struct Inputs<'a, 't> {
    pub trace: &'a Trace<'t>,
    pub model: &'a DwarfModel,
    pub syms: &'a Symbols,
    pub sites: &'a CallSites,
}

/// Decodes rows into visual models, reusing its buffers across steps.
#[derive(Default)]
pub struct StepDecoder {
    pub registry: Registry,
    st: Scratch,
}

/// The amd64 red zone below SP that Memcheck keeps addressable.
fn red_zone(arch: Arch) -> u64 {
    match arch {
        Arch::Amd64 => 128,
        _ => 0,
    }
}

/// Stack addressability for values decoded at one raw step.
///
/// Memcheck makes stack bytes below SP (minus the amd64 red zone)
/// unaddressable. At a `ret` the epilogue has already popped the returning
/// frame, but today's return point showed that frame as it was just before
/// its epilogue (locals with their final values). So a `ret` step keeps the
/// previous step's lower SP as the floor. The popped bytes keep their data,
/// but a line stored to in the last step window is re-emitted at the `ret`
/// with validity 0 (unaddressable by then), so their validity is rebuilt:
/// defined if it was at the previous step, if the byte changed since, or if
/// its line was stored to since (the store that defined it); else as it was.
#[derive(Clone, Copy)]
pub struct StackState<'a, 't> {
    floor: u64,
    /// `[lo, hi)` popped by the epilogue, memory at the previous step, and
    /// the trace and `ret` step (for its re-emitted lines).
    popped: Option<Popped<'a, 't>>,
}

#[derive(Clone, Copy)]
struct Popped<'a, 't> {
    lo: u64,
    hi: u64,
    prev: &'a MemoryView<'t>,
    trace: &'a Trace<'t>,
    step: usize,
}

impl<'a, 't> StackState<'a, 't> {
    /// Nothing below `floor` (a frame decoded without stack context).
    pub fn new(floor: u64) -> Self {
        StackState {
            floor,
            popped: None,
        }
    }
}

/// Whether raw step `i` is a `ret` with a lower previous SP.
fn pops(trace: &Trace, i: usize) -> bool {
    i > 0 && trace.step(i).flags & FLAG_RET != 0 && trace.step(i - 1).sp < trace.step(i).sp
}

/// The [`StackState`] at raw step `i`; `prev` is `seek(i - 1)` when
/// [`pops`].
fn stack_state<'a, 't>(
    trace: &'a Trace<'t>,
    i: usize,
    prev: Option<&'a MemoryView<'t>>,
) -> StackState<'a, 't> {
    let rz = red_zone(trace.arch());
    let sp = trace.step(i).sp;
    match prev {
        Some(p) if pops(trace, i) => {
            let lo = trace.step(i - 1).sp;
            StackState {
                floor: lo.wrapping_sub(rz),
                popped: Some(Popped {
                    lo: lo.wrapping_sub(rz),
                    hi: sp.wrapping_sub(rz),
                    prev: p,
                    trace,
                    step: i,
                }),
            }
        }
        _ => StackState::new(sp.wrapping_sub(rz)),
    }
}

impl StepDecoder {
    pub fn new(registry: Registry) -> StepDecoder {
        StepDecoder {
            registry,
            st: Scratch::default(),
        }
    }

    /// The visual model of `row`. Takes the arena's allocations (pass it back
    /// via [`VisualMemory::into_arena`]).
    ///
    /// Globals and every frame whose `frame_source` is the row's own raw
    /// step are decoded from that step's memory, and only they claim heap
    /// blocks (the old point's heap). A `call` row's callee comes from the
    /// next raw step, without a return value (`fix_call_frames`).
    pub fn decode_row(
        &mut self,
        inp: Inputs,
        row: &StepRow,
        arena: &mut CellArena,
    ) -> VisualMemory {
        let mut a = std::mem::take(arena);
        a.clear();
        let st = &mut self.st;
        st.claimed.clear();
        st.heap.clear();
        st.consumed.clear();
        st.deferred.clear();
        st.heap_depth = 0;
        st.names.clear();

        let Inputs {
            trace,
            model,
            syms,
            sites,
        } = inp;
        let raw = row.raw as usize;
        let mem = trace.seek(raw);
        let prev = pops(trace, raw).then(|| trace.seek(raw - 1));
        let stack = stack_state(trace, raw, prev.as_ref());
        let frames = frames_at(trace, model, syms, sites, raw, &mem);

        // ---- globals ----
        let mut gl: SmallVec<[(&str, TypeId, u64); 16]> = SmallVec::new();
        let regs = Regs {
            arch: trace.arch(),
            pc: 0,
            sp: 0,
            fp: 0,
            cfa: None,
        };
        for g in model.globals() {
            let name = model.name(g.name);
            if gl.iter().any(|x| x.0 == name) {
                continue;
            }
            if let Some(addr) = eval_location(&g.loc, &regs, &LocExpr::None, &mem) {
                gl.push((name, g.ty, addr));
            }
        }
        let globals = a.alloc(gl.len() as u32);
        {
            let mut cx = DecodeCx {
                model,
                mem: &mem,
                arena: &mut a,
                registry: &self.registry,
                st,
                source: Source::Global,
                stack,
                collect_heap: true,
            };
            cx.set_prefix("globals");
            for (i, &(name, ty, addr)) in gl.iter().enumerate() {
                cx.decode(globals.start + i as u32, addr, ty, name);
                cx.drain_deferred();
            }
        }

        // ---- frames, innermost first (the old printer's order) ----
        let n = row.frames.len();
        let mut vframes: SmallVec<[VisualFrame; 16]> = SmallVec::new();
        type Other<'x> = (
            u32,
            MemoryView<'x>,
            Option<MemoryView<'x>>,
            SmallVec<[Frame<'x>; 16]>,
        );
        let mut other: Option<Other> = None;
        for k in (0..n).rev() {
            let key = &row.frames[k];
            let src = row.frame_source.get(k).copied().unwrap_or(row.raw);
            let id = a.fmt(format_args!("{}_{}", key.name, key.frame_id));
            let fname = a.str(key.name);
            let ret = if k + 1 == n { row.ret_value } else { None };
            let cells = if src == row.raw {
                decode_frame(
                    model,
                    &mem,
                    &mut a,
                    &self.registry,
                    st,
                    frames.get(k),
                    id,
                    stack,
                    true,
                    ret,
                )
            } else {
                let s = src as usize;
                if other.as_ref().is_none_or(|o| o.0 != src) {
                    let m2 = trace.seek(s);
                    let p2 = pops(trace, s).then(|| trace.seek(s - 1));
                    let f2 = frames_at(trace, model, syms, sites, s, &m2);
                    other = Some((src, m2, p2, f2));
                }
                let (_, m2, p2, f2) = other.as_ref().unwrap();
                let st2 = stack_state(trace, s, p2.as_ref());
                decode_frame(
                    model,
                    m2,
                    &mut a,
                    &self.registry,
                    st,
                    f2.get(k),
                    id,
                    st2,
                    false,
                    ret,
                )
            };
            vframes.push(VisualFrame {
                id,
                name: fname,
                cells,
            });
        }
        vframes.reverse();

        let mut vm = VisualMemory {
            globals,
            frames: vframes.into_vec(),
            heap: CellRange::default(),
            links: Vec::new(),
            cells: a,
        };
        links::finish(&mut vm, st);
        vm
    }

    /// [`Self::decode_row`] of row `i` of `steps`.
    pub fn decode_step(
        &mut self,
        inp: Inputs,
        steps: &StepSequence,
        i: usize,
        arena: &mut CellArena,
    ) -> VisualMemory {
        self.decode_row(inp, &steps.rows[i], arena)
    }
}

/// One-shot [`StepDecoder::decode_step`] with the default registry.
pub fn decode_step(
    inp: Inputs,
    steps: &StepSequence,
    i: usize,
    arena: &mut CellArena,
) -> VisualMemory {
    StepDecoder::default().decode_step(inp, steps, i, arena)
}

/// Is `name` a compiler-generated local (`isCompilerInternal`)?
fn is_internal(name: &str) -> bool {
    name.starts_with("__")
}

/// One frame's cells, in today's order: `ordered_varnames` (each name once,
/// innermost block first), then the remaining keys of `encoded_locals`
/// sorted (`__return__`, renamed duplicate `<anon…>` names).
#[allow(clippy::too_many_arguments)]
fn decode_frame<'a, 't>(
    model: &'a DwarfModel,
    mem: &'a MemoryView<'t>,
    a: &'a mut CellArena,
    registry: &'a Registry,
    st: &'a mut Scratch,
    frame: Option<&Frame>,
    id: crate::model::Str,
    stack: StackState<'a, 't>,
    collect_heap: bool,
    ret: Option<i32>,
) -> CellRange {
    // Labels into `st.names`: (start, end, var index, extra key).
    st.names.clear();
    let mut labels: SmallVec<[(u32, u32, usize, bool); 16]> = SmallVec::new();
    if let Some(f) = frame {
        for (vi, v) in f.vars.iter().enumerate() {
            if v.addr.is_none() {
                continue;
            }
            let start = st.names.len() as u32;
            let _ = write!(st.names, "{}", v.label());
            let end = st.names.len() as u32;
            let label = &st.names[start as usize..end as usize];
            let dup = labels
                .iter()
                .any(|&(s, e, _, x)| !x && &st.names[s as usize..e as usize] == label);
            if !dup {
                labels.push((start, end, vi, false));
            } else if label.starts_with("<anon") {
                // `_dup_aware_pairs`: a repeated `<anon…>` key becomes `#2`, …
                let base = label.to_string();
                let mut k = 2;
                loop {
                    let s2 = st.names.len();
                    let _ = write!(st.names, "{base}#{k}");
                    let cand = st.names[s2..].to_string();
                    let taken = labels
                        .iter()
                        .any(|&(s, e, _, _)| st.names[s as usize..e as usize] == cand);
                    if !taken {
                        labels.push((s2 as u32, st.names.len() as u32, vi, true));
                        break;
                    }
                    st.names.truncate(s2);
                    k += 1;
                }
            }
            // A repeated ordinary name: the innermost (first) one is shown.
        }
    }
    // Remaining keys sorted; `__return__` is one of them.
    let names = &st.names;
    labels.sort_by(|x, y| match (x.3, y.3) {
        (false, false) => Ordering::Equal,
        (false, true) => Ordering::Less,
        (true, false) => Ordering::Greater,
        (true, true) => names[x.0 as usize..x.1 as usize].cmp(&names[y.0 as usize..y.1 as usize]),
    });
    let ret_at = ret.map(|_| {
        // `__return__` sorts after `<anon…#n>` ('<' < '_').
        labels.len()
    });
    let total = labels.len() + ret_at.is_some() as usize;
    let range = a.alloc(total as u32);
    let names_buf = std::mem::take(&mut st.names);
    {
        let mut cx = DecodeCx {
            model,
            mem,
            arena: a,
            registry,
            st,
            source: Source::Stack,
            stack,
            collect_heap,
        };
        let mut idb = StackBuf::<256>::new();
        let fid = match idb.write_str(cx.arena.get(id)) {
            Ok(()) => idb.as_str(),
            Err(_) => "",
        };
        if fid.is_empty() {
            let owned = cx.arena.get(id).to_string();
            cx.set_prefix(&owned);
        } else {
            cx.set_prefix(fid);
        }
        for (j, &(s, e, vi, _)) in labels.iter().enumerate() {
            let label = &names_buf[s as usize..e as usize];
            let Some(v) = frame.and_then(|f| f.vars.get(vi)) else {
                continue;
            };
            let at = range.start + j as u32;
            cx.decode(at, v.addr.unwrap_or(0), v.var.ty, label);
            cx.drain_deferred();
            if is_internal(label) {
                cx.arena.cell_mut(at).internal = Some(true);
            }
        }
        if let (Some(j), Some(v)) = (ret_at, ret) {
            let at = range.start + j as u32;
            scalar::return_cell(&mut cx, at, v);
        }
    }
    st.names = names_buf;
    range
}

/// The temporary-free fingerprint state: FNV-1a of `write_memory_json`.
pub fn hash_json(json: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in json.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Address of a cell, when numeric.
pub(crate) fn num_addr(c: &Cell) -> Option<u64> {
    match c.address {
        Some(Addr::Num(n)) => Some(n),
        _ => None,
    }
}

/// `childPrefix` into a reused string (exported for STL decoders).
pub fn child_prefix(out: &mut String, prefix: &str, name: &str) {
    write_child_prefix(out, prefix, name);
}
