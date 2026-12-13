use layout::graph::*;
#[test]
fn basic_layouts() {
    let circle = positions("adjlist", 4, &[], None);
    assert!((circle[0].1 - 0.1).abs() < 0.001);
    assert_eq!(positions("matrix", 31, &[], None)[0], (0., 0.));
    assert_eq!(
        positions("grid", 3, &[], Some((1, 3))),
        [(0., 0.5), (0.5, 0.5), (1., 0.5)]
    );
    assert_eq!(positions("grid", 1, &[], Some((1, 1))), [(0.5, 0.5)]);
}
#[test]
fn tree_slots_forests_and_cycles() {
    assert_eq!(
        positions("tree", 2, &[(0, 1, Some(1))], None),
        [(0.5, 0.), (0.75, 1.)]
    );
    let p = positions("trie", 4, &[(0, 1, None), (0, 2, None)], None);
    assert!(p[1].0 < p[0].0 && p[2].0 > p[0].0 && p[3].0 > p[2].0);
    let list = positions("list", 3, &[(0, 1, None), (1, 0, None)], None);
    assert_eq!(list, [(0., 1.), (1., 1.), (0., 0.)]);
    assert_eq!(trim_endpoint((0., 0.), (3., 4.), 2.5), (1.5, 2.));
    assert_eq!(trim_endpoint((1., 2.), (1., 2.), 3.), (1., 2.));
    assert_eq!(label_point((0., 0.), (10., 0.), 2.), (5., -2.));
}
