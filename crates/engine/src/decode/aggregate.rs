//! Structs, unions and arrays: the old printer's `Te_TyStOrUn` /
//! `Te_TyArray` output after `vg_to_opt_trace.py`, then
//! `decodeMemoryValue`'s `C_STRUCT` / `C_ARRAY` /
//! `C_MULTIDIMENSIONAL_ARRAY` branches.
//!
//! - struct and union members (base classes as `<anon_field>`, a repeat as
//!   `<anon_field>#2`, …; artificial and static members are not members) are
//!   ordered by their address string, stably, as the Python sorted them;
//!   union members all sit at the union's address, so they keep their
//!   order. The cell's `type` and `displayValue` are the outermost typedef's
//!   name, else the struct's (`<anonymous>` when unnamed).
//! - a one-dimensional array is `array` of `[i]` children, shown as
//!   `<first child's type>[n]`; a multi-dimensional one is shown as
//!   `array[2][3]` with one `[i]` row per outer index (address `null`, its
//!   raw value the row's flat slice) down to the leaves.

use super::{index_name, push_addr, DecodeCx, Decoder, Registry};
use crate::dwarf::{DwarfModel, Type, TypeId};
use crate::model::{Addr, CellRange, Kind, Raw};
use smallvec::SmallVec;
use std::fmt::Write as _;

pub struct StructDecoder;
pub struct ArrayDecoder;

impl Decoder for StructDecoder {
    fn matches(&self, m: &DwarfModel, ty: TypeId) -> bool {
        matches!(m.ty(m.strip_typedefs(ty)), Type::Struct { .. })
    }

    fn plain(&self, all: &Registry, m: &DwarfModel, ty: TypeId) -> bool {
        let fields = m.fields_of(m.strip_typedefs(ty));
        fields.iter().all(|f| all.plain(m, f.ty))
    }

    fn decode(&self, cx: &mut DecodeCx, at: u32, addr: u64, ty: TypeId, name: &str) {
        decode_struct(cx, at, addr, ty, name);
        if cx.st.shown {
            name_captures(cx, at);
        }
    }
}

/// A lambda, for the memory view: its captures under the names the program
/// gave them (GCC calls them `__k`).
fn name_captures(cx: &mut DecodeCx, at: u32) {
    let c = *cx.arena.cell(at);
    let r = c.children.unwrap_or_default();
    let captures = |a: &crate::model::CellArena| {
        let mut fields = a.cells(r).iter().map(|f| a.get(f.name));
        r.len > 0 && fields.all(|n| n.len() > 2 && n.starts_with("__"))
    };
    if cx.arena.get(c.display_value) != "<anonymous>" || !captures(cx.arena) {
        return;
    }
    for i in r.start..r.start + r.len {
        let name = cx.arena.cell(i).name;
        cx.arena.cell_mut(i).name = name.sub(2, name.len() - 2);
    }
    cx.arena.cell_mut(at).display_value = cx.arena.intern("lambda");
}

/// One member as the old JSON had it: field index, `#k` suffix (0: none).
#[derive(Clone, Copy)]
struct Member {
    field: usize,
    dup: u32,
    addr: u64,
}

