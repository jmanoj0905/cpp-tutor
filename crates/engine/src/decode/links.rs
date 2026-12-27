//! The tail of `normalizeMemory`, over the decoded cells:
//!
//! 0. a first `resolveReferences` pass over everything decoded, the heap
//!    roots in the order of their `0x…` keys (the old JSON was written with
//!    sorted keys), empty ones included. Only the references the final
//!    pass misses keep its result, so it runs after the final pass, for
//!    those alone, and only when the final pass missed one and something
//!    is hidden;
//! 1. the visible heap: without blocks a container decoder consumed and
//!    without empty arrays (a freed block);
//! 2. the address map of the final visible tree (globals, frames outermost
//!    first, visible heap; pre-order, first cell per address wins);
//! 3. the final `resolveReferences`: a reference gets `targetId` and
//!    `unresolved: false`, or `unresolved: true` when nothing visible has its
//!    target address (a freed block, a string literal, garbage). A miss
//!    keeps the first pass's `targetId`, so a pointer to a freed block's
//!    base still names that hidden block, and still has a link, as today.
//!    A pointer-like cell (an iterator or smart pointer) has no first-pass
//!    `targetId`: today's decoder makes it after the first pass;
//! 4. `nameStructuredBindings` per frame;
//! 5. the links, from every resolved reference cell, pre-order.
//!
//! On a call row, [`accept_live_blocks`] then clears `unresolved` for the
//! callee's pointers to blocks that only it points to: they are shown from
//! the next row on.

use super::{addr_str_cmp, num_addr, Scratch};
use crate::dwarf::{DwarfModel, TypeId};
use crate::fxhash::FxHashMap;
use crate::memory::MemoryView;
use crate::model::{Addr, CellArena, CellRange, Kind, Link, VisualMemory};
use smallvec::SmallVec;

/// Calls `f` on every cell under `roots`, pre-order.
fn preorder(
    a: &mut CellArena,
    roots: CellRange,
    stack: &mut Vec<(u32, u32)>,
    mut f: impl FnMut(&mut CellArena, u32),
) {
    stack.clear();
    stack.push((roots.start, roots.start + roots.len));
    while let Some(top) = stack.last_mut() {
        if top.0 == top.1 {
            stack.pop();
            continue;
        }
        let i = top.0;
        top.0 += 1;
        f(a, i);
        if let Some(ch) = a.cell(i).children {
            if ch.len > 0 {
                stack.push((ch.start, ch.start + ch.len));
            }
        }
    }
}

fn roots(vm: &VisualMemory) -> SmallVec<[CellRange; 18]> {
    let mut r: SmallVec<[CellRange; 18]> = SmallVec::new();
    r.push(vm.globals);
    r.extend(vm.frames.iter().map(|f| f.cells));
    r.push(vm.heap);
    r
}

/// No cell found yet for a target address in `Scratch::addr_map`.
const UNSEEN: u32 = u32::MAX;

/// Maps each address already keyed in `st.addr_map` (as [`UNSEEN`]) to the
/// first cell at that address under `rs`, pre-order: `resolveReferences`'
/// address map, restricted to the addresses some reference targets (a
/// step has few references and many cells). Stops once every target is
/// found.
fn map_targets(a: &CellArena, rs: &[CellRange], st: &mut Scratch) {
    let mut left = st.addr_map.len();
    if left == 0 {
        return;
    }
    let (map, stack) = (&mut st.addr_map, &mut st.walk);
    for &r in rs {
        stack.clear();
        stack.push((r.start, r.start + r.len));
        while let Some(top) = stack.last_mut() {
            if top.0 == top.1 {
                stack.pop();
                continue;
            }
            let i = top.0;
            top.0 += 1;
            let c = a.cell(i);
            if let Some(n) = num_addr(c) {
                if let Some(slot) = map.get_mut(&n) {
                    if *slot == UNSEEN {
                        *slot = i;
                        left -= 1;
                        if left == 0 {
                            return;
                        }
                    }
                }
            }
            if let Some(ch) = c.children {
                if ch.len > 0 {
                    stack.push((ch.start, ch.start + ch.len));
                }
            }
        }
    }
}

