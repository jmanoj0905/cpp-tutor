//! STL container decoders: `frontend/src/viz/stl/` over the decoded tree.
//!
//! Today's `resolveContainers` runs the TS registry bottom-up over every
//! `struct` cell: the first decoder whose pattern matches the cell's `type`
//! and whose `decode` does not return `null` turns the struct into a
//! container; otherwise it stays a struct. [`StlDecoder`] does the same in
//! one place: it decodes the value as the generic struct (the container
//! keeps that cell's id, name, address, type and `rawValue`, as `...cell`
//! does), then tries the matching kinds in [`ORDER`], the TS registry order.
//! Children are decoded first, through the registry, so a member or element
//! that is itself a container already is one, as bottom-up decoding has it.
//!
//! # Heap buffers
//!
//! A container's heap buffer was claimed and decoded while its struct was
//! (the pointer member claims it, first claim wins), so it is a heap root
//! in [`Scratch::heap_ix`](super::Scratch), keyed by base like
//! `heapByAddress`. A decoder that inlines it marks it consumed, which
//! hides it from the heap.
//!
//! Two quirks of today's order are kept:
//! - `normalizeMemory` resolves the heap roots against the *raw* heap map
//!   and only then re-points it at the decoded roots, so a container
//!   inside a heap value (`adj[0]` of a `vector<vector<pair<…>>>`) inlines
//!   its buffer undecoded: its pairs stay structs. [`elements_for`]
//!   re-decodes such elements with the STL decoders off ([`decode_raw`])
//!   when, and only when, they hold a decoded STL value.
//! - the heap is the row's own: a call row's callee (decoded from the next
//!   step, claiming nothing) finds its by-value copy's buffer only if this
//!   step's frames reached it, so it can show `vector<int> · 0`, as today.
//!
//! # Logical ids
//!
//! `containerChild(parent, child, name, i)` gives a child the id
//! `<parent id>-<idSegment(name, i)>` and rebases its descendants the same
//! way ([`rebase`]), so a child is keyed by its logical position (`v-1`,
//! `pr-second`), never by the heap buffer that holds it this step. Children
//! taken from a hidden subtree (a consumed heap root, the raw struct, an
//! adaptor's inner container) are rebased in place, without copying: only
//! the container shows them. A buffer a second container inlines (stale
//! pointers) and a member that is the container cell itself are deep
//! copies, as the TS objects are.
//!

pub mod adaptor;
pub mod contiguous;
pub mod hash;
pub mod iterator;
pub mod list;
pub mod node;
pub mod pointerlike;
pub mod structlike;
pub mod tree;
pub mod value;

use super::aggregate::decode_struct;
use super::{CellId, DecodeCx, Decoder, Registry};
use crate::dwarf::{DwarfModel, Type, TypeId};
use crate::model::{CellArena, CellRange, HeapKind, Kind, Str};

/// One TS container decoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StlKind {
    PriorityQueue,
    Stack,
    Queue,
    Hash,
    Tree,
    ForwardList,
    List,
    Deque,
    Array,
    VectorBool,
    Vector,
    String,
    Iterator,
    SharedPtr,
    UniquePtr,
    WeakPtr,
    Pair,
    Tuple,
    Bitset,
}

/// `viz/stl/registry.ts`'s order.
pub const ORDER: [StlKind; 19] = [
    StlKind::PriorityQueue,
    StlKind::Stack,
    StlKind::Queue,
    StlKind::Hash,
    StlKind::Tree,
    StlKind::ForwardList,
    StlKind::List,
    StlKind::Deque,
    StlKind::Array,
    StlKind::VectorBool,
    StlKind::Vector,
    StlKind::String,
    StlKind::Iterator,
    StlKind::SharedPtr,
    StlKind::UniquePtr,
    StlKind::WeakPtr,
    StlKind::Pair,
    StlKind::Tuple,
    StlKind::Bitset,
];

fn bit(k: StlKind) -> u32 {
    1 << (k as u32)
}

/// The kind of the type spelled `t`, by its outermost template alone: a
/// `vector<set<int>>` is a vector. What the memory view goes by.
pub fn kind_of(t: &str) -> Option<StlKind> {
    let head = own_name(t)?;
    if head == "vector" {
        return Some(if is_vector_bool(t) {
            StlKind::VectorBool
        } else {
            StlKind::Vector
        });
    }
    Some(match head {
        "priority_queue" => StlKind::PriorityQueue,
        "stack" => StlKind::Stack,
        "queue" => StlKind::Queue,
        "unordered_multimap" | "unordered_multiset" | "unordered_map" | "unordered_set" => {
            StlKind::Hash
        }
        "multimap" | "multiset" | "map" | "set" => StlKind::Tree,
        "forward_list" => StlKind::ForwardList,
        "list" => StlKind::List,
        "deque" => StlKind::Deque,
        "array" => StlKind::Array,
        "basic_string" => StlKind::String,
        "__normal_iterator" | "_Deque_iterator" => StlKind::Iterator,
        "shared_ptr" => StlKind::SharedPtr,
        "unique_ptr" => StlKind::UniquePtr,
        "weak_ptr" => StlKind::WeakPtr,
        "pair" => StlKind::Pair,
        "tuple" => StlKind::Tuple,
        "bitset" => StlKind::Bitset,
        _ => return None,
    })
}

/// The name of the outermost template of `t`, without its scope. `None`
/// for anything that is not one template, such as `A<B>::C`.
fn own_name(t: &str) -> Option<&str> {
    let t = t.trim();
    let open = t.find('<').filter(|_| t.ends_with('>'))?;
    let mut depth = 0;
    let whole = t.char_indices().skip_while(|c| c.0 < open).all(|(i, c)| {
        depth += match c {
            '<' => 1,
            '>' => -1,
            _ => 0,
        };
        depth > 0 || i + 1 == t.len()
    });
    let name = t[..open].trim_end();
    whole.then(|| name.rsplit("::").next().unwrap_or(name))
}

