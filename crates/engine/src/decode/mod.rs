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
pub(crate) mod brief;
pub mod links;
pub mod pointer;
pub mod registry;
pub mod scalar;
pub mod stl;

pub use registry::Registry;
pub(crate) use scalar::returned_value;

use crate::dwarf::{eval_location, DwarfModel, LocExpr, Regs, Type, TypeId};
use crate::frames::{frames_at, frames_at_most, CallSites, Frame, Symbols};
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
    /// Whether a value of type `ty` is plain data whatever its bytes: it
    /// and all in it show those bytes alone. No pointer, no container, and
    /// so no heap block and no link to another value. `all` answers for the
    /// types in it.
    fn plain(&self, _all: &Registry, _model: &DwarfModel, _ty: TypeId) -> bool {
        false
    }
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

impl From<Access> for Defined {
    fn from(a: Access) -> Self {
        match a {
            Access::Unmapped => Defined::NoAccess,
            Access::Uninit => Defined::Uninit,
            Access::Ok | Access::PartialUninit => Defined::Value,
        }
    }
}

/// Heap blocks nested deeper than this (a pointer in a block reaching a new
/// block, …) are decoded after the current root value instead of
/// recursively, so a long linked list cannot exhaust the thread's stack.
/// The claim order can then differ from the old printer's, which only
/// matters when two differently typed pointers reach the same block.
const MAX_HEAP_DEPTH: u32 = 128;

/// An address more than this far below the stack floor is not a stack
/// address (heap and globals sit far lower), so it is not "below SP".
pub(crate) const STACK_SPAN: u64 = 1 << 30;

/// Index names `[0]`… kept interned (see [`DecodeCx::index_str`]); larger
/// indices are written into the step's text.
const INDEX_NAMES: u64 = 1 << 16;

/// No cell (see [`Scratch::defer_id`]).
pub(crate) const NO_CELL: CellId = CellId::MAX;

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
    /// The names of functions as parts of an id.
    function_ids: FxHashMap<String, String>,
    frame_id: String,
    /// [`stl::kinds_of`] each type's name.
    pub(crate) kinds: Vec<Option<u32>>,
    /// Heap block bases claimed this step.
    claimed: FxHashSet<u64>,
    /// Heap roots decoded this step: (base, cell).
    pub(crate) heap: Vec<(u64, CellId)>,
    /// The same roots by base (`heapByAddress`), with their element
    /// type, for container decoders.
    pub(crate) heap_ix: FxHashMap<u64, (CellId, TypeId)>,
    /// Decode STL types as plain structs (see [`stl`]'s raw buffers).
    pub(crate) raw_stl: bool,
    /// Heap blocks consumed by a container decoder (hidden from the heap).
    pub consumed: FxHashSet<u64>,
    /// Blocks past [`MAX_HEAP_DEPTH`], decoded after the current root
    /// (or when a node walk reaches one), with the node override they
    /// were claimed under. A block a node walk took early leaves `None`.
    deferred: Vec<Option<Deferred>>,
    /// Base → index in `deferred`, for [`DecodeCx::take_deferred`] (a long
    /// list's walk takes every node: a search would be quadratic).
    deferred_ix: FxHashMap<u64, usize>,
    heap_depth: u32,
    /// Per type: 0 unknown, `i + 1` the registry index, `u16::MAX` none.
    dispatch: Vec<u16>,
    /// What `dispatch` and `stl` were filled for: (model generation,
    /// registry id). Both change whenever either side does, so a cache can
    /// never outlive its model or a [`Registry::register`].
    dispatch_key: (u64, u64),
    /// Per type: the STL decoders' parse of its shown name (see [`stl`]).
    pub(crate) stl: Vec<Option<stl::TypeInfo>>,
    /// A reused buffer for container decoders (names, ids).
    pub(crate) tmp: String,
    /// Reused by the deque decoder: picked elements, their copy flags and
    /// the middle map slots.
    pub(crate) stl_ids: Vec<CellId>,
    pub(crate) stl_flags: Vec<bool>,
    pub(crate) stl_slots: Vec<(u64, CellId)>,
    /// Per struct type: the node override it pushes (see [`stl::node`]),
    /// `Some(None)` for none.
    pub(crate) node_fam: Vec<Option<Option<stl::node::NodeOv>>>,
    /// The active node overrides, innermost last.
    pub(crate) node_ovs: Vec<stl::node::NodeOv>,
    /// Reused by the node walks: visited `(address, root)`, the tree
    /// walk's seen set and stack.
    pub(crate) node_walk: Vec<(u64, CellId)>,
    pub(crate) node_seen: FxHashSet<u64>,
    pub(crate) node_dfs: Vec<(u64, CellId, u8)>,
    /// Per type: its shown name and that name as a JSON string, interned in
    /// the arena of generation `names_gen`.
    type_names: Vec<Option<(Str, Str)>>,
    names_gen: u64,
    pointer_names: FxHashMap<TypeId, Str>,
    targets: links::Targets,
    /// Decoding for the memory view (see [`StepDecoder::decode_indexed`]).
    pub(crate) shown: bool,
    /// The variable being decoded, itself and not a part of it.
    pub(crate) variable: CellId,
    /// Blocks reached by something that does not say what they are: an
    /// `int&` or an iterator into a map knows less about the node than the
    /// map does. These are read last.
    pub(crate) plain_claims: Vec<(crate::memory::Allocation, TypeId)>,
    /// Per type: how a node iterator of it reads (see [`stl::iterator`]).
    pub(crate) iterators: FxHashMap<u32, Option<stl::iterator::NodeIterator>>,
    /// Target address → cell id, for link resolution (see `links`).
    pub(crate) addr_map: FxHashMap<u64, CellId>,
    /// The visible reference cells this step, pre-order (see `links`).
    pub(crate) refs: Vec<CellId>,
    /// `[i]` interned, by `i` (up to [`INDEX_NAMES`]), for the arena of
    /// generation `index_gen`.
    index_names: Vec<Str>,
    index_gen: u64,
    /// The heap element whose [`DecodeCx::begin`] leaves its id empty
    /// (see [`pointer::decode_block`]), or [`NO_CELL`].
    pub(crate) defer_id: CellId,
    /// Pre-order walk stack.
    pub(crate) walk: Vec<(u32, u32)>,
    /// Frame variable labels this step.
    names: String,
}

