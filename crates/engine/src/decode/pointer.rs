//! Pointers and references: the old printer's `Te_TyPtr` / `Te_TyRef`
//! output, then `decodeMemoryValue`'s pointer branch.
//!
//! - type `pointer` always (typedef names are dropped, as before);
//! - a null pointer is the scalar `0x0`; any other value is a reference cell
//!   `-> 0x…` whose `targetAddress` [`super::links`] resolves against the
//!   final visible tree (stack, globals or heap; a pointer into a string
//!   literal or a freed block, or a garbage value, stays unresolved);
//! - a value inside a heap block claims the block (see the module docs of
//!   [`super`]): a live one is decoded right away, depth first, as the old
//!   printer recursed, into a heap root `["C_ARRAY", base, …]` of the
//!   pointer's target type.

use super::{index_name, push_addr, scalar, DecodeCx, Decoder, Defined};
use crate::dwarf::{DwarfModel, Type, TypeId};
use crate::memory::Allocation;
use crate::model::ids::push_sanitised_part;
use crate::model::{Addr, CellArena, Kind, Raw, Source};

pub struct PointerDecoder;

/// The target type of a pointer or reference type (after typedefs).
pub fn target_of(m: &DwarfModel, ty: TypeId) -> Option<TypeId> {
    match m.ty(m.strip_typedefs(ty)) {
        Type::Pointer { target, .. } | Type::Reference { target, .. } => Some(*target),
        _ => None,
    }
}

/// Built once per declared type and arena, even for a large array of pointers.
fn spelling(model: &DwarfModel, ty: TypeId, depth: u8) -> String {
    if depth == 32 {
        return "?".into();
    }
    // `const` of a pointer follows it; of anything else it comes first.
    let (mut constant, mut inner) = (false, ty);
    while let Type::Qual { target, is_const } = model.ty(inner) {
        constant |= is_const;
        inner = *target;
    }
    let core = model.strip_typedefs(ty);
    let pointer = |target: TypeId, sign: &str| {
        let to = spelling(model, target, depth + 1);
        // `int (*)[3]`: the sign goes before the bounds.
        match to.split_once('[') {
            Some((elem, dims))
                if matches!(model.ty(model.strip_typedefs(target)), Type::Array { .. }) =>
            {
                format!("{elem} ({sign})[{dims}")
            }
            _ => format!("{to}{sign}"),
        }
    };
    let name = match model.ty(core) {
        Type::Pointer { target, .. } => {
            let p = pointer(*target, "*");
            return if constant { format!("{p} const") } else { p };
        }
        Type::Reference { target, rvalue } => {
            return pointer(*target, if *rvalue { "&&" } else { "&" })
        }
        Type::Array { elem, dims } => {
            let mut s = spelling(model, *elem, depth + 1);
            for d in dims {
                s.push_str(&format!("[{d}]"));
            }
            s
        }
        _ => {
            let mut label = String::new();
            super::stl::write_short_type(
                &mut label,
                &super::stl::pretty_type(model.type_name(inner)),
            );
            label
        }
    };
    if constant {
        format!("const {name}")
    } else {
        name
    }
}

/// `ty` as the memory view spells it, interned once per type.
pub(crate) fn shown_type(cx: &mut DecodeCx, ty: TypeId) -> crate::model::Str {
    *cx.st
        .pointer_names
        .entry(ty)
        .or_insert_with(|| cx.arena.intern(&spelling(cx.model, ty, 0)))
}

impl Decoder for PointerDecoder {
    fn matches(&self, m: &DwarfModel, ty: TypeId) -> bool {
        target_of(m, ty).is_some()
    }

    fn decode(&self, cx: &mut DecodeCx, at: u32, addr: u64, ty: TypeId, name: &str) {
        let target = target_of(cx.model, ty).unwrap_or(TypeId::VOID);
        cx.begin(at, name);
        let (ty_s, ty_q) = cx.type_strs(ty, "pointer");
        let shown = shown_type(cx, ty);
        let is_reference = matches!(
            cx.model.ty(cx.model.strip_typedefs(ty)),
            Type::Reference { .. }
        );
        {
            let c = cx.arena.cell_mut(at);
            c.address = Some(Addr::Num(addr));
            c.ty = Some(ty_s);
            c.pointer_type = shown;
            c.is_reference = is_reference;
        }
        let mut b = [0u8; 8];
        let v = match cx.check(addr, &mut b) {
            Defined::NoAccess => return scalar::text_value(cx, at, addr, ty_q, "<UNALLOCATED>"),
            Defined::Uninit => return scalar::text_value(cx, at, addr, ty_q, "<UNINITIALIZED>"),
            Defined::Value => u64::from_le_bytes(b),
        };
        let m = cx.arena.mark();
        {
            let t = cx.arena.text_mut();
            t.push_str("[\"C_DATA\",\"");
            push_addr(t, addr);
            t.push_str("\",\"pointer\",\"");
            push_addr(t, v);
            t.push_str("\"]");
        }
        let raw = cx.arena.since(m);
        let m = cx.arena.mark();
        if v != 0 {
            cx.arena.push("-> ");
        }
        push_addr(cx.arena.text_mut(), v);
        let dv = cx.arena.since(m);
        {
            let c = cx.arena.cell_mut(at);
            c.raw = Raw::Json(raw);
            c.display_value = dv;
            if v == 0 {
                c.kind = Kind::Scalar;
                c.pointer = crate::model::PointerState::Null;
            } else {
                c.kind = Kind::Reference;
                c.target_address = Some(Addr::Num(v));
            }
        }
        if v != 0 {
            if let Some(a) = cx.mem.allocation_at(v) {
                // A node container's erased node pointer reads its block as
                // the derived node (see `stl::node`).
                let (target, ov) = super::stl::node::redirect(cx, target);
                let plain = matches!(
                    cx.model.ty(cx.model.strip_typedefs(target)),
                    Type::Base { .. } | Type::Enum { .. } | Type::Void
                );
                // One into the middle of a block, such as a map's entry in its
                // node, does not say what the whole block is.
                let vague = (plain || v != a.base) && cx.st.variable == at;
                // An iterator reaches the node of a container, which reads it
                // as what it is.
                let node = cx.st.shown && ov.is_none() && {
                    let name = cx.model.type_name(cx.model.strip_typedefs(target));
                    let of = [
                        "_Rb_tree_node",
                        "_List_node",
                        "_Fwd_list_node",
                        "_Hash_node",
                    ];
                    of.iter().any(|n| name.starts_with(n))
                };
                if (vague || node) && cx.collects_heap() {
                    cx.st.plain_claims.push((a, target));
                } else {
                    cx.claim_heap(a, target, ov);
                }
            }
        }
    }
}