/// Registers the STL decoders (ahead of the generic struct decoder).
pub fn register(r: &mut Registry) {
    r.register(Box::new(StlDecoder));
}

/// The kinds whose `match` accepts the type string `t`.
pub fn kinds_of(t: &str) -> u32 {
    let mut m = 0;
    if word_angle(t, "priority_queue", false) {
        m |= bit(StlKind::PriorityQueue);
    }
    if word_angle(t, "stack", true) {
        m |= bit(StlKind::Stack);
    }
    if word_angle(t, "queue", true) && !t.contains("priority_queue") {
        m |= bit(StlKind::Queue);
    }
    // `/unordered_(multimap|multiset|map|set)\s*</`
    if NODE_HASH.iter().any(|w| word_angle(t, w, false)) {
        m |= bit(StlKind::Hash);
    }
    // `/\b(multimap|multiset|map|set)\s*</`
    if NODE_TREE.iter().any(|w| word_angle(t, w, true)) {
        m |= bit(StlKind::Tree);
    }
    if word_angle(t, "forward_list", false) {
        m |= bit(StlKind::ForwardList);
    }
    if word_angle(t, "list", true) && !t.contains("forward_list") {
        m |= bit(StlKind::List);
    }
    if word_angle(t, "deque", true) {
        m |= bit(StlKind::Deque);
    }
    if word_angle(t, "array", true) {
        m |= bit(StlKind::Array);
    }
    let vb = is_vector_bool(t);
    if vb {
        m |= bit(StlKind::VectorBool);
    }
    if !vb && head_angle(t, "vector").is_some() {
        m |= bit(StlKind::Vector);
    }
    if t.contains("basic_string") || has_word(t, "string") {
        m |= bit(StlKind::String);
    }
    // `/__normal_iterator\s*</ || /_Deque_iterator\s*</`
    if word_angle(t, "__normal_iterator", false) || word_angle(t, "_Deque_iterator", false) {
        m |= bit(StlKind::Iterator);
    }
    // `/^(?:std::)?shared_ptr\s*</` and the like (anchored, so the
    // `__shared_ptr<T, _Lp>` base does not match).
    if head_angle(t, "shared_ptr").is_some() {
        m |= bit(StlKind::SharedPtr);
    }
    if head_angle(t, "unique_ptr").is_some() {
        m |= bit(StlKind::UniquePtr);
    }
    if head_angle(t, "weak_ptr").is_some() {
        m |= bit(StlKind::WeakPtr);
    }
    if head_angle(t, "pair").is_some() {
        m |= bit(StlKind::Pair);
    }
    if word_angle(t, "tuple", true) {
        m |= bit(StlKind::Tuple);
    }
    if word_angle(t, "bitset", true) {
        m |= bit(StlKind::Bitset);
    }
    m
}

const NODE_HASH: [&str; 4] = [
    "unordered_multimap",
    "unordered_multiset",
    "unordered_map",
    "unordered_set",
];
const NODE_TREE: [&str; 4] = ["multimap", "multiset", "map", "set"];

/// `nodeKind`: the leftmost of these words (`\b…\b`), first alternative
/// first; `container` when none.
const NODE_KINDS: [&str; 10] = [
    "unordered_multimap",
    "unordered_multiset",
    "unordered_map",
    "unordered_set",
    "multimap",
    "multiset",
    "forward_list",
    "list",
    "map",
    "set",
];

pub fn node_kind(t: &str) -> &'static str {
    (0..t.len())
        .find_map(|i| NODE_KINDS.into_iter().find(|w| word_at(t, i, w)))
        .unwrap_or("container")
}

/// Whether [`node_kind`] can call `t` a `map` or an `unordered_map`.
pub(crate) fn names_map(t: &str) -> bool {
    has_word(t, "map") || has_word(t, "unordered_map")
}

/// `PAIR_KINDS`.
fn pair_kind(k: &str) -> bool {
    matches!(
        k,
        "map" | "multimap" | "unordered_map" | "unordered_multimap"
    )
}

/// A type's parse, kept per type id for the model (see
/// [`Scratch::stl`](super::Scratch)).
pub struct TypeInfo {
    pub mask: u32,
    /// [`kind_of`] as a mask, for the memory view.
    own: u32,
    /// One of the small types of [`value`].
    value: Option<value::ValueKind>,
    /// `elem` and `node_elem` as the memory view spells them.
    short_elem: Box<str>,
    short_node: Box<str>,
    /// `prettyType(templateArg(type))`.
    elem: Box<str>,
    /// `templateArg(type)` (the adaptors show it unprettified).
    raw_elem: Box<str>,
    heap_kind: HeapKind,
    /// `typeBits(type)`: a bitset's N, 0 when none.
    bits: u32,
    /// `topLevelTemplateArgs(type).length`: a tuple's declared arity.
    arity: u32,
    /// `nodeKind(type)`, and whether it is one of `PAIR_KINDS`.
    node_kind: &'static str,
    node_pair: bool,
    /// `elemLabel(type, pairKind)`: `templateArg(type, 0)`, or the first
    /// two joined by `,` for a map kind.
    node_elem: Box<str>,
    /// Where the library's own pointers are, from the start of the object
    /// (see [`own_pointers`]).
    pointers: Box<[u64]>,
    /// `elem`, `raw_elem`, `node_elem` and the short ones interned in the arena of that
    /// generation.
    interned: Option<(u64, [Str; 5])>,
}

