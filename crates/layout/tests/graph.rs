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
    let right = positions("tree", 2, &[(0, 1, Some(1))], None);
    assert_eq!(right, [(0., 0.), (1., 1.)]);
    let left = positions("tree", 2, &[(0, 1, Some(0))], None);
    assert_eq!(left, [(1., 0.), (0., 1.)]);
    // Each node of a deep tree has a column of its own.
    let slots: Vec<_> = (1..31)
        .map(|i| ((i - 1) / 2, i, Some((i + 1) % 2)))
        .collect();
    let mut cols: Vec<_> = tree(31, &slots).iter().map(|c| c.0 as usize).collect();
    cols.sort();
    assert!(cols.into_iter().eq(0..31));
    // A ring of pointers has no root, and still a place for every node.
    let ring = tree(3, &[(0, 1, None), (1, 2, None), (2, 0, None)]);
    assert_eq!(ring.iter().map(|c| c.1).collect::<Vec<_>>(), [0., 1., 2.]);
    let p = positions("trie", 4, &[(0, 1, None), (0, 2, None)], None);
    assert!(p[1].0 < p[0].0 && p[2].0 > p[0].0 && p[3].0 > p[2].0);
    let list = positions("list", 3, &[(0, 1, None), (1, 0, None)], None);
    assert_eq!(list, [(0., 1.), (1., 1.), (0., 0.)]);
    // From one end to the other, wherever the nodes were made.
    let both = [(1, 0), (0, 1), (0, 2), (2, 0)].map(|(a, b)| (a, b, None));
    assert!(is_doubly_linked(3, &both));
    assert_eq!(chains(3, &both), [(1., 0.), (0., 0.), (2., 0.)]);
    // Children that know their parent are still a tree.
    let up = [(0, 1), (1, 0), (0, 2), (2, 0), (0, 3), (3, 0)].map(|(a, b)| (a, b, None));
    assert!(!is_doubly_linked(4, &up));
}

const R: f32 = 14.;
fn between(from: usize, to: usize, directed: bool, chars: usize) -> Link {
    Link {
        from,
        to,
        directed,
        bow: false,
        label: (chars > 0).then_some((chars as f32 * 7.2 + 4., 14.)),
    }
}
fn far(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}
fn meet(a: &layout::Rect, b: &layout::Rect) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}
fn ring(n: usize) -> Vec<(f32, f32)> {
    positions("matrix", n, &[], None)
        .iter()
        .map(|p| (24. + p.0 * 272., 24. + p.1 * 272.))
        .collect()
}
fn square(c: (f32, f32), h: f32) -> layout::Rect {
    layout::Rect {
        left: c.0 - h,
        top: c.1 - h,
        right: c.0 + h,
        bottom: c.1 + h,
    }
}

#[test]
fn a_line_runs_from_border_to_border() {
    let at = ring(5);
    let links: Vec<_> = (0..5)
        .flat_map(|a| (a + 1..5).map(move |b| between(a, b, false, 0)))
        .collect();
    for (l, r) in links
        .iter()
        .zip(route(&at, Outline::Circle(R), &links, &[]))
    {
        let Path::Line(a, b) = r.path else { panic!() };
        assert!((far(a, at[l.from]) - R).abs() < 0.01);
        assert!((far(b, at[l.to]) - R).abs() < 0.01);
        assert!(far(a, b) < far(at[l.from], at[l.to]) - 2. * R + 0.01);
    }
    // A box is left through the side the line runs into.
    let at = [(0., 0.), (100., 0.), (0., 100.)];
    let links = [between(0, 1, true, 0), between(2, 0, true, 0)];
    let r = route(&at, Outline::Box(17., 11.), &links, &[]);
    assert_eq!(r[0].path, Path::Line((17., 0.), (83., 0.)));
    assert_eq!(r[1].path, Path::Line((0., 89.), (0., 11.)));
}

#[test]
fn weights_keep_clear_of_nodes_and_of_each_other() {
    for n in 3..=8 {
        let at = ring(n);
        let links: Vec<_> = (0..n)
            .flat_map(|a| (a + 1..n).map(move |b| between(a, b, false, 2)))
            .collect();
        let nodes: Vec<_> = at.iter().map(|&c| square(c, R)).collect();
        let got = route(&at, Outline::Circle(R), &links, &nodes);
        let labels: Vec<_> = got.iter().map(|r| r.label.unwrap()).collect();
        for l in &labels {
            assert!(nodes.iter().all(|x| !meet(l, x)), "{n} nodes: {l:?}");
        }
        if n > 5 {
            continue;
        }
        for (i, a) in labels.iter().enumerate() {
            assert!(labels[i + 1..].iter().all(|b| !meet(a, b)), "{n}: {a:?}");
        }
    }
}

#[test]
fn edges_both_ways_are_two_lines_with_two_weights() {
    let at = [(0., 0.), (100., 0.)];
    let links = [between(0, 1, true, 1), between(1, 0, true, 1)];
    let r = route(&at, Outline::Circle(R), &links, &[]);
    let (Path::Line(a, b), Path::Line(c, d)) = (&r[0].path, &r[1].path) else {
        panic!()
    };
    assert!((a.1 - c.1).abs() > 6. && a.1 == b.1 && c.1 == d.1);
    for (p, c) in [(a, at[0]), (b, at[1]), (c, at[1]), (d, at[0])] {
        assert!((far(*p, c) - R).abs() < 0.01, "still on the border");
    }
    assert!(!meet(&r[0].label.unwrap(), &r[1].label.unwrap()));
}

#[test]
fn a_loop_and_an_arc_stay_outside_the_nodes() {
    let at = [(160., 50.), (160., 250.)];
    let mut back = between(1, 0, true, 0);
    back.bow = true;
    let r = route(
        &at,
        Outline::Circle(R),
        &[between(0, 0, true, 1), back],
        &[square(at[0], R)],
    );
    let Path::Curve(points) = &r[0].path else {
        panic!()
    };
    assert!(points.iter().all(|&p| far(p, at[0]) > R - 0.01));
    assert!(points.iter().any(|&p| far(p, at[0]) > R + 10.));
    assert!(!meet(&r[0].label.unwrap(), &square(at[0], R)));
    let Path::Curve(points) = &r[1].path else {
        panic!()
    };
    assert!((far(points[0], at[1]) - R).abs() < 0.01);
    assert!((far(*points.last().unwrap(), at[0]) - R).abs() < 0.01);
    // Nodes on top of each other have no line between them.
    let at = [(0., 0.), (5., 0.)];
    let r = route(&at, Outline::Circle(R), &[between(0, 1, false, 1)], &[]);
    assert_eq!((&r[0].path, r[0].label), (&Path::Hidden, None));
}

#[test]
fn crowded_nodes_are_told_by_their_spacing() {
    assert_eq!(spacing(&[(0., 0.)]), f32::INFINITY);
    assert_eq!(spacing(&[(0., 0.), (30., 40.), (30., 50.)]), 10.);
    let at = ring(6);
    let near = far(at[0], at[1]);
    assert!((spacing(&at) - near).abs() < 0.01);
}
