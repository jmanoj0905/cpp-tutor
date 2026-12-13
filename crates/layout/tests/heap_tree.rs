use layout::heap_tree::layout_heap_tree;
#[test]
fn measured_heap_geometry() {
    let g = layout_heap_tree(&[(100., 90.), (100., 40.), (100., 40.)], 20., 40., 10.);
    assert_eq!(g.positions, [(120., 10.), (60., 140.), (180., 140.)]);
    assert_eq!(g.edges[0], [(120., 100.), (60., 140.)]);
    assert_eq!((g.width, g.height), (240., 190.));
    assert!(g.positions[1].0 + 100. <= g.positions[2].0);
    assert!(layout_heap_tree(&[], 20., 40., 10.).positions.is_empty());
}