impl Scratch {
    /// Forgets the step before.
    fn start(&mut self, shown: bool) {
        self.claimed.clear();
        self.heap.clear();
        self.heap_ix.clear();
        self.raw_stl = false;
        self.consumed.clear();
        self.deferred.clear();
        self.deferred_ix.clear();
        self.node_ovs.clear();
        self.heap_depth = 0;
        self.names.clear();
        self.defer_id = NO_CELL;
        self.shown = shown;
        self.variable = NO_CELL;
        self.plain_claims.clear();
    }
}

/// A heap block decoded later (see [`Scratch::deferred`]).
type Deferred = (crate::memory::Allocation, TypeId, Option<stl::node::NodeOv>);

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
    /// Stack bytes below this are not addressable (see [`stack_floor`]).
    stack_floor: u64,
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
        self.arena.cell_mut(at).type_id = self.model.strip_typedefs(ty).0;
    }

    /// Reads the unnamed object at `addr` into the reference `at` bound to
    /// it: its value, and its elements or fields under the reference.
    fn temporary(&mut self, at: CellId, addr: u64, ty: TypeId) {
        let c = self.arena.alloc(1).start;
        let id = self.arena.get(self.arena.cell(at).id).to_owned();
        let saved = self.enter_prefix(&id);
        // Its buffers are read afresh: a stale variable over the same
        // bytes can have claimed them as something else.
        let blocks = (
            std::mem::take(&mut self.st.heap_ix),
            std::mem::take(&mut self.st.claimed),
            std::mem::take(&mut self.st.consumed),
        );
        self.decode(c, addr, ty, "temporary");
        (self.st.heap_ix, self.st.claimed, self.st.consumed) = blocks;
        self.leave_prefix(saved);
        let t = *self.arena.cell(c);
        let r = self.arena.cell_mut(at);
        r.detail = t.display_value;
        r.children = t.children;
        r.length = t.length;
        r.element_type = t.element_type;
        r.container_kind = t.container_kind;
        r.heap_kind = t.heap_kind;
    }

    fn decoder_for(&mut self, ty: TypeId) -> Option<usize> {
        let key = (self.model.generation(), self.registry.id());
        if self.st.dispatch_key != key {
            self.st.dispatch.clear();
            self.st.stl.clear();
            self.st.node_fam.clear();
            self.st.type_names.clear();
            self.st.pointer_names.clear();
            self.st.iterators.clear();
            self.st.kinds.clear();
            self.st.dispatch_key = key;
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
        let id = if self.st.defer_id == at {
            // A leaf heap element: its id is written once, by the container
            // that adopts it, or else by `pointer::fill_heap_ids`.
            self.st.defer_id = NO_CELL;
            Str::default()
        } else {
            let (source, prefix) = (self.source, &self.st.prefix_id);
            self.arena.build(|s| {
                s.push_str(source.as_str());
                s.push('-');
                s.push_str(prefix);
                s.push('-');
                push_sanitised_part(s, name);
            })
        };
        let name = self.arena.str(name);
        let source = self.source;
        let c = self.arena.cell_mut(at);
        *c = Cell {
            id,
            name,
            source,
            ..Cell::default()
        };
    }

    /// `[i]` as a string of this arena: interned once per index for the
    /// first [`INDEX_NAMES`] indices.
    pub fn index_str(&mut self, i: u64) -> Str {
        let mut b = [0u8; 24];
        if i >= INDEX_NAMES {
            return self.arena.str(index_name(i, &mut b));
        }
        let g = self.arena.generation();
        if self.st.index_gen != g {
            self.st.index_names.clear();
            self.st.index_gen = g;
        }
        let names = &mut self.st.index_names;
        while names.len() as u64 <= i {
            let k = names.len() as u64;
            names.push(self.arena.intern(index_name(k, &mut b)));
        }
        names[i as usize]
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
            self.st.pointer_names.clear();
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
        let floor = self.stack_floor;
        // A thread's stack is itself a mapping, not far above the heap.
        let in_use = || self.mem.allocation_at(addr).is_some_and(|a| a.live);
        if addr < floor && floor - addr <= STACK_SPAN && !in_use() {
            out.fill(0);
            self.mem.note(|l| l.sought(addr));
            return Defined::NoAccess;
        }
        self.mem.read(addr, out).into()
    }

    /// The byte size the old printer stepped by for `ty` (`pg_get_elt_size`;
    /// `void` counts as one byte).
    pub fn elem_size(&self, ty: TypeId) -> u64 {
        type_size(self.model, ty)
    }

    /// A pointer's target lies in heap block `a`: claim it (first claim
    /// wins) and, when live, decode it as an array of `target`. `ov` is
    /// the node override that chose `target`, kept for a deferred block.
    pub fn claim_heap(
        &mut self,
        a: crate::memory::Allocation,
        target: TypeId,
        ov: Option<stl::node::NodeOv>,
    ) {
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
            self.st.deferred_ix.insert(a.base, self.st.deferred.len());
            self.st.deferred.push(Some((a, target, ov)));
            return;
        }
        self.st.heap_depth += 1;
        pointer::decode_block(self, a, target);
        self.st.heap_depth -= 1;
    }

    /// The heap root for the block based at `addr`, which a container
    /// inlines: the one claimed this step, or, in a frame decoded from
    /// another step's memory (`frame_source`; it claims nothing through
    /// pointers), that block claimed now and decoded from that memory as
    /// `target`s. The container consumes it, so it never shows as a root.
    pub fn heap_for_inline(&mut self, addr: u64, target: Option<TypeId>) -> Option<CellId> {
        if let Some(&(r, _)) = self.st.heap_ix.get(&addr) {
            return Some(r);
        }
        let target = target?;
        if self.collect_heap {
            return None;
        }
        let a = self.mem.allocation_at(addr)?;
        if !a.live || a.base != addr || !self.st.claimed.insert(a.base) {
            return None;
        }
        pointer::decode_block(self, a, target);
        self.st.heap_ix.get(&a.base).map(|h| h.0)
    }

    /// Whether pointers claim heap blocks here (see [`Self::heap_for_inline`]).
    pub fn collects_heap(&self) -> bool {
        self.collect_heap
    }

    /// Runs the deferred heap blocks (see [`MAX_HEAP_DEPTH`]).
    fn drain_deferred(&mut self) {
        while let Some(d) = self.st.deferred.pop() {
            if let Some((a, t, ov)) = d {
                self.st.deferred_ix.remove(&a.base);
                self.decode_deferred(a, t, ov);
            }
        }
    }

    fn decode_deferred(
        &mut self,
        a: crate::memory::Allocation,
        t: TypeId,
        ov: Option<stl::node::NodeOv>,
    ) {
        if let Some(o) = ov {
            self.st.node_ovs.push(o);
        }
        pointer::decode_block(self, a, t);
        if ov.is_some() {
            self.st.node_ovs.pop();
        }
    }

    /// Decodes the deferred block based at `addr` now (a node walk reached
    /// it); its heap root.
    pub(crate) fn take_deferred(&mut self, addr: u64) -> Option<CellId> {
        let i = self.st.deferred_ix.remove(&addr)?;
        let (a, t, ov) = self.st.deferred[i].take()?;
        self.decode_deferred(a, t, ov);
        self.st.heap_ix.get(&addr).map(|h| h.0)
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

    /// The same for the id `p` of a frame of `function`, which starts with
    /// its name. Deep stacks have a few long names many times.
    fn set_frame_prefix(&mut self, p: &str, function: &str) {
        let rest = match p.strip_prefix(function) {
            Some(rest) if rest.starts_with('_') => rest,
            _ => return self.set_prefix(p),
        };
        if !self.st.function_ids.contains_key(function) {
            let mut id = String::new();
            push_sanitised_part(&mut id, function);
            self.st.function_ids.insert(function.to_owned(), id);
        }
        self.st.prefix.clear();
        self.st.prefix.push_str(p);
        self.st.prefix_id.clear();
        self.st.prefix_id.push_str(&self.st.function_ids[function]);
        push_sanitised_part(&mut self.st.prefix_id, rest);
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
            Type::Typedef { target, .. } | Type::Qual { target, .. } => t = *target,
            Type::Void => return 1,
        }
    }
    0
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

