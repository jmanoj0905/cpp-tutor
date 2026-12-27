//! What the node containers (`list.rs`, `tree.rs`, `hash.rs`) share: the
//! old printer's node-payload override (tracer patch 0003) and
//! `viz/stl/nodeChain.ts`'s walks, payload adoption and container cells.
//!
//! # The node override (patch 0003)
//!
//! A node container's pointers are typed as the erased node base
//! (`_List_node_base*`, `_Rb_tree_node_base*`, …), which holds no value.
//! While the old printer decoded a struct named like a node container
//! (`list<`, `map<`, `unordered_set<`, …, after an optional `std::`), it
//! kept an override active: a pointer whose pointee (through typedefs and
//! qualifiers) is that family's base struct decodes its heap block as the
//! derived node (`_List_node<int>`, `_Rb_tree_node<std::pair<int const,
//! int> >`, `_Hash_node<…, false>`), and a member named `_M_storage` of
//! the derived node or one of its bases is typed as the payload (the
//! node's first template argument) instead of its raw `__aligned_membuf`.
//! Overrides nest as a stack, innermost first. [`NodeOv`] is one entry:
//! [`super::super::aggregate::decode_struct`] pushes it, the pointer
//! decoder redirects through [`redirect`], and a block deferred past the
//! heap depth limit keeps the override it was claimed under.
//!
//! # Walks
//!
//! `heapByAddress` is this row's heap roots ([`Scratch::heap_ix`](crate::decode::Scratch)).
//! A walk reads only decoded node cells, never memory, so it is bounded by
//! the live blocks this row claimed; a node that is not one stops it
//! incomplete, and the container falls back to placeholders. A block still
//! waiting past the depth limit is decoded on demand, and in a frame
//! decoded from another step (which claims nothing) the node is claimed
//! from that step's memory ([`DecodeCx::heap_for_inline`]).

use super::{
    addr_of, adopt_index, decode_raw, find_member, find_pointer, has_container, js_parse_int, kids,
    Info,
};
use crate::decode::{CellId, DecodeCx};
use crate::dwarf::{DwarfModel, Type, TypeId};
use crate::model::{Cell, CellRange, Kind, Raw, Source, Str};

/// `WALK_CAP`.
pub const WALK_CAP: usize = 100_000;

/// One active node override.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeOv {
    /// The erased node base's struct name (`_List_node_base`).
    pub base: &'static str,
    /// The derived node type.
    pub derived: TypeId,
    /// The payload type `_M_storage` reads as, when it resolved.
    pub payload: Option<TypeId>,
}

struct Family {
    prefix: &'static str,
    base: &'static str,
    node: &'static str,
    pair: bool,
    hash: bool,
}

const fn fam(
    prefix: &'static str,
    base: &'static str,
    node: &'static str,
    pair: bool,
    hash: bool,
) -> Family {
    Family {
        prefix,
        base,
        node,
        pair,
        hash,
    }
}

/// `pg_node_families`, in its order.
const FAMILIES: [Family; 10] = [
    fam(
        "forward_list<",
        "_Fwd_list_node_base",
        "_Fwd_list_node",
        false,
        false,
    ),
    fam("list<", "_List_node_base", "_List_node", false, false),
    fam("set<", "_Rb_tree_node_base", "_Rb_tree_node", false, false),
    fam(
        "multiset<",
        "_Rb_tree_node_base",
        "_Rb_tree_node",
        false,
        false,
    ),
    fam("map<", "_Rb_tree_node_base", "_Rb_tree_node", true, false),
    fam(
        "multimap<",
        "_Rb_tree_node_base",
        "_Rb_tree_node",
        true,
        false,
    ),
    fam(
        "unordered_set<",
        "_Hash_node_base",
        "_Hash_node",
        false,
        true,
    ),
    fam(
        "unordered_multiset<",
        "_Hash_node_base",
        "_Hash_node",
        false,
        true,
    ),
    fam(
        "unordered_map<",
        "_Hash_node_base",
        "_Hash_node",
        true,
        true,
    ),
    fam(
        "unordered_multimap<",
        "_Hash_node_base",
        "_Hash_node",
        true,
        true,
    ),
];