/// Decodes heap block `a` (no elements when freed) as `size / sizeof(target)` elements of
/// `target` into a new heap root (`normalizeHeap`'s cell for
/// `["C_ARRAY", base, …]`: named and keyed by the base address).
pub(crate) fn decode_block(cx: &mut DecodeCx, a: Allocation, target: TypeId) {
    let es = cx.elem_size(target);
    let n = if a.live {
        a.size.checked_div(es).unwrap_or(0)
    } else {
        0
    };
    let at = cx.arena.alloc(1).start;
    let saved_source = std::mem::replace(&mut cx.source, Source::Heap);
    let mut nb = [0u8; 24];
    let base_name = {
        let mut w = &mut nb[..];
        let _ = std::io::Write::write_fmt(&mut w, format_args!("0x{:X}", a.base));
        let k = 24 - w.len();
        std::str::from_utf8(&nb[..k]).unwrap_or("")
    };
    let saved_prefix = cx.enter_prefix("heap");
    cx.begin(at, base_name);
    let p = cx.push_prefix(base_name);
    let kids = cx.arena.alloc(n as u32);
    let mut ib = [0u8; 24];
    // A scalar element's id is usually rewritten at once by the container
    // that inlines the block (`[i]` under the container's id), so it is
    // left empty here and written only if still empty at the end of the
    // step (`fill_heap_ids`). Only leaves: a nested value's ids derive
    // from its own.
    let leaf = matches!(
        cx.model.ty(cx.model.strip_typedefs(target)),
        Type::Base { .. } | Type::Enum { .. } | Type::Void
    );
    // The built-in scalar decoder (always the registry's last) for every
    // element: one run, the type's strings taken once.
    let scalar = cx.registry.len().checked_sub(1);
    if leaf && n > 0 && cx.decoder_for(target) == scalar {
        super::scalar::decode_heap_run(cx, kids.start, a.base, es, n, target);
    } else {
        for i in 0..n {
            let nm = index_name(i, &mut ib);
            let k = kids.start + i as u32;
            if leaf {
                cx.st.defer_id = k;
            }
            cx.decode(k, a.base + i * es, target, nm);
            cx.st.defer_id = super::NO_CELL;
        }
    }
    cx.pop_prefix(p);
    cx.leave_prefix(saved_prefix);
    cx.source = saved_source;
    super::aggregate::finish_array(cx, at, a.base, kids, None);
    if a.live && n > 0 {
        cx.arena.cell_mut(at).sequence_end = a.base.saturating_add(n * es);
    }
    cx.st.heap.push((a.base, at));
    cx.st.heap_ix.insert(a.base, (at, target));
}

/// Writes the ids [`decode_block`] left empty and no container adopted:
/// `toCellId("heap", "heap-0x…", "[i]")`, which is the root's id, `-`,
/// then the element's name sanitised.
pub(crate) fn fill_heap_ids(a: &mut CellArena, st: &super::Scratch) {
    for &(_, root) in &st.heap {
        let r = *a.cell(root);
        let Some(kids) = r.children else { continue };
        for k in kids.indices() {
            let c = *a.cell(k as u32);
            if !c.id.is_empty() {
                continue;
            }
            let mk = a.mark();
            a.push_copy(r.id);
            a.push("-");
            let name = c.name;
            // The name is `[i]`: copy it out of the arena's text first.
            let mut nb = super::StackBuf::<64>::new();
            if std::fmt::Write::write_str(&mut nb, a.get(name)).is_ok() {
                push_sanitised_part(a.text_mut(), nb.as_str());
            } else {
                let owned = a.get(name).to_string();
                push_sanitised_part(a.text_mut(), &owned);
            }
            let id = a.since(mk);
            a.cell_mut(k as u32).id = id;
        }
    }
}
