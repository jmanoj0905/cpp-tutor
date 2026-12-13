use engine::model::{CellRange, Kind, VisualMemory};
use std::collections::HashSet;

fn string_memory() -> VisualMemory {
    let mut m = VisualMemory::default();
    let r = m.cells.alloc(3);
    let id = m.cells.str("stack-s");
    let name = m.cells.str("s");
    let value = m.cells.str("\"ok\"");
    let kind = m.cells.str("string");
    let elem = m.cells.str("char");
    let c = m.cells.cell_mut(r.start);
    c.id = id;
    c.name = name;
    c.display_value = value;
    c.container_kind = Some(kind);
    c.element_type = Some(elem);
    c.kind = Kind::Container;
    c.children = Some(CellRange {
        start: r.start + 1,
        len: 2,
    });
    for (i, ch) in ["o", "k"].iter().enumerate() {
        let id = m.cells.str(&format!("stack-s-{i}"));
        let name = m.cells.str(&format!("[{i}]"));
        let v = m.cells.str(ch);
        let c = m.cells.cell_mut(r.start + 1 + i as u32);
        c.id = id;
        c.name = name;
        c.display_value = v;
        c.kind = Kind::Scalar;
    }
    m.globals = CellRange {
        start: r.start,
        len: 1,
    };
    m
}

#[test]
fn apply_char_view_preserves_logical_child_ids() {
    let mut memory = string_memory();
    let on = HashSet::from(["stack-s".to_owned()]);
    cpp_tutor_app::charview::apply(&mut memory, &on);
    assert_eq!(
        memory.cells.get(memory.cells.cell(0).display_value),
        "vector<char> · 2"
    );
    assert_eq!(memory.cells.get(memory.cells.cell(1).id), "stack-s-0");
}
#[test]
fn sequence_toggle_targets_each_string_member() {
    let memory = string_memory();
    let ids = cpp_tutor_app::charview::toggle_ids(&memory, 0);
    assert_eq!(ids, vec!["stack-s"]);
    cpp_tutor_app::charview::toggle(&memory, "stack-s", &mut HashSet::new());
}

#[test]
fn sequence_toggles_all_strings_but_pairs_and_maps_do_not() {
    let mut m = string_memory();
    let pair = m.cells.alloc(2);
    let mut child = *m.cells.cell(0);
    *m.cells.cell_mut(pair.start) = child;
    child.id = m.cells.str("other");
    *m.cells.cell_mut(pair.start + 1) = child;
    let parent = m.cells.alloc(1);
    m.globals = parent;
    let id = m.cells.str("parent");
    let c = m.cells.cell_mut(parent.start);
    c.children = Some(pair);
    c.id = id;
    for kind in ["map", "pair", "tuple", "unordered_map"] {
        let k = m.cells.str(kind);
        m.cells.cell_mut(parent.start).container_kind = Some(k);
        assert!(cpp_tutor_app::charview::toggle_ids(&m, parent.start).is_empty());
    }
    for kind in [
        "array",
        "deque",
        "list",
        "forward_list",
        "stack",
        "queue",
        "priority_queue",
        "set",
        "multiset",
        "unordered_set",
        "unordered_multiset",
        "vector",
    ] {
        let k = m.cells.str(kind);
        m.cells.cell_mut(parent.start).container_kind = Some(k);
        assert_eq!(
            cpp_tutor_app::charview::toggle_ids(&m, parent.start),
            vec!["stack-s", "other"]
        );
    }
    let mut on = HashSet::new();
    cpp_tutor_app::charview::toggle(&m, "parent", &mut on);
    cpp_tutor_app::charview::apply(&mut m, &on);
    assert_eq!(
        m.cells.get(m.cells.cell(parent.start).display_value),
        "vector<vector<char>> · 2"
    );
}

#[test]
fn a_real_char_vector_is_never_collapsed_into_a_string() {
    let mut m = string_memory();
    let kind = m.cells.str("vector");
    let label = m.cells.str("vector<char> · 2");
    let c = m.cells.cell_mut(0);
    c.container_kind = Some(kind);
    c.display_value = label;
    cpp_tutor_app::charview::apply(&mut m, &HashSet::from(["different".into()]));
    assert_eq!(m.cells.cell(0).container_kind, Some(kind));
    assert!(cpp_tutor_app::charview::toggle_ids(&m, 0).is_empty());
}