/// What a pointer or reference type leads to.
pub(crate) fn pointee_type(m: &DwarfModel, ty: TypeId) -> Option<TypeId> {
    pointer::target_of(m, ty)
}
pub(crate) fn is_self_or_base(m: &DwarfModel, derived: TypeId, base: TypeId) -> bool {
    stl::node::is_self_or_base(m, derived, base, 0)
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
///
/// [`Default`] registers every STL decoder ([`stl::register`]) up front.
/// The per-type dispatch cache is keyed by the model's generation and the
/// registry's id, which [`Registry::register`] renews, so registering later
/// is safe too (it only drops the cache).
pub struct StepDecoder {
    registry: Registry,
    st: Scratch,
    /// The last decode showed the very frames its row names.
    pub(crate) as_named: bool,
}

impl Default for StepDecoder {
    fn default() -> Self {
        let mut registry = Registry::default();
        stl::register(&mut registry);
        StepDecoder::new(registry)
    }
}

/// The amd64 red zone below SP that Memcheck keeps addressable.
fn red_zone(arch: Arch) -> u64 {
    match arch {
        Arch::Amd64 => 128,
        _ => 0,
    }
}

/// The lowest addressable stack byte for values decoded at raw step `i`:
/// Memcheck makes bytes below SP (minus the amd64 red zone)
/// unaddressable. At a `ret` the epilogue has already popped the returning
/// frame, but today's return point showed that frame as it was just before
/// its epilogue, so a `ret` step keeps the previous step's lower SP. For the
/// memory view, and always on amd64, where each pop is a step, it keeps the
/// SP the epilogue began with. The
/// popped bytes' data and validity are still those from before the pop:
/// the recorder saves the validity of stack that dies and logs it for
/// lines re-emitted after the pop (recorder patch, "Dying stack").
pub(crate) fn stack_floor(trace: &Trace, i: usize, shown: bool) -> u64 {
    let s = trace.step(i);
    let mut sp = s.sp;
    if s.flags & FLAG_RET != 0 && i > 0 {
        sp = sp.min(trace.step(i - 1).sp);
        let pops = shown || trace.arch() == Arch::Amd64;
        for j in (0..i - 1).rev().take_while(|_| pops) {
            let s = trace.step(j);
            if s.sp >= sp || s.flags & FLAG_RET != 0 {
                break;
            }
            sp = s.sp;
        }
    }
    sp.wrapping_sub(red_zone(trace.arch()))
}

impl StepDecoder {
    pub fn new(registry: Registry) -> StepDecoder {
        StepDecoder {
            registry,
            st: Scratch::default(),
            as_named: false,
        }
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// Adds a decoder (see [`Registry::register`]).
    pub fn register(&mut self, d: Box<dyn Decoder>) {
        self.registry.register(d);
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
        let mem = inp.trace.seek(row.raw as usize);
        self.decode_row_from(inp, row, &mem, arena)
    }

    /// [`Self::decode_row`] with the memory of the row's raw step at hand.
    pub(crate) fn decode_row_from(
        &mut self,
        inp: Inputs,
        row: &StepRow,
        mem: &MemoryView,
        arena: &mut CellArena,
    ) -> VisualMemory {
        self.decode_indexed(inp, row, mem, arena, false, false)
    }

    /// `indexed`: `row` holds some of the frames, each with its location.
    /// `shown`: the model is for the memory view, which also reads node
    /// iterators as pointers and temporaries through their references.
    pub(crate) fn decode_indexed(
        &mut self,
        inp: Inputs,
        row: &StepRow,
        mem: &MemoryView,
        arena: &mut CellArena,
        indexed: bool,
        shown: bool,
    ) -> VisualMemory {
        let mut a = std::mem::take(arena);
        a.clear();
        self.st.start(shown);
        let st = &mut self.st;

        let Inputs {
            trace,
            model,
            syms,
            sites,
        } = inp;
        let raw = row.raw as usize;
        let floor = stack_floor(trace, raw, shown);
        let load_frames = |step: usize, view: &MemoryView| {
            if !indexed {
                return frames_at(trace, model, syms, sites, step, view);
            }
            let mut frames = SmallVec::new();
            for (index, &key) in row.frames.iter().enumerate() {
                if index + 1 == row.frames.len() {
                    if let Some(f) = crate::frames::innermost_at(
                        trace,
                        model,
                        syms,
                        sites,
                        step,
                        view,
                        key.frame_id.depth,
                    ) {
                        frames.push(f)
                    }
                } else {
                    let loc = key.location;
                    let regs = Regs {
                        pc: loc.pc,
                        sp: loc.sp,
                        cfa: loc.cfa,
                        saved: loc.progress.saved,
                        arch: trace.arch(),
                        fp: key.frame_id.fp,
                    };
                    frames.push(crate::frames::resolve(key, regs, model, view));
                }
            }
            frames
        };
        let frames = load_frames(raw, mem);

        // ---- globals ----
        let mut gl: SmallVec<[(&str, TypeId, u64); 16]> = SmallVec::new();
        let regs = Regs {
            arch: trace.arch(),
            pc: 0,
            sp: 0,
            fp: 0,
            cfa: None,
            saved: None,
        };
        for g in model.globals() {
            let name = model.name(g.name);
            // The library's own statics are no part of the program.
            if shown && is_internal(name) || gl.iter().any(|x| x.0 == name) {
                continue;
            }
            if let Some(addr) = eval_location(&g.loc, &regs, &LocExpr::None, mem) {
                gl.push((name, g.ty, addr));
            }
        }
        let globals = a.alloc(gl.len() as u32);
        {
            let mut cx = DecodeCx {
                model,
                mem,
                arena: &mut a,
                registry: &self.registry,
                st,
                source: Source::Global,
                stack_floor: floor,
                collect_heap: true,
            };
            cx.set_prefix("globals");
            mem.note(|l| l.globals());
            for (i, &(name, ty, addr)) in gl.iter().enumerate() {
                cx.decode(globals.start + i as u32, addr, ty, name);
                cx.drain_deferred();
            }
        }

        let n = row.frames.len();
        let (vframes, other, as_named) = decode_frames(
            &self.registry,
            st,
            inp,
            row,
            0,
            mem,
            &mut a,
            &frames,
            load_frames,
        );
        self.as_named = as_named;
        if !st.plain_claims.is_empty() {
            let claims = std::mem::take(&mut st.plain_claims);
            let mut cx = DecodeCx {
                model,
                mem,
                arena: &mut a,
                registry: &self.registry,
                st,
                source: Source::Stack,
                stack_floor: floor,
                collect_heap: true,
            };
            for &(block, target) in &claims {
                cx.claim_heap(block, target, None);
                cx.drain_deferred();
            }
            st.plain_claims = claims;
        }

        pointer::fill_heap_ids(&mut a, st);
        let mut vm = VisualMemory {
            globals,
            frames: vframes,
            heap: CellRange::default(),
            links: Vec::new(),
            cells: a,
            depths: Vec::new(),
            heap_use: Default::default(),
        };
        if shown {
            stl::iterator::present(&mut vm, st, model, mem);
        }
        links::finish(&mut vm, st);
        links::resolve_typed(&mut vm, st, model, mem, floor);
        if shown {
            let (live, made) = mem.allocation_counts();
            let inlined = |b: &&u64| mem.allocation_at(**b).is_some_and(|a| a.live);
            vm.heap_use = crate::model::HeapUse {
                live,
                ever: made > 0,
                inlined: st.consumed.iter().filter(inlined).count() as u32,
            };
        }
        if let Some((src, m2, _)) = &other {
            // The callee's pointers do not bring blocks on screen yet.
            for k in 0..n {
                if row.frame_source.get(k) == Some(src) {
                    links::accept_live_blocks(&mut vm.cells, vm.frames[k].cells, m2, st);
                }
            }
        }
        if shown {
            let refs = std::mem::take(&mut st.refs);
            for &i in &refs {
                let c = *vm.cells.cell(i);
                let (true, crate::model::PointerState::Unnamed, Some(crate::model::Addr::Num(t))) =
                    (c.is_reference, c.pointer, c.target_address)
                else {
                    continue;
                };
                let Some(ty) = pointer::target_of(model, TypeId(c.type_id)) else {
                    continue;
                };
                // An argument is written on the way into the call.
                let callee = other.as_ref().filter(|(src, ..)| {
                    (0..n).any(|k| {
                        row.frame_source.get(k) == Some(src)
                            && vm.frames[k].cells.indices().contains(&(i as usize))
                    })
                });
                let mut cx = DecodeCx {
                    model,
                    mem: callee.map_or(mem, |o| &o.1),
                    arena: &mut vm.cells,
                    registry: &self.registry,
                    st,
                    source: Source::Stack,
                    stack_floor: callee.map_or(floor, |o| stack_floor(trace, o.0 as usize, shown)),
                    collect_heap: false,
                };
                cx.temporary(i, t, ty);
            }
            st.refs = refs;
            links::inline_bindings(&mut vm, &mut st.walk);
        }
        vm
    }

    /// Decodes the inner frames of a step into `vm`, which holds its globals
    /// and the frames outside them. `row` has only the inner frames. For
    /// plain data ([`Decoder::plain`]): then no frame has a say in how
    /// another is shown, and there is nothing else to a model. False when
    /// they are not the frames `row` names, and `vm` is of no use.
    pub(crate) fn decode_inner(
        &mut self,
        inp: Inputs,
        row: &StepRow,
        mem: &MemoryView,
        vm: &mut VisualMemory,
    ) -> bool {
        self.st.start(false);
        let (outside, n) = (vm.frames.len(), row.frames.len());
        let load = |step: usize, view: &MemoryView| {
            let Inputs {
                trace,
                model,
                syms,
                sites,
            } = inp;
            frames_at_most(trace, model, syms, sites, step, view, n, outside + n)
        };
        let frames = load(row.raw as usize, mem);
        let (inner, _, as_named) = decode_frames(
            &self.registry,
            &mut self.st,
            inp,
            row,
            outside,
            mem,
            &mut vm.cells,
            &frames,
            load,
        );
        debug_assert!(self.st.claimed.is_empty(), "plain data has no blocks");
        vm.frames.extend(inner);
        as_named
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

/// The memory of another raw step, and its frames.
type Other<'t, 'm> = (u32, MemoryView<'t>, SmallVec<[Frame<'m>; 16]>);

/// The cells of `row`'s frames, innermost first (the old printer's order),
/// each from its source step's memory. `frames` are those of the row's own
/// step, `load` finds another's, and `outside` frames are not in the row.
/// Also that other step, and whether every frame was the one the row names.
#[allow(clippy::too_many_arguments)]
fn decode_frames<'t, 'm>(
    registry: &Registry,
    st: &mut Scratch,
    inp: Inputs<'m, 't>,
    row: &StepRow,
    outside: usize,
    mem: &MemoryView,
    a: &mut CellArena,
    frames: &[Frame<'m>],
    load: impl Fn(usize, &MemoryView) -> SmallVec<[Frame<'m>; 16]>,
) -> (Vec<VisualFrame>, Option<Other<'m, 'm>>, bool) {
    let Inputs { trace, model, .. } = inp;
    let floor = stack_floor(trace, row.raw as usize, st.shown);
    let n = row.frames.len();
    let mut vframes = Vec::with_capacity(n);
    let mut other: Option<Other> = None;
    let mut as_named = true;
    for k in (0..n).rev() {
        let key = &row.frames[k];
        let src = row.frame_source.get(k).copied().unwrap_or(row.raw);
        let id = a.fmt(format_args!("{}_{}", key.name, key.frame_id));
        let name = a.str(key.name);
        let ret = if k + 1 == n { row.ret_value } else { None };
        let own = src == row.raw;
        if !own && other.as_ref().is_none_or(|o| o.0 != src) {
            let view = trace.seek(src as usize);
            let frames = load(src as usize, &view);
            other = Some((src, view, frames));
        }
        let (mem, frame, floor) = match &other {
            Some((_, view, frames)) if !own => (
                view,
                frames.get(k),
                stack_floor(trace, src as usize, st.shown),
            ),
            _ => (mem, frames.get(k), floor),
        };
        as_named &= frame.is_some_and(|f| f.is(key));
        mem.note(|l| l.frame(outside + k));
        let cells = decode_frame(model, mem, a, registry, st, frame, id, floor, own, ret);
        vframes.push(VisualFrame { id, name, cells });
    }
    vframes.reverse();
    (vframes, other, as_named)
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
    stack_floor: u64,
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
                // GCC opens a loop's scope before it declares the loop's
                // variable. Until then the name is still the outer one's.
                let ahead = |v: &crate::frames::FrameVar| f.progress.is_before(v.var);
                let vi = if st.shown && !v.var.is_static && ahead(v) {
                    let outer = |&(_, w): &(usize, &crate::frames::FrameVar)| {
                        w.addr.is_some() && w.name == v.name && !w.var.is_static && !ahead(w)
                    };
                    let mut after = f.vars.iter().enumerate().skip(vi + 1);
                    after.find(outer).map_or(vi, |(i, _)| i)
                } else {
                    vi
                };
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
            stack_floor,
            collect_heap,
        };
        let mut idb = std::mem::take(&mut cx.st.frame_id);
        idb.clear();
        idb.push_str(cx.arena.get(id));
        cx.set_frame_prefix(&idb, frame.map_or("", |f| f.name));
        cx.st.frame_id = idb;
        // GCC's DWARF 2 represents both reference kinds with the same
        // tag. The demangled parameter list retains && on this recorder.
        let mut params = frame
            .into_iter()
            .filter(|f| f.name.as_bytes().windows(2).any(|w| w == b"&&"))
            .flat_map(|f| crate::names::param_types(f.name));
        for (j, &(s, e, vi, _)) in labels.iter().enumerate() {
            let label = &names_buf[s as usize..e as usize];
            let Some(v) = frame.and_then(|f| f.vars.get(vi)) else {
                continue;
            };
            let at = range.start + j as u32;
            if cx.st.shown {
                cx.st.variable = at;
            }
            let addr = v.addr.unwrap_or(0);
            // Until its declaration has run, a local's place on the stack
            // holds what another one left there.
            let waits = cx.st.shown
                && !(v.var.is_param || v.var.is_static)
                && frame.is_some_and(|f| f.progress.is_before(v.var));
            if waits {
                let size = cx.elem_size(v.var.ty);
                cx.mem.blank.set((addr, addr.wrapping_add(size)));
            }
            cx.decode(at, addr, v.var.ty, label);
            cx.mem.blank.take();
            cx.st.variable = NO_CELL;
            cx.arena.cell_mut(at).is_param = v.var.is_param && !v.var.is_artificial;
            if cx.arena.cell(at).is_param && params.next().is_some_and(|p| p.ends_with("&&")) {
                let cell = cx.arena.cell(at);
                if cell.is_reference && !cx.arena.get(cell.pointer_type).ends_with("&&") {
                    let name = cell.pointer_type;
                    let mark = cx.arena.mark();
                    cx.arena.push_copy(name);
                    cx.arena.push("&");
                    cx.arena.cell_mut(at).pointer_type = cx.arena.since(mark);
                }
            }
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
