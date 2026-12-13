use engine::{
    analysis::shapes::{candidate_kind, collect_groups, self_ptr_members, ShapeKind},
    model::{Cell, Kind, Source, VisualMemory},
};

fn name(m: &mut VisualMemory, s: &str) -> engine::model::Str {
    m.cells.str(s)
}
fn cell(m: &mut VisualMemory, index: u32, n: &str, ty: &str, kind: Kind) {
    let id = name(m, &format!("heap-{n}"));
    let field = name(m, n);
    let ty = name(m, ty);
    let value = name(m, "0");
    *m.cells.cell_mut(index) = Cell {
        id,
        address: Some(engine::model::Addr::Num(0x1000)),
        name: field,
        source: Source::Heap,
        kind,
        ty: Some(ty),
        display_value: value,
        ..Cell::default()
    };
}

#[test]
fn typed_self_pointer_member_count_selects_list_or_tree() {
    let mut m = VisualMemory::default();
    m.heap = m.cells.alloc(1);
    cell(&mut m, 0, "node", "Node", Kind::Struct);
    let kids = m.cells.alloc(3);
    let int = name(&mut m, "int");
    let ptr = name(&mut m, "Node *");
    for (i, (n, t)) in [("value", int), ("left", ptr), ("right", ptr)]
        .into_iter()
        .enumerate()
    {
        let id = name(&mut m, &format!("field-{n}"));
        let nm = name(&mut m, n);
        *m.cells.cell_mut(kids.start + i as u32) = Cell {
            id,
            name: nm,
            source: Source::Heap,
            kind: if n == "value" {
                Kind::Scalar
            } else {
                Kind::Reference
            },
            ty: Some(t),
            display_value: int,
            ..Cell::default()
        };
    }
    m.cells.cell_mut(0).children = Some(kids);
    assert_eq!(self_ptr_members(&m, 0).len(), 2);
    assert_eq!(candidate_kind(&m, 0), Some(ShapeKind::Tree));
    assert_eq!(collect_groups(&m)[0].type_name, "Node");
}

#[test]
fn cell_with_unrelated_pointer_is_not_a_shape_candidate() {
    let mut m = VisualMemory::default();
    m.heap = m.cells.alloc(1);
    cell(&mut m, 0, "box", "Box", Kind::Struct);
    let kid = m.cells.alloc(1);
    let id = name(&mut m, "p");
    let nm = name(&mut m, "p");
    let ty = name(&mut m, "Other *");
    let value = name(&mut m, "0");
    *m.cells.cell_mut(kid.start) = Cell {
        id,
        name: nm,
        source: Source::Heap,
        kind: Kind::Reference,
        ty: Some(ty),
        display_value: value,
        ..Cell::default()
    };
    m.cells.cell_mut(0).children = Some(kid);
    assert_eq!(candidate_kind(&m, 0), None);
}