/// The final `resolveReferences` pass over the visible roots `rs`: collect
/// the reference cells (pre-order, into `st.refs`), map their targets, then
/// set `targetId`/`unresolved: false` where found, `unresolved: true`
/// (keeping any earlier `targetId`) where not. Returns whether any
/// reference was left unresolved.
fn resolve_pass(a: &mut CellArena, rs: &[CellRange], st: &mut Scratch) -> bool {
    st.refs.clear();
    st.addr_map.clear();
    for &r in rs {
        let (refs, map) = (&mut st.refs, &mut st.addr_map);
        preorder(a, r, &mut st.walk, |a, i| {
            let c = a.cell(i);
            if c.kind != Kind::Reference {
                return;
            }
            refs.push(i);
            if let Some(Addr::Num(t)) = c.target_address {
                map.insert(t, UNSEEN);
            }
        });
    }
    map_targets(a, rs, st);
    let mut missed = false;
    for &i in &st.refs {
        let Some(Addr::Num(t)) = a.cell(i).target_address else {
            continue;
        };
        match st.addr_map.get(&t) {
            Some(&j) if j != UNSEEN => {
                let id = a.cell(j).id;
                let c = a.cell_mut(i);
                c.target_id = Some(id);
                c.unresolved = Some(false);
            }
            _ => {
                a.cell_mut(i).unresolved = Some(true);
                missed = true;
            }
        }
    }
    missed
}

/// Today's first pass, for the references the final pass left unresolved
/// (the only ones whose first-pass `targetId` survives; `st.refs` from
/// [`resolve_pass`]): their target in `all` (every decoded cell, hidden
/// heap roots included), if any.
fn first_pass_misses(a: &mut CellArena, all: &[CellRange], st: &mut Scratch) {
    // A pointer-like (iterator, smart pointer: a reference with a
    // `containerKind`) is a new cell a container decoder made after
    // today's first pass ran on its struct, so it has no first-pass
    // `targetId` (that went to its `_M_ptr` member, now dropped).
    let wanted = |c: &crate::model::Cell| {
        c.kind == Kind::Reference && c.unresolved == Some(true) && c.container_kind.is_none()
    };
    st.addr_map.clear();
    for &i in &st.refs {
        let c = a.cell(i);
        if let (true, Some(Addr::Num(t))) = (wanted(c), c.target_address) {
            st.addr_map.insert(t, UNSEEN);
        }
    }
    map_targets(a, all, st);
    for &i in &st.refs {
        let c = a.cell(i);
        if !wanted(c) {
            continue;
        }
        if let Some(Addr::Num(t)) = c.target_address {
            if let Some(&j) = st.addr_map.get(&t) {
                if j != UNSEEN {
                    let id = a.cell(j).id;
                    a.cell_mut(i).target_id = Some(id);
                }
            }
        }
    }
}

/// Copies the root cells `ids` into a new contiguous range.
fn gather(a: &mut CellArena, ids: impl ExactSizeIterator<Item = u32>) -> CellRange {
    let r = a.alloc(ids.len() as u32);
    for (k, id) in ids.enumerate() {
        let c = *a.cell(id);
        *a.cell_mut(r.start + k as u32) = c;
    }
    r
}

pub(crate) fn finish(vm: &mut VisualMemory, st: &mut Scratch) {
    // Today's first pass resolves against every decoded cell, the raw heap
    // (empty and consumed blocks included) too.
    st.heap.sort_by(|x, y| addr_str_cmp(x.0, y.0));
    let all = gather(&mut vm.cells, st.heap.iter().map(|h| h.1));
    vm.heap = all;
    let hidden = |a: &CellArena, consumed: &crate::fxhash::FxHashSet<u64>, i: u32| {
        let c = a.cell(i);
        num_addr(c).is_some_and(|b| consumed.contains(&b))
            || (c.kind == Kind::Array && c.children.is_none_or(|ch| ch.len == 0))
    };
    let any_hidden = all
        .indices()
        .any(|i| hidden(&vm.cells, &st.consumed, i as u32));
    let all_roots = roots(vm);

    // 1. visible heap
    let a = &mut vm.cells;
    let visible: SmallVec<[u32; 32]> = all
        .indices()
        .map(|i| i as u32)
        .filter(|&i| !hidden(a, &st.consumed, i))
        .collect();
    vm.heap = gather(a, visible.iter().copied());

    // 2, 3. the final pass, against the visible tree; then the first
    // pass's `targetId` for what it missed (with nothing hidden, or nothing
    // missed, the first pass changes nothing that survives).
    let rs = roots(vm);
    if resolve_pass(&mut vm.cells, &rs, st) && any_hidden {
        first_pass_misses(&mut vm.cells, &all_roots, st);
    }

    // 4. structured bindings
    for f in 0..vm.frames.len() {
        name_structured_bindings(&mut vm.cells, vm.frames[f].cells, &mut st.walk);
    }

    // 5. links: every visible reference cell (`st.refs`, pre-order).
    vm.links.clear();
    for &i in &st.refs {
        let c = vm.cells.cell(i);
        if let (Some(to), Some(t)) = (c.target_id, c.target_address) {
            vm.links.push(Link {
                from_id: c.id,
                from_name: c.name,
                to_id: to,
                target_address: t,
            });
        }
    }
}