/// The generic struct decoder (also the fallback STL decoders build on).
pub fn decode_struct(cx: &mut DecodeCx, at: u32, addr: u64, ty: TypeId, name: &str) {
    let m = cx.model;
    let core = m.strip_typedefs(ty);
    let shown = m.type_name(ty);
    let fields = m.fields_of(core);
    let mut members: SmallVec<[Member; 16]> = SmallVec::new();
    for (i, f) in fields.iter().enumerate() {
        let fname = m.name(f.name);
        let mut dup = 0;
        if fname.starts_with("<anon") {
            // `_dup_aware_pairs`: the k-th repeat of an `<anon…>` key is `#k+1`.
            let seen = fields[..i]
                .iter()
                .filter(|g| m.name(g.name) == fname)
                .count() as u32;
            if seen > 0 {
                dup = seen + 1;
            }
        }
        members.push(Member {
            field: i,
            dup,
            addr: addr.wrapping_add(f.offset),
        });
    }
    members.sort_by(|x, y| super::addr_str_cmp(x.addr, y.addr));

    cx.begin(at, name);
    let (ty_s, ty_q) = cx.type_strs(ty, shown);
    let kids = cx.arena.alloc(members.len() as u32);
    {
        let c = cx.arena.cell_mut(at);
        c.kind = Kind::Struct;
        c.address = Some(Addr::Num(addr));
        c.ty = Some(ty_s);
        c.display_value = ty_s;
        c.children = Some(kids);
    }
    let p = cx.push_prefix(name);
    // A node container keeps its node override active over its members
    // (tracer patch 0003; see `stl::node`).
    let ov = super::stl::node::override_for(cx, core);
    if let Some(o) = ov {
        cx.st.node_ovs.push(o);
    }
    // `<anon_field>#k` labels, built without a heap buffer (a node struct
    // with two bases has one per node).
    let mut nb: super::StackBuf<128>;
    let mut long = String::new();
    for (j, mb) in members.iter().enumerate() {
        let f = &fields[mb.field];
        let fname = m.name(f.name);
        let fty = if fname == "_M_storage" && !cx.st.node_ovs.is_empty() {
            super::stl::node::storage_type(cx, core).unwrap_or(f.ty)
        } else {
            f.ty
        };
        let label: &str = if mb.dup > 0 {
            nb = super::StackBuf::new();
            if write!(nb, "{fname}#{}", mb.dup).is_ok() {
                nb.as_str()
            } else {
                long.clear();
                let _ = write!(long, "{fname}#{}", mb.dup);
                &long
            }
        } else {
            fname
        };
        let at = kids.start + j as u32;
        match f.bits {
            Some(bits) => super::scalar::decode_bits(cx, at, mb.addr, fty, label, bits),
            None => cx.decode(at, mb.addr, fty, label),
        }
    }
    if ov.is_some() {
        cx.st.node_ovs.pop();
    }
    cx.pop_prefix(p);

    // ["C_STRUCT", addr, type, [name, value], ...]
    let mk = cx.arena.mark();
    {
        let t = cx.arena.text_mut();
        t.push_str("[\"C_STRUCT\",\"");
        push_addr(t, addr);
        t.push_str("\",");
    }
    cx.arena.push_copy(ty_q);
    for j in 0..kids.len {
        let (cname, craw) = {
            let c = cx.arena.cell(kids.start + j);
            (c.name, c.raw)
        };
        // Member names are identifiers or `<anon_field>#k`: no escapes.
        cx.arena.push(",[\"");
        cx.arena.push_copy(cname);
        cx.arena.push("\",");
        push_raw(cx, craw);
        cx.arena.push("]");
    }
    cx.arena.push("]");
    let raw = cx.arena.since(mk);
    cx.arena.cell_mut(at).raw = Raw::Json(raw);
}

/// Appends a child's raw JSON (see [`crate::model::CellArena::push_raw`]).
fn push_raw(cx: &mut DecodeCx, r: Raw) {
    cx.arena.push_raw(r);
}

/// Finishes a one-dimensional array cell over `kids` (already decoded):
/// `["C_ARRAY", addr, …]`, `type` `array`, shown as `<first child's
/// type>[n]`. `name` is set when the cell is not begun yet.
pub fn finish_array(cx: &mut DecodeCx, at: u32, addr: u64, kids: CellRange, _name: Option<&str>) {
    // `["C_ARRAY", addr, …]`, spelled out only if shown or embedded.
    let raw = Raw::Array { addr, kids };
    let first_ty = (kids.len > 0)
        .then(|| cx.arena.cell(kids.start).ty)
        .flatten();
    let mk = cx.arena.mark();
    if let Some(t) = first_ty {
        cx.arena.push_copy(t);
    }
    cx.arena.push_fmt(format_args!("[{}]", kids.len));
    let dv = cx.arena.since(mk);
    let ty_s = cx.arena.intern("array");
    let c = cx.arena.cell_mut(at);
    c.kind = Kind::Array;
    c.address = Some(Addr::Num(addr));
    c.ty = Some(ty_s);
    c.length = Some(kids.len);
    c.children = Some(kids);
    c.display_value = dv;
    c.raw = raw;
}

impl Decoder for ArrayDecoder {
    fn matches(&self, m: &DwarfModel, ty: TypeId) -> bool {
        matches!(m.ty(m.strip_typedefs(ty)), Type::Array { .. })
    }

    fn plain(&self, all: &Registry, m: &DwarfModel, ty: TypeId) -> bool {
        match m.ty(m.strip_typedefs(ty)) {
            Type::Array { elem, .. } => all.plain(m, *elem),
            _ => false,
        }
    }

