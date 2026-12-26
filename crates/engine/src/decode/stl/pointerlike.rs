//! The pointer-likes: `viz/stl/iterator.ts`'s contiguous iterators and
//! `viz/stl/structLike.ts`'s `shared_ptr`, `unique_ptr` and `weak_ptr`.
//!
//! Each turns its struct into a reference cell (`{...cell, kind:
//! "reference", containerKind, targetAddress, note, children: undefined,
//! displayValue}`) whose target is the raw pointer member's target. The
//! link is resolved later, against the final visible tree, by
//! [`super::super::links`], as for any pointer. A null pointer is a scalar
//! cell (no `targetAddress`), so `findPointer` misses it and the struct
//! stays a struct, as TS's `ptr === "0x0"` check has it.

use super::{find_member, kids, StlKind};
use crate::decode::{push_addr, CellId, DecodeCx};
use crate::dwarf::TypeId;
use crate::model::{Addr, CellArena, Kind};

/// A reference cell's `targetAddress`, when it has one (`findPointer`'s
/// result, before the `"0x0"` test), and its pointer type.
fn target(a: &CellArena, i: CellId) -> Option<(Addr, u32)> {
    let c = a.cell(i);
    if c.kind == Kind::Reference {
        c.target_address.map(|t| (t, c.type_id))
    } else {
        None
    }
}

/// `findPointer(cell, name)`.
fn find_pointer(a: &CellArena, i: CellId, name: &str) -> Option<(Addr, u32)> {
    target(a, find_member(a, i, name)?)
}

/// `firstPointerAddr`: the first descendant (not `i` itself) that is a
/// reference with a target, depth first.
fn first_pointer(a: &CellArena, i: CellId) -> Option<(Addr, u32)> {
    let ch = kids(a, i);
    (ch.start..ch.start + ch.len).find_map(|k| target(a, k).or_else(|| first_pointer(a, k)))
}

/// `!ptr || ptr === "0x0"`.
fn is_null(a: &CellArena, p: Addr) -> bool {
    match p {
        Addr::Num(n) => n == 0,
        Addr::Text(s) => {
            let t = a.get(s);
            t.is_empty() || t == "0x0"
        }
    }
}

pub fn decode(cx: &mut DecodeCx, at: CellId, k: StlKind) -> bool {
    let a = &*cx.arena;
    let ptr = match k {
        StlKind::Iterator => {
            find_pointer(a, at, "_M_current").or_else(|| find_pointer(a, at, "_M_cur"))
        }
        StlKind::UniquePtr => find_pointer(a, at, "_M_head_impl").or_else(|| first_pointer(a, at)),
        _ => find_pointer(a, at, "_M_ptr"),
    };
    let Some((ptr, pointer)) = ptr.filter(|&(p, _)| !is_null(a, p)) else {
        return false;
    };
    let (kind, head) = match k {
        StlKind::Iterator => ("iterator", "iter -> "),
        StlKind::SharedPtr => ("shared_ptr", "shared_ptr -> "),
        StlKind::UniquePtr => ("unique_ptr", "unique_ptr -> "),
        _ => ("weak_ptr", "weak_ptr -> "),
    };
    // The note, read before the children go.
    let note = match k {
        StlKind::Iterator => cx.arena.intern("iterator"),
        StlKind::UniquePtr => cx.arena.intern("owns"),
        StlKind::WeakPtr => cx.arena.intern("weak (non-owning)"),
        _ => match find_member(cx.arena, at, "_M_use_count") {
            Some(u) => {
                let dv = cx.arena.cell(u).display_value;
                let mk = cx.arena.mark();
                cx.arena.push("use_count: ");
                cx.arena.push_copy(dv);
                cx.arena.since(mk)
            }
            None => cx.arena.intern("shared_ptr"),
        },
    };
    let mk = cx.arena.mark();
    cx.arena.push(head);
    match ptr {
        Addr::Num(n) => push_addr(cx.arena.text_mut(), n),
        Addr::Text(s) => cx.arena.push_copy(s),
    }
    let dv = cx.arena.since(mk);
    let ck = cx.arena.intern(kind);
    let pointee = crate::decode::pointer::target_of(cx.model, TypeId(pointer))
        .map_or(0, |t| cx.model.strip_typedefs(t).0);
    let c = cx.arena.cell_mut(at);
    c.kind = Kind::Reference;
    c.container_kind = Some(ck);
    c.target_address = Some(ptr);
    c.note = Some(note);
    c.children = None;
    c.display_value = dv;
    c.pointee = pointee;
    true
}
