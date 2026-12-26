//! Iterators of the node containers (`list`, `map`, `set` and the hashed
//! ones) for the memory view. Each holds a pointer to a node; what the
//! program sees through it is the value stored in that node.

use super::{find_member, member_target};
use crate::decode::{num_addr, push_addr, Scratch};
use crate::dwarf::{DwarfModel, Type, TypeId};
use crate::memory::MemoryView;
use crate::model::{Addr, CellRange, Kind, PointerState, VisualMemory};

/// How an iterator type reads: the member holding the node, and where the
/// value of which type sits in it.
#[derive(Debug, Clone, Copy)]
pub struct NodeIterator {
    member: &'static str,
    offset: u64,
    value: TypeId,
}

/// Iterator templates, with the node template their pointer stands for
/// (the hashed ones already point at theirs).
const TEMPLATES: [(&str, &str, &str); 8] = [
    ("_List_iterator<", "_M_node", "_List_node<"),
    ("_List_const_iterator<", "_M_node", "_List_node<"),
    ("_Fwd_list_iterator<", "_M_node", "_Fwd_list_node<"),
    ("_Fwd_list_const_iterator<", "_M_node", "_Fwd_list_node<"),
    ("_Rb_tree_iterator<", "_M_node", "_Rb_tree_node<"),
    ("_Rb_tree_const_iterator<", "_M_node", "_Rb_tree_node<"),
    ("_Node_iterator<", "_M_cur", ""),
    ("_Node_const_iterator<", "_M_cur", ""),
];

/// The offset of the value's storage in node type `ty`.
fn storage(m: &DwarfModel, ty: TypeId, depth: u32) -> Option<u64> {
    if depth > 8 {
        return None;
    }
    m.fields_of(m.strip_typedefs(ty)).iter().find_map(|f| {
        if m.name(f.name) == "_M_storage" {
            return Some(f.offset);
        }
        (m.name(f.name) == "<anon_field>")
            .then(|| storage(m, f.ty, depth + 1))?
            .map(|o| o + f.offset)
    })
}

fn classify(m: &DwarfModel, ty: TypeId) -> Option<NodeIterator> {
    let Type::Struct { name, .. } = m.ty(ty) else {
        return None;
    };
    let name = m.name(*name);
    let &(head, member, node) = TEMPLATES.iter().find(|t| name.starts_with(t.0))?;
    let node = if node.is_empty() {
        member_target(m, ty, member)?
    } else {
        m.find_type(&format!("{node}{}", &name[head.len()..]))?
    };
    Some(NodeIterator {
        member,
        offset: storage(m, node, 0)?,
        // GCC describes the arguments of the node, not of the iterator.
        value: m.strip_typedefs(*m.template_args(m.strip_typedefs(node)).first()?),
    })
}

/// Turns every node iterator among the variables into a pointer to the
/// value it stands at.
pub(crate) fn present(
    vm: &mut VisualMemory,
    st: &mut Scratch,
    model: &DwarfModel,
    mem: &MemoryView,
) {
    let mut open: smallvec::SmallVec<[CellRange; 32]> = Default::default();
    open.push(vm.globals);
    open.extend(vm.frames.iter().map(|f| f.cells));
    let a = &mut vm.cells;
    while let Some(r) = open.pop() {
        for i in r.start..r.start + r.len {
            let c = *a.cell(i);
            let Some(inner) = c.children.filter(|r| r.len > 0) else {
                continue;
            };
            if c.kind != Kind::Struct {
                // Values of one type: none is an iterator if the first is
                // not. A long array costs one look.
                let first = *a.cell(inner.start);
                if first.children.is_some() {
                    open.push(inner);
                }
                continue;
            }
            let how = *st
                .iterators
                .entry(c.type_id)
                .or_insert_with(|| classify(model, TypeId(c.type_id)));
            let Some(how) = how else {
                open.push(inner);
                continue;
            };
            let Some(p) = find_member(a, i, how.member) else {
                continue;
            };
            let p = *a.cell(p);
            let node = match p.target_address {
                Some(Addr::Num(n)) if p.kind == Kind::Reference => Some(n),
                _ => None,
            };
            let pending = a.get(p.display_value).starts_with('<');
            let kind = a.intern("iterator");
            // The end of a list or a tree is a place inside the container
            // itself; that of a hashed container is null.
            let value = node
                .filter(|&n| mem.allocation_at(n).is_some())
                .map(|n| n + how.offset);
            let shown = if pending {
                p.display_value
            } else if let Some(v) = value {
                let mk = a.mark();
                a.push("-> ");
                push_addr(a.text_mut(), v);
                a.since(mk)
            } else {
                a.intern("the end")
            };
            let c = a.cell_mut(i);
            c.children = None;
            c.container_kind = Some(kind);
            c.display_value = shown;
            c.pointee = how.value.0;
            (c.kind, c.target_address) = match value {
                Some(v) => (Kind::Reference, Some(Addr::Num(v))),
                None => (Kind::Scalar, None),
            };
            if value.is_none() && !pending {
                c.pointer = PointerState::OnePast;
            }
            debug_assert!(num_addr(c).is_some());
        }
    }
}
