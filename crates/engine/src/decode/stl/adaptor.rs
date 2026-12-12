//! `viz/stl/adaptor.ts`: `stack`, `queue` and `priority_queue` show the
//! container in their member `c` (already decoded, bottom-up), its
//! children re-adopted as their own `[i]`.

use super::{adopt_index, find_member, kids, set_container, Info, StlKind};
use crate::decode::{push_u64, CellId, DecodeCx};
use crate::model::Kind;

pub fn decode(cx: &mut DecodeCx, at: CellId, k: StlKind, inf: &Info) -> bool {
    // `unwrap`: `c` must be a decoded container. (The TS's defensive
    // re-decode of an undecoded `c` repeats the decode that already
    // failed, so it is `null` too.)
    let Some(inner) = find_member(cx.arena, at, "c").filter(|&i| i != at) else {
        return false;
    };
    let ic = *cx.arena.cell(inner);
    if ic.kind != Kind::Container {
        return false;
    }
    let (head, note) = match k {
        StlKind::Stack => ("stack", "top = last"),
        StlKind::Queue => ("queue", "front \u{2192} back"),
        _ => ("priority_queue", "heap; top = [0]"),
    };
    // `c` is hidden now: its children are adopted in place.
    let r = kids(cx.arena, inner);
    let pid = cx.arena.cell(at).id;
    for j in 0..r.len {
        adopt_index(cx, r.start + j, pid, j as usize, true);
    }
    let mk = cx.arena.mark();
    cx.arena.push(head);
    cx.arena.push("<");
    cx.arena.push_copy(inf.raw_elem);
    cx.arena.push("> \u{b7} ");
    push_u64(cx.arena.text_mut(), ic.length.unwrap_or(0) as u64);
    let dv = cx.arena.since(mk);
    set_container(cx, at, head, r, ic.length, Some(inf.raw_elem), dv);
    let note = cx.arena.intern(note);
    let c = cx.arena.cell_mut(at);
    c.note = Some(note);
    if k == StlKind::PriorityQueue {
        c.heap_kind = Some(inf.heap_kind);
    }
    true
}
