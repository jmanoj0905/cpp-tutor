//! The small library types, for the memory view: each shows what it holds
//! or the state it is in, never the parts it is built from.

use super::{find_member, kids, own_name, rebase};
use crate::decode::{push_json_str, scalar, CellId, DecodeCx};
use crate::dwarf::TypeId;
use crate::model::{Addr, Kind, Raw};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueKind {
    Optional,
    Variant,
    StringView,
    Function,
    Mutex,
    Lock,
    Guard,
    Thread,
}

pub fn kind_of(t: &str) -> Option<ValueKind> {
    let name = own_name(t).unwrap_or_else(|| t.rsplit("::").next().unwrap_or(t));
    Some(match name {
        "optional" => ValueKind::Optional,
        "variant" => ValueKind::Variant,
        "string_view" | "basic_string_view" => ValueKind::StringView,
        "function" => ValueKind::Function,
        "mutex" | "recursive_mutex" | "timed_mutex" | "shared_mutex" => ValueKind::Mutex,
        "unique_lock" => ValueKind::Lock,
        "lock_guard" => ValueKind::Guard,
        "thread" => ValueKind::Thread,
        _ => return None,
    })
}

/// The longest view read whole.
const MAX_VIEW: usize = 4096;

/// `at` holds the struct as decoded. One without the parts expected here
/// (a program's own `thread`, say) stays that struct.
pub fn decode(cx: &mut DecodeCx, at: CellId, addr: u64, ty: TypeId, kind: ValueKind) {
    match kind {
        ValueKind::Optional => optional(cx, at, addr, ty),
        ValueKind::Variant => variant(cx, at, addr, ty),
        ValueKind::StringView => view(cx, at, addr, ty),
        ValueKind::Function => state(cx, at, addr, ty, "_M_manager", ["empty", "a function"]),
        ValueKind::Mutex => state(cx, at, addr, ty, "__lock", ["unlocked", "locked"]),
        ValueKind::Lock => state(cx, at, addr, ty, "_M_owns", ["released", "holds the lock"]),
        ValueKind::Guard => {
            if find_member(cx.arena, at, "_M_device").is_some() {
                word(cx, at, addr, ty, "holds the lock");
            }
        }
        ValueKind::Thread => state(cx, at, addr, ty, "_M_thread", ["not running", "started"]),
    }
}

/// Shows `at` as `text`, without parts.
fn word(cx: &mut DecodeCx, at: CellId, addr: u64, ty: TypeId, text: &str) {
    let (_, quoted) = cx.type_strs(ty, cx.model.type_name(ty));
    let short = crate::decode::pointer::shown_type(cx, ty);
    let c = cx.arena.cell_mut(at);
    c.children = None;
    c.pointer_type = short;
    scalar::text_value(cx, at, addr, quoted, text);
}

/// The words for a member that is zero, and for one that is not.
fn state(cx: &mut DecodeCx, at: CellId, addr: u64, ty: TypeId, part: &str, words: [&str; 2]) {
    let Some(m) = find_member(cx.arena, at, part) else {
        return;
    };
    let text = cx.arena.get(cx.arena.cell(m).display_value);
    let text = match text {
        "<UNINITIALIZED>" | "<UNALLOCATED>" => "<UNINITIALIZED>",
        "0" | "0x0" | "false" => words[0],
        _ => words[1],
    };
    word(cx, at, addr, ty, text);
}

/// Puts the value `src` in the place of `at`, which keeps its own identity.
fn become_value(cx: &mut DecodeCx, at: CellId, src: CellId, ty: TypeId) {
    let short = crate::decode::pointer::shown_type(cx, ty);
    let old = *cx.arena.cell(at);
    let mut c = *cx.arena.cell(src);
    (c.id, c.name, c.source) = (old.id, old.name, old.source);
    if c.pointer_type.is_empty() {
        c.pointer_type = short;
    }
    *cx.arena.cell_mut(at) = c;
    if kids(cx.arena, at).len > 0 {
        rebase(cx, at, old.id);
    }
}

fn optional(cx: &mut DecodeCx, at: CellId, addr: u64, ty: TypeId) {
    let Some(set) = find_member(cx.arena, at, "_M_engaged") else {
        return;
    };
    match cx.arena.get(cx.arena.cell(set).display_value) {
        "true" => {
            if let Some(v) = find_member(cx.arena, at, "_M_value") {
                become_value(cx, at, v, ty);
            }
        }
        "false" => word(cx, at, addr, ty, "nullopt"),
        _ => word(cx, at, addr, ty, "<UNINITIALIZED>"),
    }
}

fn variant(cx: &mut DecodeCx, at: CellId, addr: u64, ty: TypeId) {
    let Some(index) = find_member(cx.arena, at, "_M_index") else {
        return;
    };
    // An `unsigned char`: its number is in the bytes, not the text.
    let mut b = [0u8; 1];
    let Some(Addr::Num(from)) = cx.arena.cell(index).address else {
        return;
    };
    if cx.mem.read(from, &mut b) != crate::memory::Access::Ok {
        return word(cx, at, addr, ty, "<UNINITIALIZED>");
    }
    let core = cx.model.strip_typedefs(ty);
    let name = super::template_arg(cx.model.type_name(core), b[0] as usize);
    let held = (cx.model.template_args(core).get(b[0] as usize).copied())
        .or_else(|| cx.model.find_type(name));
    let Some(held) = held else {
        return word(cx, at, addr, ty, "no value");
    };
    // Every alternative starts where the union does.
    let Some(Addr::Num(place)) =
        find_member(cx.arena, at, "_M_u").and_then(|u| cx.arena.cell(u).address)
    else {
        return;
    };
    let v = cx.arena.alloc(1).start;
    cx.decode(v, place, held, "value");
    become_value(cx, at, v, ty);
}

fn view(cx: &mut DecodeCx, at: CellId, addr: u64, ty: TypeId) {
    let (Some(len), Some(p)) = (
        super::node::scalar_int(cx, at, "_M_len"),
        find_member(cx.arena, at, "_M_str"),
    ) else {
        if find_member(cx.arena, at, "_M_len").is_some() {
            word(cx, at, addr, ty, "<UNINITIALIZED>");
        }
        return;
    };
    let n = (len as usize).min(MAX_VIEW);
    let mut bytes = vec![0u8; n];
    if n > 0 {
        let Some(from) = super::target_of(cx.arena, p) else {
            return word(cx, at, addr, ty, "<UNINITIALIZED>");
        };
        // The text it shows can have been freed.
        if cx.mem.read(from, &mut bytes) != crate::memory::Access::Ok {
            return word(cx, at, addr, ty, "<DESTROYED>");
        }
    }
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if len as usize > n {
        text.push('…');
    }
    word(cx, at, addr, ty, "");
    let mk = cx.arena.mark();
    push_json_str(cx.arena.text_mut(), &text);
    let dv = cx.arena.since(mk);
    let c = cx.arena.cell_mut(at);
    c.kind = Kind::Scalar;
    c.display_value = dv;
    c.raw = Raw::Str(dv);
}