/// Pointers under `cells` into a block live in `mem` do not point nowhere:
/// they are not `unresolved`, though nothing on screen is their target.
pub(crate) fn accept_live_blocks(
    a: &mut CellArena,
    cells: CellRange,
    mem: &MemoryView,
    st: &mut Scratch,
) {
    preorder(a, cells, &mut st.walk, |a, i| {
        let c = a.cell_mut(i);
        if let (Some(true), Some(Addr::Num(t))) = (c.unresolved, c.target_address) {
            if mem.allocation_at(t).is_some_and(|b| b.live) {
                c.unresolved = Some(false);
                if c.pointer == crate::model::PointerState::Unknown {
                    c.pointer = crate::model::PointerState::Unnamed;
                }
            }
        }
    });
}

/// `nameStructuredBindings`: C++17 `auto [a, b] = …` gives a hidden local
/// `<anon_var>` and one reference per binding. The hidden cell is renamed
/// `[a, b]` (bindings in target-address order) and each binding points at
/// the deepest cell at its target address inside the hidden object.
fn name_structured_bindings(a: &mut CellArena, cells: CellRange, walk: &mut Vec<(u32, u32)>) {
    for h in cells.indices() {
        let h = h as u32;
        if a.get(a.cell(h).name) != "<anon_var>" {
            continue;
        }
        let mut inside: SmallVec<[u32; 32]> = SmallVec::new();
        preorder(a, CellRange { start: h, len: 1 }, walk, |_, i| {
            inside.push(i)
        });
        let mut bindings: SmallVec<[u32; 8]> = cells
            .indices()
            .map(|i| i as u32)
            .filter(|&i| {
                let c = a.cell(i);
                c.kind == Kind::Reference
                    && c.target_id
                        .is_some_and(|t| inside.iter().any(|&k| a.get(a.cell(k).id) == a.get(t)))
            })
            .collect();
        if bindings.is_empty() {
            continue;
        }
        let key = |a: &CellArena, i: u32| match a.cell(i).target_address {
            Some(Addr::Num(n)) => Some(n),
            _ => None,
        };
        // NaN keys compare as equal in a stable JS sort; numbers ascending.
        bindings.sort_by(|&x, &y| match (key(a, x), key(a, y)) {
            (Some(p), Some(q)) => p.cmp(&q),
            _ => std::cmp::Ordering::Equal,
        });
        let mk = a.mark();
        a.push("[");
        for (k, &b) in bindings.iter().enumerate() {
            if k > 0 {
                a.push(", ");
            }
            let n = a.cell(b).name;
            a.push_copy(n);
        }
        a.push("]");
        let renamed = a.since(mk);
        a.cell_mut(h).name = renamed;
        for &b in &bindings {
            let Some(t) = key(a, b) else { continue };
            let deepest = inside
                .iter()
                .rev()
                .find(|&&k| num_addr(a.cell(k)) == Some(t))
                .copied();
            if let Some(d) = deepest {
                let id = a.cell(d).id;
                a.cell_mut(b).target_id = Some(id);
            }
        }
    }
}