/// [`TypeInfo`] with its strings interned for the current arena.
#[derive(Clone, Copy)]
pub struct Info {
    pub mask: u32,
    pub elem: Str,
    pub raw_elem: Str,
    pub heap_kind: HeapKind,
    pub bits: u32,
    pub arity: u32,
    pub node_kind: &'static str,
    pub node_pair: bool,
    pub node_elem: Str,
    /// The container's declared type.
    pub ty: TypeId,
}

fn type_info(t: &str) -> TypeInfo {
    let mask = kinds_of(t);
    let raw = template_arg(t, 0);
    let node_kind = node_kind(t);
    let node_pair = pair_kind(node_kind);
    let node_elem: Box<str> = if node_pair {
        format!("{raw},{}", template_arg(t, 1)).into()
    } else {
        raw.into()
    };
    let short = |n: usize| {
        let mut s = String::new();
        write_short_type(&mut s, &pretty_type(template_arg(t, n)));
        s
    };
    let short_elem = short(0);
    let short_node = if pair_kind(own_name(t).unwrap_or("")) {
        format!("{short_elem}, {}", short(1))
    } else {
        short_elem.clone()
    };
    TypeInfo {
        mask,
        own: kind_of(t).map_or(0, bit),
        value: value::kind_of(t),
        short_elem: short_elem.into(),
        short_node: short_node.into(),
        elem: pretty_type(raw).into(),
        raw_elem: raw.into(),
        heap_kind: classify_heap(t),
        bits: type_bits(t),
        arity: top_level_template_args(t).len() as u32,
        node_kind,
        node_pair,
        node_elem,
        pointers: Box::default(),
        interned: None,
    }
}

/// The cached [`Info`] of `ty` (parsed once per type per model).
pub fn info(cx: &mut DecodeCx, ty: TypeId) -> Info {
    let i = ty.0 as usize;
    if i >= cx.st.stl.len() {
        cx.st
            .stl
            .resize_with(cx.model.types().len().max(i + 1), || None);
    }
    if cx.st.stl[i].is_none() {
        let mut t = type_info(cx.model.type_name(ty));
        // A library alias (`element_type`) still names the type under it.
        let core = cx.model.type_name(cx.model.strip_typedefs(ty));
        if core != cx.model.type_name(ty) {
            let c = type_info(core);
            t = if t.mask == 0 {
                TypeInfo { mask: 0, ..c }
            } else {
                TypeInfo {
                    own: c.own,
                    value: c.value,
                    short_elem: c.short_elem,
                    short_node: c.short_node,
                    ..t
                }
            };
        }
        if (t.mask | t.own) & BUILT != 0 {
            let mut at = Vec::new();
            own_pointers(cx.model, ty, 0, &mut at);
            t.pointers = at.into();
        }
        cx.st.stl[i] = Some(t);
    }
    let g = cx.arena.generation();
    let shown = cx.st.shown;
    let ti = cx.st.stl[i].as_mut().unwrap();
    let names = match ti.interned {
        Some((gen, names)) if gen == g => names,
        _ => {
            let names = [
                &ti.elem,
                &ti.raw_elem,
                &ti.node_elem,
                &ti.short_elem,
                &ti.short_node,
            ]
            .map(|s| cx.arena.intern(s));
            ti.interned = Some((g, names));
            names
        }
    };
    let [elem, raw_elem, node_elem, short_elem, short_node] = names;
    let mut inf = Info {
        mask: ti.mask,
        elem,
        raw_elem,
        heap_kind: ti.heap_kind,
        bits: ti.bits,
        arity: ti.arity,
        node_kind: ti.node_kind,
        node_pair: ti.node_pair,
        node_elem,
        ty,
    };
    if shown {
        inf.mask = ti.own;
        inf.elem = short_elem;
        inf.raw_elem = short_elem;
        inf.node_elem = short_node;
    }
    inf
}

/// The pointee type of the first member named `name` in `ty`'s layout
/// (depth first through bases and members): the element type of a buffer
/// a container must decode itself ([`DecodeCx::heap_for_inline`]). Only
/// called in frames decoded from another step.
pub fn member_target(m: &DwarfModel, ty: TypeId, name: &str) -> Option<TypeId> {
    fn go(m: &DwarfModel, ty: TypeId, name: &str, depth: u32) -> Option<TypeId> {
        if depth > 16 {
            return None;
        }
        for f in m.fields_of(m.strip_typedefs(ty)) {
            if m.name(f.name) == name {
                return super::pointer::target_of(m, f.ty);
            }
            if let Some(t) = go(m, f.ty, name, depth + 1) {
                return Some(t);
            }
        }
        None
    }
    go(m, ty, name, 0)
}

/// [`DecodeCx::heap_for_inline`] for member `name`'s buffer at `addr`.
pub fn buffer(cx: &mut DecodeCx, inf: &Info, name: &str, addr: u64) -> Option<CellId> {
    let t = if cx.collects_heap() {
        None
    } else {
        member_target(cx.model, inf.ty, name)
    };
    cx.heap_for_inline(addr, t)
}

/// Every STL container: a struct whose shown type some kind matches.
pub struct StlDecoder;

/// The kinds whose constructor sets every pointer of their own. The others
/// are only their elements.
const BUILT: u32 = {
    let mut m = 0;
    let kinds = [
        StlKind::PriorityQueue,
        StlKind::Stack,
        StlKind::Queue,
        StlKind::Hash,
        StlKind::Tree,
        StlKind::ForwardList,
        StlKind::List,
        StlKind::Deque,
        StlKind::VectorBool,
        StlKind::Vector,
        StlKind::String,
        StlKind::SharedPtr,
        StlKind::UniquePtr,
        StlKind::WeakPtr,
        StlKind::Iterator,
    ];
    let mut i = 0;
    while i < kinds.len() {
        m |= 1 << (kinds[i] as u32);
        i += 1;
    }
    m
};