/// `pg_template_arg`: the `wanted`-th argument after the first `<`, ending
/// at the depth-0 `>`, trimmed of spaces.
fn old_template_arg(name: &str, wanted: usize) -> &str {
    let Some(lt) = name.find('<') else {
        return "";
    };
    let b = name.as_bytes();
    let (mut arg, mut depth, mut start) = (0usize, 0i32, lt + 1);
    let mut i = lt + 1;
    while i < b.len() {
        match b[i] {
            b'<' => depth += 1,
            b'>' => {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            }
            b',' if depth == 0 => {
                if arg == wanted {
                    break;
                }
                arg += 1;
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if arg != wanted {
        return "";
    }
    name[start..i].trim_matches(' ')
}

/// A complete struct named `name` (whitespace ignored).
fn find_struct(m: &DwarfModel, name: &str) -> Option<TypeId> {
    let t = m.find_type(name)?;
    match m.ty(t) {
        Type::Struct { size, .. } if *size > 0 => Some(t),
        _ => None,
    }
}

/// `pg_node_payload_typeR`: the derived node's first template argument,
/// by name (a struct must be complete), else its DWARF template argument.
fn payload_of(m: &DwarfModel, derived: TypeId) -> Option<TypeId> {
    let Type::Struct { name, .. } = m.ty(derived) else {
        return None;
    };
    let elem = old_template_arg(m.name(*name), 0);
    if elem.is_empty() {
        return None;
    }
    let by_name = m.find_type(elem).filter(|&t| match m.ty(t) {
        Type::Struct { size, .. } => *size > 0,
        _ => true,
    });
    by_name.or_else(|| m.template_args(derived).first().copied())
}

/// `pg_resolve_node_override` for a struct named `name`. Runs once per
/// type (cached in [`Scratch`](crate::decode::Scratch)).
fn resolve(m: &DwarfModel, name: &str) -> Option<NodeOv> {
    let n = name.strip_prefix("std::").unwrap_or(name);
    // A name matches at most one family: the first whose prefix it has.
    let f = FAMILIES.iter().find(|f| n.starts_with(f.prefix))?;
    let a0 = old_template_arg(n, 0);
    if a0.is_empty() {
        return None;
    }
    let a1 = if f.pair { old_template_arg(n, 1) } else { "" };
    if f.pair && a1.is_empty() {
        return None;
    }
    for v in 0..4u32 {
        if (!f.pair && v & 1 != 0) || (!f.hash && v & 2 != 0) {
            continue;
        }
        let elem = if !f.pair {
            a0.to_string()
        } else if v & 1 != 0 {
            format!("std::pair<const {a0}, {a1}>")
        } else {
            format!("std::pair<{a0} const, {a1}>")
        };
        let cand = if f.hash {
            let flag = if v & 2 != 0 { "true" } else { "false" };
            format!("{}<{elem}, {flag}>", f.node)
        } else {
            format!("{}<{elem}>", f.node)
        };
        if let Some(d) = find_struct(m, &cand) {
            return Some(NodeOv {
                base: f.base,
                derived: d,
                payload: payload_of(m, d),
            });
        }
    }
    None
}

/// The override struct type `core` (typedefs stripped) pushes, if any.
pub fn override_for(cx: &mut DecodeCx, core: TypeId) -> Option<NodeOv> {
    let i = core.0 as usize;
    if let Some(Some(v)) = cx.st.node_fam.get(i) {
        return *v;
    }
    let m = cx.model;
    let v = match m.ty(core) {
        Type::Struct { name, .. } => {
            let n = m.name(*name);
            // Cheap reject before any formatting.
            if n.contains('<') {
                resolve(m, n)
            } else {
                None
            }
        }
        _ => None,
    };
    if i >= cx.st.node_fam.len() {
        cx.st.node_fam.resize(m.types().len().max(i + 1), None);
    }
    cx.st.node_fam[i] = Some(v);
    v
}

/// The pointer decoder's redirect: the target to decode a pointee block
/// as, and the override that chose it.
pub fn redirect(cx: &DecodeCx, target: TypeId) -> (TypeId, Option<NodeOv>) {
    if cx.st.node_ovs.is_empty() {
        return (target, None);
    }
    let m = cx.model;
    let Type::Struct { name, .. } = m.ty(m.strip_typedefs(target)) else {
        return (target, None);
    };
    let n = m.name(*name);
    match cx.st.node_ovs.iter().rev().find(|o| o.base == n) {
        Some(o) => (o.derived, Some(*o)),
        None => (target, None),
    }
}

/// `pg_is_self_or_base`: `base` is `derived` or a transitive base class.
pub(crate) fn is_self_or_base(m: &DwarfModel, derived: TypeId, base: TypeId, depth: u32) -> bool {
    if derived == base {
        return true;
    }
    if depth > 8 {
        return false;
    }
    m.fields_of(derived).iter().any(|f| {
        m.name(f.name) == "<anon_field>"
            && is_self_or_base(m, m.strip_typedefs(f.ty), base, depth + 1)
    })
}

/// `pg_storage_payload_typeR`: the type a `_M_storage` member of struct
/// `owner` reads as under the active overrides.
pub fn storage_type(cx: &DecodeCx, owner: TypeId) -> Option<TypeId> {
    cx.st.node_ovs.iter().rev().find_map(|o| {
        o.payload
            .filter(|_| is_self_or_base(cx.model, o.derived, owner, 0))
    })
}

// ------------------------------------------------------------- the walks --

/// `heapByAddress.get(addr)`: this row's root for the node block at
/// `addr`, decoding a deferred one now, or, in a frame decoded from another
/// step, claiming it from that step's memory under override `ov`.
pub fn node_root(cx: &mut DecodeCx, addr: u64, ov: Option<NodeOv>) -> Option<CellId> {
    if let Some(&(r, _)) = cx.st.heap_ix.get(&addr) {
        return Some(r);
    }
    if let Some(r) = cx.take_deferred(addr) {
        return Some(r);
    }
    let ov = ov?;
    if cx.collects_heap() {
        return None;
    }
    cx.st.node_ovs.push(ov);
    let r = cx.heap_for_inline(addr, Some(ov.derived));
    cx.st.node_ovs.pop();
    r
}

/// `walkChainNodes`: from `head`, follow member `ptr` of each node until
/// null, `stop`, or [`WALK_CAP`]. The visited `(address, root)` pairs are
/// left in `out`. Complete when null-terminated (`stop` none) or back at
/// `stop`; only then are the nodes consumed.
pub fn walk_chain(
    cx: &mut DecodeCx,
    head: Option<u64>,
    ptr: &str,
    stop: Option<u64>,
    ov: Option<NodeOv>,
    out: &mut Vec<(u64, CellId)>,
) -> bool {
    out.clear();
    let mut cur = head;
    while let Some(c) = cur {
        if c == 0 || Some(c) == stop || out.len() >= WALK_CAP {
            break;
        }
        let Some(root) = node_root(cx, c, ov) else {
            return false;
        };
        out.push((c, root));
        cur = find_pointer(cx.arena, root, ptr);
    }
    let complete = stop.is_none() || cur == stop;
    if complete {
        mark_fresh(cx, out);
    }
    complete
}

/// `trustedTreeWalk`: in order from `root` over `_M_left` / `_M_right`,
/// failing on a revisit, [`WALK_CAP`] nodes or a missing node; complete
/// also needs `expected` nodes when known. Iterative, in the recursive
/// version's visiting order.
pub fn walk_tree(
    cx: &mut DecodeCx,
    root: Option<u64>,
    expected: Option<u32>,
    ov: Option<NodeOv>,
    out: &mut Vec<(u64, CellId)>,
) -> bool {
    out.clear();
    let mut seen = std::mem::take(&mut cx.st.node_seen);
    let mut dfs = std::mem::take(&mut cx.st.node_dfs);
    seen.clear();
    dfs.clear();
    // `visit`'s entry: Err on failure, Ok(None) for a null child.
    let enter = |cx: &mut DecodeCx,
                 seen: &mut crate::fxhash::FxHashSet<u64>,
                 a: Option<u64>|
     -> Result<Option<(u64, CellId)>, ()> {
        let Some(a) = a.filter(|&a| a != 0) else {
            return Ok(None);
        };
        if seen.contains(&a) || seen.len() >= WALK_CAP {
            return Err(());
        }
        let r = node_root(cx, a, ov).ok_or(())?;
        seen.insert(a);
        Ok(Some((a, r)))
    };
    let mut ok = true;
    match enter(cx, &mut seen, root) {
        Err(()) => ok = false,
        Ok(Some((a, r))) => dfs.push((a, r, 0u8)),
        Ok(None) => {}
    }
    while ok {
        let Some(top) = dfs.last_mut() else { break };
        let (a, r, state) = *top;
        match state {
            0 => {
                top.2 = 1;
                let l = find_pointer(cx.arena, r, "_M_left");
                match enter(cx, &mut seen, l) {
                    Err(()) => ok = false,
                    Ok(Some((la, lr))) => dfs.push((la, lr, 0)),
                    Ok(None) => {}
                }
            }
            1 => {
                top.2 = 2;
                out.push((a, r));
                let rt = find_pointer(cx.arena, r, "_M_right");
                match enter(cx, &mut seen, rt) {
                    Err(()) => ok = false,
                    Ok(Some((ra, rr))) => dfs.push((ra, rr, 0)),
                    Ok(None) => {}
                }
            }
            _ => {
                dfs.pop();
            }
        }
    }
    let complete = ok && expected.is_none_or(|n| out.len() == n as usize);
    if complete {
        // Every visited node is in `out` once the walk completes.
        mark_fresh(cx, out);
    }
    cx.st.node_seen = seen;
    cx.st.node_dfs = dfs;
    complete
}

/// Consumes the walked nodes. A node another container consumed first
/// keeps its address with the top bit set in `out`, so its payload is
/// copied rather than rebased in place.
fn mark_fresh(cx: &mut DecodeCx, out: &mut [(u64, CellId)]) {
    for e in out.iter_mut() {
        if !cx.st.consumed.insert(e.0) {
            e.0 |= SHARED;
        }
    }
}

const SHARED: u64 = 1 << 63;

/// `collectNodePayloads` plus `relabelEntry`: one child per node, the
/// first member named in `names` (`findPayloadMember`), adopted as `[i]`
/// under container `at`; a map entry's `first` / `second` read `key` /
/// `value`. `None` when some node has no payload member.
pub fn collect_payloads(
    cx: &mut DecodeCx,
    at: CellId,
    nodes: &[(u64, CellId)],
    names: &[&str],
    relabel: bool,
    ov: Option<NodeOv>,
) -> Option<CellRange> {
    // All found first: a node without one leaves nothing allocated.
    let mut found = std::mem::take(&mut cx.st.stl_ids);
    found.clear();
    for &(_, root) in nodes {
        match names.iter().find_map(|n| find_member(cx.arena, root, n)) {
            Some(p) => found.push(p),
            None => {
                cx.st.stl_ids = found;
                return None;
            }
        }
    }
    let r = cx.arena.alloc(nodes.len() as u32);
    let pid = cx.arena.cell(at).id;
    let heap = !cx.st.shown && cx.source == Source::Heap;
    let mut ib = [0u8; 24];
    for (j, &(a, _)) in nodes.iter().enumerate() {
        let p = found[j];
        let dst = r.start + j as u32;
        // Inside a heap value today's walk saw the raw node (see
        // `elements_for`): re-decode a payload holding a decoded STL value.
        let raw_t = ov
            .and_then(|o| o.payload)
            .filter(|_| heap && has_container(cx.arena, CellRange { start: p, len: 1 }));
        match (raw_t, addr_of(cx.arena, p)) {
            (Some(t), Some(pa)) => {
                let nm = crate::decode::index_name(j as u64, &mut ib);
                decode_raw(cx, dst, pa, t, nm);
            }
            _ if a & SHARED != 0 => super::deep_copy_into(cx.arena, dst, p),
            _ => {
                let c = *cx.arena.cell(p);
                *cx.arena.cell_mut(dst) = c;
            }
        }
        adopt_index(cx, dst, pid, j, true);
        if relabel {
            let ch = kids(cx.arena, dst);
            for k in ch.start..ch.start + ch.len {
                let to = match cx.arena.get(cx.arena.cell(k).name) {
                    "first" => "key",
                    "second" => "value",
                    _ => continue,
                };
                let s = cx.arena.intern(to);
                cx.arena.cell_mut(k).name = s;
            }
        }
    }
    cx.st.stl_ids = found;
    Some(r)
}

// ----------------------------------------------------- container cells --

/// `scalarInt`: `parseInt(displayValue, 10)` of member `name` when a
/// non-negative integer.
pub fn scalar_int(cx: &DecodeCx, at: CellId, name: &str) -> Option<f64> {
    let m = find_member(cx.arena, at, name)?;
    let v = js_parse_int(cx.arena.get(cx.arena.cell(m).display_value))?;
    (v >= 0.0 && v.fract() == 0.0).then_some(v)
}

/// `<kind><<elem>> · ` into the arena, the count left to the caller.
fn label_head(cx: &mut DecodeCx, kind: &str, elem: Str) -> u32 {
    let mk = cx.arena.mark();
    cx.arena.push(kind);
    cx.arena.push("<");
    cx.arena.push_copy(elem);
    cx.arena.push("> \u{b7} ");
    mk
}

/// `realNodeContainer`.
pub fn real(cx: &mut DecodeCx, at: CellId, kind: &str, elem: Str, children: CellRange) {
    let mk = label_head(cx, kind, elem);
    crate::decode::push_u64(cx.arena.text_mut(), children.len as u64);
    let dv = cx.arena.since(mk);
    let ck = cx.arena.intern(kind);
    let c = cx.arena.cell_mut(at);
    c.kind = Kind::Container;
    c.container_kind = Some(ck);
    c.children = Some(children);
    c.length = Some(children.len);
    c.element_type = Some(elem);
    c.display_value = dv;
}

/// `nodeContainer`: `count` opaque `?` children (none, and `· ?`, when
/// the count is unknown or past [`WALK_CAP`]), marked `placeholders`.
pub fn placeholder(cx: &mut DecodeCx, at: CellId, kind: &str, elem: Str, count: Option<f64>) {
    let count = count.filter(|&n| n <= WALK_CAP as f64).map(|n| n as u32);
    let mk = label_head(cx, kind, elem);
    match count {
        Some(n) => crate::decode::push_u64(cx.arena.text_mut(), n as u64),
        None => cx.arena.push("?"),
    }
    let dv = cx.arena.since(mk);
    let children = count.map(|n| {
        let r = cx.arena.alloc(n);
        let (pid, source) = {
            let c = cx.arena.cell(at);
            (c.id, c.source)
        };
        let q = cx.arena.intern("?");
        for i in 0..n {
            let mk = cx.arena.mark();
            cx.arena.push_copy(pid);
            cx.arena.push("/");
            crate::decode::push_u64(cx.arena.text_mut(), i as u64);
            let id = cx.arena.since(mk);
            let name = super::index_str(cx.arena, i as usize);
            *cx.arena.cell_mut(r.start + i) = Cell {
                id,
                name,
                source,
                kind: Kind::Scalar,
                address: None,
                ty: None,
                display_value: q,
                raw: Raw::Null,
                ..Cell::default()
            };
        }
        r
    });
    let ck = cx.arena.intern(kind);
    let c = cx.arena.cell_mut(at);
    c.kind = Kind::Container;
    c.container_kind = Some(ck);
    c.placeholders = Some(true);
    c.children = children;
    c.length = count;
    c.display_value = dv;
}

/// The override of container `inf` (its own struct's).
pub fn container_ov(cx: &mut DecodeCx, inf: &Info) -> Option<NodeOv> {
    let core = cx.model.strip_typedefs(inf.ty);
    override_for(cx, core)
}
