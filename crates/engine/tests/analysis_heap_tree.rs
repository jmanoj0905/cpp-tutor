use engine::analysis::heap_tree::{build_heap_layout, heap_trees};
use engine::model::VisualMemory;

#[test]
fn complete_rows_and_partial_last_row() {
    let mut m = VisualMemory::default();
    let ids: Vec<_> = m.cells.alloc(5).indices().collect();
    for n in 0..=5 {
        let h = build_heap_layout(&ids[..n], &m);
        assert_eq!(h.rows, [0, 1, 2, 2, 3, 3][n]);
        assert_eq!(h.nodes.len(), n);
        assert_eq!(h.edges.len(), n.saturating_sub(1));
        for (i, node) in h.nodes.iter().enumerate() {
            assert_eq!(
                (node.index, node.row, node.col),
                (i, [0, 1, 1, 2, 2][i], [0.5, 0.25, 0.75, 0.125, 0.375][i])
            );
        }
    }
    let h = build_heap_layout(&ids, &m);
    assert_eq!(
        h.edges
            .iter()
            .map(|e| (e.parent, e.child))
            .collect::<Vec<_>>(),
        [(0, 1), (0, 2), (1, 3), (1, 4)]
    );
}

#[test]
fn only_visible_queues_including_nested_and_empty() {
    let mut m = VisualMemory::default();
    m.globals = m.cells.alloc(1);
    let kids = m.cells.alloc(1);
    m.cells.cell_mut(0).children = Some(kids);
    let kind = m.cells.str("priority_queue");
    m.cells.cell_mut(1).container_kind = Some(kind);
    let hidden = m.cells.alloc(1);
    m.cells.cell_mut(hidden.start).container_kind = Some(kind);
    let queues = heap_trees(&m);
    assert_eq!(queues.len(), 1);
    assert_eq!(queues[0].0, 1);
    assert_eq!(queues[0].1.rows, 0);
}