/// The offsets of the `_M_…` pointers inside `ty`, its bases and members
/// included. A comparator's own members have other names, and a union's
/// may rightly be unset.
fn own_pointers(m: &DwarfModel, ty: TypeId, from: u64, out: &mut Vec<u64>) {
    let core = m.strip_typedefs(ty);
    if matches!(m.ty(core), Type::Struct { is_union: true, .. }) {
        return;
    }
    for f in m.fields_of(core) {
        let at = from + f.offset;
        match m.ty(m.strip_typedefs(f.ty)) {
            Type::Pointer { .. } if m.name(f.name).starts_with("_M_") => out.push(at),
            Type::Struct { .. } => own_pointers(m, f.ty, at, out),
            _ => {}
        }
    }
}

/// What stands in for the container at `addr` outside its lifetime: a
/// pointer its constructor sets holds nothing yet, or what it owned was
/// freed. A smart pointer's or an iterator's object can be freed behind its
/// back, so one is only ever "not set yet".
fn outside_lifetime(cx: &mut DecodeCx, addr: u64, ty: TypeId) -> Option<&'static str> {
    use crate::memory::Access;
    const SMART: u32 = 1 << StlKind::Iterator as u32
        | 1 << StlKind::SharedPtr as u32
        | 1 << StlKind::UniquePtr as u32
        | 1 << StlKind::WeakPtr as u32;
    let mask = info(cx, ty).mask;
    if mask & BUILT == 0 {
        return None;
    }
    let owns = mask & SMART == 0;
    let t = cx.st.stl[ty.0 as usize].as_ref()?;
    let mut freed = false;
    for &p in &t.pointers {
        let mut b = [0; 8];
        match cx.mem.read(addr.wrapping_add(p), &mut b) {
            Access::Uninit | Access::PartialUninit => return Some("<UNINITIALIZED>"),
            Access::Ok if owns => {
                let to = cx.mem.allocation_at(u64::from_le_bytes(b));
                freed |= to.is_some_and(|a| a.freed_raw.is_some());
            }
            _ => {}
        }
    }
    freed.then_some("<DESTROYED>")
}

impl Decoder for StlDecoder {
    fn matches(&self, m: &DwarfModel, ty: TypeId) -> bool {
        let core = m.strip_typedefs(ty);
        let known = |t: &str| kinds_of(t) != 0 || value::kind_of(t).is_some();
        matches!(m.ty(core), Type::Struct { .. })
            && (known(m.type_name(ty)) || known(m.type_name(core)))
    }

    fn decode(&self, cx: &mut DecodeCx, at: CellId, addr: u64, ty: TypeId, name: &str) {
        // The library's internals, holding whatever was there before, say
        // nothing about a container whose line has not run, or that is gone.
        let instead = (cx.st.shown && !cx.st.raw_stl)
            .then(|| outside_lifetime(cx, addr, ty))
            .flatten();
        if let Some(text) = instead {
            let size = cx.elem_size(ty) as usize;
            cx.mem.note(|l| l.opaque(addr, size));
            cx.begin(at, name);
            let (ty_s, ty_q) = cx.type_strs(ty, cx.model.type_name(ty));
            let short = super::pointer::shown_type(cx, ty);
            let c = cx.arena.cell_mut(at);
            c.address = Some(crate::model::Addr::Num(addr));
            c.ty = Some(ty_s);
            c.pointer_type = short;
            return super::scalar::text_value(cx, at, addr, ty_q, text);
        }
        decode_struct(cx, at, addr, ty, name);
        // Whether a container is shown at all, and how, can hang on any
        // byte of the object itself. Only an array is just its elements.
        if cx.mem.log.is_some() {
            let i = ty.0 as usize;
            if i >= cx.st.kinds.len() {
                cx.st.kinds.resize(cx.model.types().len().max(i + 1), None);
            }
            let mask = *cx.st.kinds[i].get_or_insert_with(|| kinds_of(cx.model.type_name(ty)));
            if mask != 0 && mask != bit(StlKind::Array) {
                let size = cx.elem_size(ty) as usize;
                cx.mem.note(|l| l.opaque(addr, size));
            }
        }
        if cx.st.raw_stl {
            return;
        }
        let mut inf = info(cx, ty);
        if cx.st.shown {
            // A deque is read from the parts of its own two iterators.
            if name.starts_with("_M_") {
                inf.mask &= !bit(StlKind::Iterator);
            }
            if let Some(v) = cx.st.stl[ty.0 as usize].as_ref().and_then(|t| t.value) {
                return value::decode(cx, at, addr, ty, v);
            }
        }
        for k in ORDER {
            if inf.mask & bit(k) == 0 {
                continue;
            }
            let done = match k {
                StlKind::PriorityQueue | StlKind::Stack | StlKind::Queue => {
                    adaptor::decode(cx, at, k, &inf)
                }
                StlKind::Hash => hash::hash(cx, at, &inf),
                StlKind::Tree => tree::tree(cx, at, &inf),
                StlKind::ForwardList => list::forward_list(cx, at, &inf),
                StlKind::List => list::list(cx, at, &inf),
                StlKind::Deque => contiguous::deque(cx, at, &inf),
                StlKind::Array => contiguous::array(cx, at, &inf),
                StlKind::VectorBool => contiguous::vector_bool(cx, at, &inf),
                StlKind::Vector => contiguous::vector(cx, at, &inf),
                StlKind::String => contiguous::string(cx, at, &inf),
                StlKind::Iterator | StlKind::SharedPtr | StlKind::UniquePtr | StlKind::WeakPtr => {
                    pointerlike::decode(cx, at, k)
                }
                StlKind::Pair => structlike::pair(cx, at),
                StlKind::Tuple => structlike::tuple(cx, at, &inf),
                StlKind::Bitset => structlike::bitset(cx, at, &inf),
            };
            if done {
                return;
            }
        }
    }
}