/// `auto [a, b] = …` declares `a` and `b`; the object they are parts of has
/// no name in the program. Each becomes the part itself, and that object an
/// internal. After `auto &[a, b]` they refer to parts of something else, and
/// only the nameless reference goes.
pub(super) fn inline_bindings(vm: &mut VisualMemory, walk: &mut Vec<(u32, u32)>) {
    let a = &mut vm.cells;
    for f in &vm.frames {
        for h in f.cells.indices().map(|h| h as u32) {
            let whole = *a.cell(h);
            let name = a.get(whole.name);
            if !name.starts_with("<anon_var>") && !name.starts_with('[') {
                continue;
            }
            a.cell_mut(h).internal = Some(true);
            if whole.is_reference {
                continue;
            }
            let mut inside: SmallVec<[u32; 32]> = SmallVec::new();
            preorder(a, whole.children.unwrap_or_default(), walk, |_, i| {
                inside.push(i)
            });
            let mut moved: SmallVec<[(u32, u32); 8]> = SmallVec::new();
            for b in f.cells.indices().map(|b| b as u32) {
                let c = *a.cell(b);
                let crate::model::PointerState::Target(part) = c.pointer else {
                    continue;
                };
                if !c.is_reference || !inside.contains(&part) || moved.iter().any(|m| m.0 == part) {
                    continue;
                }
                *a.cell_mut(b) = crate::model::Cell {
                    id: c.id,
                    name: c.name,
                    ..*a.cell(part)
                };
                vm.links.retain(|l| l.from_id != c.id);
                moved.push((part, b));
            }
            if moved.is_empty() {
                continue;
            }
            a.cell_mut(h).children = None;
            for i in 0..a.len() as u32 {
                if let crate::model::PointerState::Target(t) = a.cell(i).pointer {
                    if let Some(m) = moved.iter().find(|m| m.0 == t) {
                        let id = a.cell(m.1).id;
                        let c = a.cell_mut(i);
                        c.pointer = crate::model::PointerState::Target(m.1);
                        c.target_id = Some(id);
                    }
                }
            }
        }
    }
}

/// What [`resolve_typed`] finds at the addresses the visible pointers
/// hold. Reused from step to step.
#[derive(Default)]
pub(crate) struct Targets {
    typed: FxHashMap<(u64, u32), u32>,
    /// Arrays by address and length: a row of a matrix has no type of its
    /// own in the model.
    arrays: FxHashMap<(u64, u32), u32>,
    /// Sequences by their end and element type.
    ends: FxHashMap<(u64, u32), u32>,
}

/// The element type under which [`Targets::ends`] keeps a sequence that has
/// no element to take one from.
const ANY: u32 = u32::MAX;

/// Where a cell starts. A row of a matrix starts with its first element.
pub(crate) fn start_of(a: &CellArena, i: u32) -> Option<u64> {
    let c = a.cell(i);
    num_addr(c).or_else(|| {
        let first = c.children.filter(|r| c.kind == Kind::Array && r.len > 0)?;
        start_of(a, first.start)
    })
}