    fn decode(&self, cx: &mut DecodeCx, at: u32, addr: u64, ty: TypeId, name: &str) {
        let m = cx.model;
        let (elem, dims) = match m.ty(m.strip_typedefs(ty)) {
            Type::Array { elem, dims } => (*elem, dims.clone()),
            _ => return,
        };
        // An unknown bound (a VLA, a flexible member) made the old printer
        // assert; show an empty array rather than guess.
        let total: u64 = if dims.contains(&0) {
            0
        } else {
            dims.iter().product()
        };
        let es = cx.elem_size(elem);
        cx.begin(at, name);
        cx.arena.cell_mut(at).sequence_end = addr.saturating_add(total.saturating_mul(es));
        let p = cx.push_prefix(name);
        if dims.len() < 2 {
            let kids = cx.arena.alloc(total as u32);
            let mut ib = [0u8; 24];
            for i in 0..total {
                let nm = index_name(i, &mut ib);
                cx.decode(kids.start + i as u32, addr + i * es, elem, nm);
            }
            cx.pop_prefix(p);
            finish_array(cx, at, addr, kids, None);
            return;
        }
        // Leaves in flat order, under nested rows.
        let rows = multi(cx, &dims, addr, es, elem, &mut 0);
        cx.pop_prefix(p);
        let mk = cx.arena.mark();
        {
            let t = cx.arena.text_mut();
            t.push_str("[\"C_MULTIDIMENSIONAL_ARRAY\",\"");
            push_addr(t, addr);
            t.push_str("\",[");
            for (i, d) in dims.iter().enumerate() {
                if i > 0 {
                    t.push(',');
                }
                let _ = write!(t, "{d}");
            }
            t.push(']');
        }
        push_leaf_raws(cx, rows, dims.len() - 1, &mut false);
        cx.arena.push("]");
        let raw = cx.arena.since(mk);
        let dv = dims_label(cx, &dims);
        let ty_s = cx.arena.intern("array");
        let c = cx.arena.cell_mut(at);
        c.kind = Kind::Array;
        c.address = Some(Addr::Num(addr));
        c.ty = Some(ty_s);
        c.length = Some(rows.len);
        c.children = Some(rows);
        c.display_value = dv;
        c.raw = Raw::Json(raw);
    }
}

/// `array[d0][d1]…`
fn dims_label(cx: &mut DecodeCx, dims: &[u64]) -> crate::model::Str {
    let mk = cx.arena.mark();
    cx.arena.push("array[");
    for (i, d) in dims.iter().enumerate() {
        if i > 0 {
            cx.arena.push("][");
        }
        cx.arena.push_fmt(format_args!("{d}"));
    }
    cx.arena.push("]");
    cx.arena.since(mk)
}

/// Appends `,leaf` for every leaf under `cells`, `depth` row levels down,
/// in flat order (`first` drops the comma before the very first one).
fn push_leaf_raws(cx: &mut DecodeCx, cells: CellRange, depth: usize, first: &mut bool) {
    for i in cells.indices() {
        let c = *cx.arena.cell(i as u32);
        match (depth, c.children) {
            (0, _) | (_, None) => {
                if !std::mem::take(first) {
                    cx.arena.push(",");
                }
                push_raw(cx, c.raw);
            }
            (d, Some(ch)) => push_leaf_raws(cx, ch, d - 1, first),
        }
    }
}

/// `buildMultiDimensionalChildren`: the cells for `dims` (at least one)
/// under the current prefix, leaves taken from the flat element sequence
/// starting at `*next`.
fn multi(
    cx: &mut DecodeCx,
    dims: &[u64],
    base: u64,
    es: u64,
    elem: TypeId,
    next: &mut u64,
) -> CellRange {
    let count = dims[0];
    let kids = cx.arena.alloc(count as u32);
    let mut ib = [0u8; 24];
    if dims.len() <= 1 {
        for i in 0..count {
            let nm = index_name(i, &mut ib);
            let at = kids.start + i as u32;
            cx.decode(at, base + *next * es, elem, nm);
            *next += 1;
        }
        return kids;
    }
    let rest = &dims[1..];
    for i in 0..count {
        let at = kids.start + i as u32;
        let nm = index_name(i, &mut ib);
        cx.begin(at, nm);
        let p = cx.push_prefix(nm);
        let sub = multi(cx, rest, base, es, elem, next);
        cx.arena.cell_mut(at).sequence_end = base + *next * es;
        cx.pop_prefix(p);
        // rawValue: the row's flat slice of leaf encodings.
        let mk = cx.arena.mark();
        cx.arena.push("[");
        push_leaf_raws(cx, sub, rest.len() - 1, &mut true);
        cx.arena.push("]");
        let raw = cx.arena.since(mk);
        let dv = dims_label(cx, rest);
        let ty_s = cx.arena.intern("array");
        let c = cx.arena.cell_mut(at);
        c.kind = Kind::Array;
        c.address = None;
        c.ty = Some(ty_s);
        c.length = Some(sub.len);
        c.children = Some(sub);
        c.display_value = dv;
        c.raw = Raw::Json(raw);
    }
    kids
}