// ------------------------------------------------------------ the tree --

/// A cell's children (empty when it has none).
pub fn kids(a: &CellArena, i: CellId) -> CellRange {
    a.cell(i).children.unwrap_or_default()
}

/// `findMember`: the first cell named `name` in `i`'s subtree, `i` itself
/// included, depth first.
pub fn find_member(a: &CellArena, i: CellId, name: &str) -> Option<CellId> {
    if a.get(a.cell(i).name) == name {
        return Some(i);
    }
    let ch = kids(a, i);
    (ch.start..ch.start + ch.len).find_map(|k| find_member(a, k, name))
}

/// [`find_member`] of the library's own part `name` of container `i`. In
/// the memory view a variable that has the same name is not taken for it.
pub fn part(cx: &DecodeCx, i: CellId, name: &str) -> Option<CellId> {
    if !cx.st.shown {
        return find_member(cx.arena, i, name);
    }
    kids(cx.arena, i)
        .indices()
        .find_map(|k| find_member(cx.arena, k as CellId, name))
}

/// `findPointer`: the target address of that member when it is a
/// reference cell.
pub fn find_pointer(a: &CellArena, i: CellId, name: &str) -> Option<u64> {
    let m = find_member(a, i, name)?;
    target_of(a, m)
}

/// A reference cell's numeric target.
pub fn target_of(a: &CellArena, i: CellId) -> Option<u64> {
    let c = a.cell(i);
    match (c.kind, c.target_address) {
        (Kind::Reference, Some(crate::model::Addr::Num(t))) => Some(t),
        _ => None,
    }
}

/// A cell's numeric address.
pub fn addr_of(a: &CellArena, i: CellId) -> Option<u64> {
    super::num_addr(a.cell(i))
}

/// `idSegment(name, index)`: `[12]` is `12`; otherwise runs of characters
/// outside `[a-zA-Z0-9_-]` become `-` and leading/trailing `-` go; an empty
/// result is the index (`item` without one).
pub fn push_id_segment(out: &mut String, name: &str, index: Option<usize>) {
    let b = name.as_bytes();
    if let [b'[', mid @ .., b']'] = b {
        if !mid.is_empty() && mid.iter().all(u8::is_ascii_digit) {
            out.push_str(&name[1..name.len() - 1]);
            return;
        }
    }
    let start = out.len();
    let ok = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'-';
    let mut run = false;
    for &c in b {
        if ok(c) {
            if c != b'-' || out.len() > start {
                out.push(c as char);
            }
            run = false;
        } else if !run {
            if out.len() > start {
                out.push('-');
            }
            run = true;
        }
    }
    while out.len() > start && out.ends_with('-') {
        out.pop();
    }
    if out.len() == start {
        match index {
            Some(i) => super::push_u64(out, i as u64),
            None => out.push_str("item"),
        }
    }
}

/// `<parent>-<idSegment(name, index)>` in the arena.
pub fn child_id(cx: &mut DecodeCx, parent: Str, name: Str, index: usize) -> Str {
    let mut tmp = std::mem::take(&mut cx.st.tmp);
    tmp.clear();
    tmp.push_str(cx.arena.get(name));
    let mk = cx.arena.mark();
    cx.arena.push_copy(parent);
    cx.arena.push("-");
    push_id_segment(cx.arena.text_mut(), &tmp, Some(index));
    cx.st.tmp = tmp;
    cx.arena.since(mk)
}

/// `<parent>-<index>`: the id of child `[index]`, built without a buffer.
pub fn index_id(cx: &mut DecodeCx, parent: Str, index: usize) -> Str {
    let mk = cx.arena.mark();
    cx.arena.push_copy(parent);
    cx.arena.push("-");
    super::push_u64(cx.arena.text_mut(), index as u64);
    cx.arena.since(mk)
}

/// `rebaseCell(cell, id, name)` without copying: sets `i`'s id and
/// rebases every descendant under it.
pub fn rebase(cx: &mut DecodeCx, i: CellId, id: Str) {
    cx.arena.cell_mut(i).id = id;
    let ch = kids(cx.arena, i);
    for j in 0..ch.len {
        let k = ch.start + j;
        let nm = cx.arena.cell(k).name;
        let cid = child_id(cx, id, nm, j as usize);
        rebase(cx, k, cid);
    }
}

/// `containerChild(parent, child, name, index)` on cell `i` in place: the
/// name (when given), then the id under `parent_id`, descendants rebased.
pub fn adopt(cx: &mut DecodeCx, i: CellId, parent_id: Str, name: Option<Str>, index: usize) {
    if let Some(n) = name {
        cx.arena.cell_mut(i).name = n;
    }
    let nm = cx.arena.cell(i).name;
    let id = child_id(cx, parent_id, nm, index);
    rebase(cx, i, id);
}

/// Whether a cell in `r` or below is a decoded STL value (so the raw
/// buffer would read differently).
pub fn has_container(a: &CellArena, r: CellRange) -> bool {
    (r.start..r.start + r.len).any(|k| {
        let c = a.cell(k);
        c.container_kind.is_some() || c.children.is_some_and(|ch| has_container(a, ch))
    })
}

/// Today's heap pass decodes containers against the *raw* heap (the
/// decoded roots replace them only afterwards), so a container inside a
/// heap value inlines its buffer's elements undecoded. Fills `dst` with
/// that raw view of `ty` at `addr`: the value as decoded with every STL
/// decoder off. It claims nothing new (this step already claimed the same
/// memory's blocks) and consumes nothing.
pub fn decode_raw(cx: &mut DecodeCx, dst: CellId, addr: u64, ty: TypeId, name: &str) {
    let was = std::mem::replace(&mut cx.st.raw_stl, true);
    let src = std::mem::replace(&mut cx.source, crate::model::Source::Heap);
    cx.decode(dst, addr, ty, name);
    cx.source = src;
    cx.st.raw_stl = was;
}