/// Index only addresses held by a visible pointer. Objects, first fields
/// and first elements can all start at the same byte. Resolve each pointer
/// independently by its pointee type; never round down to a nearby cell.
/// `sp`: stack bytes below it belong to no running function.
pub(super) fn resolve_typed(
    vm: &mut VisualMemory,
    st: &mut Scratch,
    model: &DwarfModel,
    mem: &MemoryView,
    sp: u64,
) {
    use crate::{dwarf::Type, model::PointerState as State};
    if st.refs.is_empty() {
        return;
    }
    let rs = roots(vm);
    let a = &mut vm.cells;
    let (map, targets) = (&mut st.addr_map, &mut st.targets);
    let Targets {
        typed,
        arrays,
        ends,
    } = targets;
    typed.clear();
    arrays.clear();
    ends.clear();
    map.clear();
    for &i in &st.refs {
        if let Some(Addr::Num(t)) = a.cell(i).target_address {
            map.insert(t, UNSEEN);
        }
    }
    for r in rs {
        preorder(a, r, &mut st.walk, |a, j| {
            let c = a.cell(j);
            if c.sequence_end != 0 && map.contains_key(&c.sequence_end) {
                let elem = c
                    .children
                    .filter(|r| r.len > 0)
                    .map_or(ANY, |r| a.cell(r.start).type_id);
                ends.entry((c.sequence_end, elem)).or_insert(j);
            }
            let Some(addr) = start_of(a, j) else { return };
            let Some(slot) = map.get_mut(&addr) else {
                return;
            };
            if *slot == UNSEEN || a.cell(*slot).kind == Kind::Array {
                *slot = j
            }
            if c.type_id != 0 {
                typed.entry((addr, c.type_id)).or_insert(j);
            }
            if let (Kind::Array, Some(r)) = (c.kind, c.children) {
                arrays.entry((addr, r.len)).or_insert(j);
            }
        });
    }
    for &i in &st.refs {
        let c = *a.cell(i);
        let Some(Addr::Num(t)) = c.target_address else {
            continue;
        };
        let want = if c.pointee != 0 {
            Some(TypeId(c.pointee))
        } else {
            super::pointer::target_of(model, TypeId(c.type_id)).map(|id| model.strip_typedefs(id))
        };
        // Pointers to raw bytes say nothing about what is there.
        let raw_bytes = want.is_none_or(|w| match model.ty(w) {
            Type::Void => true,
            Type::Base { size, .. } => *size == 1,
            _ => false,
        });
        let exact = want.and_then(|w| {
            typed.get(&(t, w.0)).copied().or_else(|| match model.ty(w) {
                Type::Array { dims, .. } => arrays.get(&(t, *dims.first()? as u32)).copied(),
                _ => None,
            })
        });
        let block = mem.allocation_at(t);
        let live = block.is_some_and(|b| b.live);
        // Another type at the same address is another object, unless the
        // pointer does not name one, the block was first read through
        // another pointer, or the object derives from the pointee.
        let nearby = map.get(&t).copied().filter(|&j| {
            j != UNSEEN
                && (raw_bytes
                    || live
                    || want.is_some_and(|w| {
                        super::stl::node::is_self_or_base(model, TypeId(a.cell(j).type_id), w, 0)
                    }))
        });
        let elem = want.map_or(ANY, |w| match model.ty(w) {
            // Rows carry no type (see `arrays`).
            Type::Array { .. } => 0,
            _ => w.0,
        });
        let end_of = ends
            .get(&(t, elem))
            .or_else(|| ends.get(&(t, ANY)))
            .copied();
        // When the last pointer has advanced out of a new[] block, it no
        // longer claims that block for decoding. Its exclusive end is
        // nevertheless recorded by the allocator.
        let block_end = || {
            !live
                && t.checked_sub(1)
                    .and_then(|last| mem.allocation_at(last))
                    .is_some_and(|b| b.live && b.kind == 2 && b.base.checked_add(b.size) == Some(t))
        };
        let mut detail = None;
        let state = if let Some(raw) = block.and_then(|b| b.freed_raw) {
            State::Freed { raw }
        } else if let Some(j) = exact.or(nearby) {
            State::Target(j)
        } else if end_of.is_some() || block_end() {
            State::OnePast
        } else if live {
            State::Unnamed
        } else if t >= sp {
            // A reference is bound to an object, so this one has no name.
            // A pointer can outlive what it pointed at.
            if c.is_reference || map.get(&t).is_some_and(|&j| j != UNSEEN) {
                State::Unnamed
            } else {
                State::Unknown
            }
        } else if let Some(f) = model.function_at(t).filter(|&f| model.func(f).lo == t) {
            let name = crate::names::call(model.name(model.func(f).name), "");
            detail = Some(a.str(&name));
            State::Unnamed
        } else if raw_bytes && want.is_some_and(|w| *model.ty(w) != Type::Void) {
            match literal(mem, t) {
                Some(text) => {
                    detail = Some(a.str(&text));
                    State::Unnamed
                }
                None => State::Unknown,
            }
        } else {
            State::Unknown
        };
        let function = matches!(state, State::Unnamed)
            .then(|| want.is_some_and(|w| *model.ty(w) == Type::Void) && detail.is_some())
            .unwrap_or(false)
            .then(|| a.intern("function pointer"));
        let c = a.cell_mut(i);
        c.pointer = state;
        c.end_of = end_of
            .filter(|_| !c.is_reference && matches!(state, State::OnePast | State::Target(_)));
        c.detail = detail.unwrap_or_default();
        if let Some(f) = function {
            c.pointer_type = f;
        }
    }
}

/// The text of a string literal, as the source has it.
fn literal(mem: &MemoryView, at: u64) -> Option<String> {
    const SHOWN: usize = 40;
    let mut out = String::from("\"");
    for k in 0..=SHOWN {
        let mut b = [0u8];
        if mem.read(at + k as u64, &mut b) != crate::memory::Access::Ok {
            return None;
        }
        match b[0] {
            0 => break,
            _ if k == SHOWN => {
                out.push('…');
                break;
            }
            c if c.is_ascii() => out.extend((c as char).escape_default()),
            _ => return None,
        }
    }
    out.push('"');
    Some(out)
}