/// The cells a container shows for elements `r` of heap root `root`
/// (base `base`): `r` itself, or, inside a heap value where the raw
/// elements differ, a raw decode of them (see [`decode_raw`]).
pub fn elements_for(cx: &mut DecodeCx, base: u64, r: CellRange) -> (CellRange, bool) {
    if cx.st.shown || cx.source != crate::model::Source::Heap || !has_container(cx.arena, r) {
        return (r, false);
    }
    let Some(&(root, t)) = cx.st.heap_ix.get(&base) else {
        return (r, false);
    };
    let first = kids(cx.arena, root).start;
    let es = cx.elem_size(t);
    let out = cx.arena.alloc(r.len);
    let mut ib = [0u8; 24];
    for j in 0..r.len {
        let i = (r.start - first + j) as u64;
        let nm = super::index_name(i, &mut ib);
        decode_raw(cx, out.start + j, base + i * es, t, nm);
    }
    (out, true)
}

/// [`adopt`] as `[index]` (the name set only when `rename`), building the
/// id from the index directly: the hot path for element children.
pub fn adopt_index(cx: &mut DecodeCx, i: CellId, parent_id: Str, index: usize, rename: bool) {
    if rename {
        let n = index_str(cx.arena, index);
        cx.arena.cell_mut(i).name = n;
    }
    let id = index_id(cx, parent_id, index);
    if kids(cx.arena, i).len == 0 {
        cx.arena.cell_mut(i).id = id;
    } else {
        rebase(cx, i, id);
    }
}

/// Copies cell `src` and its whole subtree into slot `dst`.
pub fn deep_copy_into(a: &mut CellArena, dst: CellId, src: CellId) {
    let c = *a.cell(src);
    *a.cell_mut(dst) = c;
    if let Some(ch) = c.children {
        let r = a.alloc(ch.len);
        for j in 0..ch.len {
            deep_copy_into(a, r.start + j, ch.start + j);
        }
        a.cell_mut(dst).children = Some(r);
    }
}

/// A fresh copy of the cells `r`, subtrees included.
pub fn deep_copy_range(a: &mut CellArena, r: CellRange) -> CellRange {
    let out = a.alloc(r.len);
    for j in 0..r.len {
        deep_copy_into(a, out.start + j, r.start + j);
    }
    out
}

/// `[i]`, in this step's text.
pub fn index_str(a: &mut CellArena, i: usize) -> Str {
    let mut b = [0u8; 24];
    let s = super::index_name(i as u64, &mut b);
    a.str(s)
}

/// Turns cell `at` into a container (`{...cell, kind: "container", ...}`).
#[allow(clippy::too_many_arguments)]
pub fn set_container(
    cx: &mut DecodeCx,
    at: CellId,
    kind: &str,
    children: CellRange,
    length: Option<u32>,
    elem: Option<Str>,
    display: Str,
) {
    let ck = cx.arena.intern(kind);
    let c = cx.arena.cell_mut(at);
    c.kind = Kind::Container;
    c.container_kind = Some(ck);
    c.children = Some(children);
    c.length = length;
    c.element_type = elem;
    c.display_value = display;
}

/// `<head><elem>> · <n>` (`vector<int> · 3`).
pub fn sized_label(cx: &mut DecodeCx, head: &str, elem: Str, n: u64) -> Str {
    let mk = cx.arena.mark();
    cx.arena.push(head);
    cx.arena.push("<");
    cx.arena.push_copy(elem);
    cx.arena.push("> \u{b7} ");
    super::push_u64(cx.arena.text_mut(), n);
    cx.arena.since(mk)
}

/// `parseInt(s, 10)`: leading whitespace, a sign, then digits (as a
/// double); `None` for NaN.
pub fn js_parse_int(s: &str) -> Option<f64> {
    let t = s.trim_start();
    let (neg, t) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let n = t.bytes().take_while(u8::is_ascii_digit).count();
    if n == 0 {
        return None;
    }
    let v: f64 = t[..n].parse().ok()?;
    Some(if neg { -v } else { v })
}

// -------------------------------------------------------- type strings --

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn skip_ws(b: &[u8], mut j: usize) -> usize {
    while j < b.len() && b[j].is_ascii_whitespace() {
        j += 1;
    }
    j
}

/// `/\bw\s*</` (or `/w\s*</` without the boundary).
fn word_angle(t: &str, w: &str, boundary: bool) -> bool {
    let b = t.as_bytes();
    t.match_indices(w).any(|(i, _)| {
        if boundary && i > 0 && is_word(b[i - 1]) {
            return false;
        }
        let j = skip_ws(b, i + w.len());
        b.get(j) == Some(&b'<')
    })
}

/// `/\bw\b/` at byte `i`.
fn word_at(t: &str, i: usize, w: &str) -> bool {
    let b = t.as_bytes();
    let e = i + w.len();
    (i == 0 || !is_word(b[i - 1]))
        && b[i..].starts_with(w.as_bytes())
        && (e == b.len() || !is_word(b[e]))
}

/// `/\bw\b/`.
fn has_word(t: &str, w: &str) -> bool {
    t.match_indices(w).any(|(i, _)| word_at(t, i, w))
}

/// `/^(?:std::)?w\s*</`: the index just past `<`.
fn head_angle(t: &str, w: &str) -> Option<usize> {
    let s = t.strip_prefix("std::").unwrap_or(t);
    let off = t.len() - s.len();
    if !s.starts_with(w) {
        return None;
    }
    let b = t.as_bytes();
    let j = skip_ws(b, off + w.len());
    (b.get(j) == Some(&b'<')).then_some(j + 1)
}

/// `VECTOR_BOOL_RE`: `/^(?:std::)?vector\s*<\s*bool[\s,>]/`.
fn is_vector_bool(t: &str) -> bool {
    let Some(j) = head_angle(t, "vector") else {
        return false;
    };
    let b = t.as_bytes();
    let j = skip_ws(b, j);
    t[j..].starts_with("bool")
        && b.get(j + 4)
            .is_some_and(|&c| c.is_ascii_whitespace() || c == b',' || c == b'>')
}

/// `templateArg(type, n)`: the n-th argument of the outermost `<…>`,
/// split at depth-0 commas (counting `<>` only).
pub fn template_arg(t: &str, n: usize) -> &str {
    let open = t.find('<').map_or(0, |i| i + 1);
    let close = match t.rfind('>') {
        Some(c) => c,
        // `slice(open, -1)`: drops the last character (whole, not a byte
        // of a UTF-8 one).
        None => t.char_indices().next_back().map_or(0, |(i, _)| i),
    };
    if close < open {
        return "";
    }
    let inner = &t[open..close];
    let (mut depth, mut start, mut idx) = (0i32, 0usize, 0usize);
    for (i, c) in inner.bytes().enumerate() {
        match c {
            b'<' => depth += 1,
            b'>' => depth -= 1,
            b',' if depth == 0 => {
                if idx == n {
                    return inner[start..i].trim();
                }
                idx += 1;
                start = i + 1;
            }
            _ => {}
        }
    }
    if idx == n {
        inner[start..].trim()
    } else {
        ""
    }
}

/// `topLevelTemplateArgs(type)`: the outermost `<…>`'s arguments, split
/// at commas outside `<> () {}`.
pub fn top_level_template_args(t: &str) -> Vec<&str> {
    let (Some(open), Some(close)) = (t.find('<'), t.rfind('>')) else {
        return Vec::new();
    };
    if close <= open {
        return Vec::new();
    }
    let inner = &t[open + 1..close];
    let mut out = Vec::new();
    let (mut depth, mut start) = (0i32, 0usize);
    for (i, c) in inner.bytes().enumerate() {
        match c {
            b'<' | b'(' | b'{' => depth += 1,
            b'>' | b')' | b'}' => depth -= 1,
            b',' if depth == 0 => {
                out.push(inner[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    let tail = inner[start..].trim();
    if !tail.is_empty() {
        out.push(tail);
    }
    out
}

/// `classifyHeap`: `greater` → min, `less` or no comparator → max, else
/// custom.
fn classify_heap(t: &str) -> HeapKind {
    let args = top_level_template_args(t);
    match args.get(2) {
        None => HeapKind::Max,
        Some(&"") => HeapKind::Max,
        Some(c) if has_word(c, "greater") => HeapKind::Min,
        Some(c) if has_word(c, "less") => HeapKind::Max,
        Some(_) => HeapKind::Custom,
    }
}

/// `typeBits`: N of the first `bitset<N`, 0 when none.
fn type_bits(t: &str) -> u32 {
    let b = t.as_bytes();
    for (i, _) in t.match_indices("bitset") {
        let j = skip_ws(b, i + 6);
        if b.get(j) != Some(&b'<') {
            continue;
        }
        let j = skip_ws(b, j + 1);
        let n = b[j..].iter().take_while(|c| c.is_ascii_digit()).count();
        if n == 0 {
            continue;
        }
        return t[j..j + n].parse().unwrap_or(u32::MAX);
    }
    0
}

/// Matches `\s*<lit>` token by token from `j` (each literal's own spaces
/// are not flexible); returns the end.
fn tokens(b: &[u8], mut j: usize, toks: &[&str]) -> Option<usize> {
    for t in toks {
        j = skip_ws(b, j);
        if !b[j..].starts_with(t.as_bytes()) {
            return None;
        }
        j += t.len();
    }
    Some(j)
}

/// Appends the learner-facing spelling: no `std::`, and none of the
/// arguments a container fills in by itself (its allocator, order, hash and
/// buffer). A custom policy stays.
pub fn write_short_type(out: &mut String, ty: &str) {
    let ty = ty.trim();
    // `vector<string>[15]`: what comes after the type stays.
    if let Some(end) = ty.rfind('>').filter(|_| ty.ends_with(']')) {
        let sizes = &ty[end + 1..];
        if sizes.trim_start().starts_with('[') {
            write_short_type(out, &ty[..=end]);
            out.push_str(sizes);
            return;
        }
    }
    let mut head = ty;
    for scope in ["std::", "__cxx11::"] {
        head = head.strip_prefix(scope).unwrap_or(head);
    }
    let (Some(open), true) = (head.find('<'), head.ends_with('>')) else {
        out.push_str(head);
        return;
    };
    let name = head[..open].trim_end();
    // `A<B>::C<D>` is not one template.
    let mut depth = 0;
    let whole = head.char_indices().skip(open).all(|(i, c)| {
        depth += match c {
            '<' => 1,
            '>' => -1,
            _ => 0,
        };
        depth > 0 || i + 1 == head.len()
    });
    if !whole || name.contains(char::is_whitespace) {
        out.push_str(head);
        return;
    }
    let args = top_level_template_args(head);
    out.push_str(name);
    out.push('<');
    for (i, arg) in args.iter().enumerate() {
        let arg = arg.trim();
        let plain = arg.trim_start_matches("std::");
        let filled_in = i > 0
            && ([
                "allocator<",
                "less<",
                "hash<",
                "equal_to<",
                "char_traits<",
                "default_delete<",
            ]
            .iter()
            .any(|d| plain.starts_with(d))
                || (matches!(name, "priority_queue" | "queue" | "stack")
                    && i == 1
                    && ["vector<", "deque<"].iter().any(|d| plain.starts_with(d))));
        if filled_in {
            continue;
        }
        if i > 0 {
            out.push_str(", ");
        }
        write_short_type(out, arg);
    }
    out.push('>');
}

/// `prettyType`: every `std::__cxx11::basic_string<char, std::char_traits
/// <char>, std::allocator<char> >` (either prefix optional) becomes
/// `string`.
pub fn pretty_type(t: &str) -> String {
    const TOKS: [&str; 13] = [
        "<",
        "char",
        ",",
        "std::char_traits",
        "<",
        "char",
        ">",
        ",",
        "std::allocator",
        "<",
        "char",
        ">",
        ">",
    ];
    let b = t.as_bytes();
    let mut out = String::with_capacity(t.len());
    let mut i = 0;
    let mut copied = 0;
    while i < b.len() {
        let mut p = i;
        if b[p..].starts_with(b"std::") {
            p += 5;
        }
        if b[p..].starts_with(b"__cxx11::") {
            p += 9;
        }
        if b[p..].starts_with(b"basic_string") {
            if let Some(e) = tokens(b, p + 12, &TOKS) {
                out.push_str(&t[copied..i]);
                out.push_str("string");
                i = e;
                copied = e;
                continue;
            }
        }
        i += 1;
        while i < b.len() && !t.is_char_boundary(i) {
            i += 1;
        }
    }
    out.push_str(&t[copied..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        let k = |t| kinds_of(t);
        assert_eq!(k("vector<int, std::allocator<int> >"), bit(StlKind::Vector));
        assert_eq!(
            k("vector<bool, std::allocator<bool> >"),
            bit(StlKind::VectorBool)
        );
        assert_eq!(k("_Vector_base<int, std::allocator<int> >"), 0);
        assert_eq!(
            k("stack<int, std::deque<int, std::allocator<int> > >"),
            bit(StlKind::Stack) | bit(StlKind::Deque)
        );
        assert_eq!(
            k("priority_queue<int, std::vector<int, std::allocator<int> >, std::less<int> >"),
            bit(StlKind::PriorityQueue)
        );
        assert_eq!(k("string"), bit(StlKind::String));
        assert_eq!(k("my_string"), 0);
        assert_eq!(k("pair<int, int>"), bit(StlKind::Pair));
        assert_eq!(
            k("_Deque_iterator<int, int&, int*>"),
            bit(StlKind::Iterator)
        );
        assert_eq!(
            k("__gnu_cxx::__normal_iterator<int*, std::vector<int, std::allocator<int> > >"),
            bit(StlKind::Iterator)
        );
        assert_eq!(k("shared_ptr<int>"), bit(StlKind::SharedPtr));
        assert_eq!(
            k("std::unique_ptr<int, std::default_delete<int> >"),
            bit(StlKind::UniquePtr)
        );
        assert_eq!(k("weak_ptr<int>"), bit(StlKind::WeakPtr));
        // Anchored: the base classes do not match.
        assert_eq!(k("__shared_ptr<int, (__gnu_cxx::_Lock_policy)2>"), 0);
        assert_eq!(k("__weak_ptr<int, (__gnu_cxx::_Lock_policy)2>"), 0);
        assert_eq!(k("bitset<8>"), bit(StlKind::Bitset));
    }

    /// Non-ASCII type names (a UTF-8 struct name) never slice inside a
    /// character: every type-string helper the decoders run per type.
    #[test]
    fn utf8_type_names_do_not_panic() {
        for t in [
            "vector<Café, std::allocator<Café> >",
            "map<Ünï, Café, std::less<Ünï>, std::allocator<std::pair<Ünï const, Café> > >",
            "éset<int>",
            "Café",
        ] {
            let _ = type_info(t);
            let _ = node_kind(t);
            let _ = pretty_type(t);
        }
        assert_eq!(node_kind("vector<Café>"), "container");
        assert_eq!(node_kind("vector<std::set<Café> >"), "set");
        // A non-ASCII letter is not a word character for JS's `\b`.
        assert_eq!(node_kind("émap<int, int>"), "map");
        let m = "map<Ünï, Café, std::less<Ünï>, std::allocator<std::pair<Ünï const, Café> > >";
        assert_eq!(node_kind(m), "map");
        assert_eq!(template_arg(m, 1), "Café");
        assert_eq!(kinds_of(m), bit(StlKind::Tree));
    }

    #[test]
    fn type_strings() {
        let v = "vector<std::__cxx11::basic_string<char, std::char_traits<char>, std::allocator<char> >, std::allocator<std::__cxx11::basic_string<char, std::char_traits<char>, std::allocator<char> > > >";
        assert_eq!(pretty_type(template_arg(v, 0)), "string");
        // The regex consumes only the inner `>`s: the outer spacing stays.
        assert_eq!(pretty_type(v), "vector<string, std::allocator<string > >");
        assert_eq!(template_arg("array<int, 3>", 1), "3");
        assert_eq!(
            classify_heap("priority_queue<int, std::vector<int>, std::greater<int> >"),
            HeapKind::Min
        );
        assert_eq!(
            classify_heap("priority_queue<int, std::vector<int>, Cmp>"),
            HeapKind::Custom
        );
        assert_eq!(type_bits("bitset<8ul>"), 8);
        let mut s = String::new();
        push_id_segment(&mut s, "<anon_field>#2", Some(0));
        assert_eq!(s, "anon_field-2");
        s.clear();
        push_id_segment(&mut s, "[12]", None);
        assert_eq!(s, "12");
        s.clear();
        push_id_segment(&mut s, "<>", Some(3));
        assert_eq!(s, "3");
        assert_eq!(js_parse_int(" 42abc"), Some(42.0));
        assert_eq!(js_parse_int("<UNINITIALIZED>"), None);
    }
}
