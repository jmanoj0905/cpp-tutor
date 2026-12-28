use layout::tree::{
    crossing, layout_tree, Camera, Node, Rect, Size, NODE_H, NODE_W, READABLE_ZOOM, V_GAP,
};

fn node(id: usize, children: Vec<Node>) -> Node {
    Node {
        id,
        width: NODE_W,
        children,
    }
}

#[test]
fn chain_is_vertical_and_siblings_are_ordered_and_centered() {
    let root = node(0, vec![node(1, vec![node(3, vec![])]), node(2, vec![])]);
    let p = layout_tree(&[root]);
    assert_eq!(p[&0].y, 0.0);
    assert_eq!(p[&1].y, NODE_H + V_GAP);
    assert!(p[&1].x < p[&2].x);
    assert!((p[&0].x - (p[&1].x + p[&2].x) / 2.0).abs() < 0.01);
    assert_eq!(p[&3].y, 2.0 * (NODE_H + V_GAP));
}

#[test]
fn camera_pan_and_zoom_keep_anchor_and_clamp_scale() {
    let c = Camera::default().pan(30.0, -10.0);
    assert_eq!(c.x, -30.0);
    let z = c.zoom_at(2.0, 100.0, 80.0);
    let world_x = c.x + 100.0 / c.zoom;
    assert!(((world_x - z.x) * z.zoom - 100.0).abs() < 0.01);
    assert_eq!(Camera::default().zoom_at(100.0, 0.0, 0.0).zoom, 3.0);
    assert_eq!(Camera::default().zoom_at(0.001, 0.0, 0.0).zoom, 0.2);
}

#[test]
fn node_boxes_do_not_overlap_for_variable_widths() {
    let p = layout_tree(&[Node {
        id: 0,
        width: 500.0,
        children: vec![
            Node {
                id: 1,
                width: 300.0,
                children: vec![],
            },
            Node {
                id: 2,
                width: 100.0,
                children: vec![],
            },
        ],
    }]);
    assert!(p[&2].x - p[&2].w / 2.0 >= p[&1].x + p[&1].w / 2.0);
}

#[test]
fn a_small_tree_opens_whole_and_a_big_one_on_the_call() {
    let view = Size { w: 700., h: 600. };
    let call = Rect {
        x: 4_000.,
        y: 64.,
        w: 132.,
        h: 34.,
    };
    let all = |w, h| Rect { x: 0., y: 0., w, h };
    let alone = std::iter::empty;
    // Never drawn bigger than life, its root at the top.
    let c = Camera::open(all(400., 162.), call, alone(), view);
    assert_eq!(c.zoom, 1.);
    assert_eq!((c.x, c.y < 0.), (-150., true));
    let c = Camera::open(all(800., 300.), call, alone(), view);
    assert!((READABLE_ZOOM..1.).contains(&c.zoom));
    assert!((800. - c.x) * c.zoom <= 700. && -c.x * c.zoom >= 0.);
    let c = Camera::open(all(9_000., 300.), call, alone(), view);
    // As much of it as can still be read.
    assert_eq!(c.zoom, READABLE_ZOOM);
    assert_eq!(c.x, 4_000. + 66. - 350. / READABLE_ZOOM);
    assert!(c.y <= 0., "no empty space above a tree that fits in height");
}

#[test]
fn a_big_tree_opens_on_the_call_with_the_callers_that_fit() {
    let view = Size { w: 700., h: 600. };
    let at = |x, y| Rect {
        x,
        y,
        w: 100.,
        h: 34.,
    };
    let all = Rect {
        x: 0.,
        y: 0.,
        w: 9_000.,
        h: 300.,
    };
    let callers = [at(4_500., 128.), at(4_600., 64.), at(8_000., 0.)];
    let c = Camera::open(all, at(4_000., 192.), callers.into_iter(), view);
    let shown = |r: &Rect| r.x >= c.x && r.x + r.w <= c.x + view.w / c.zoom;
    assert!(shown(&at(4_000., 192.)));
    assert_eq!(callers.each_ref().map(shown), [true, true, false]);
}

#[test]
fn only_what_crosses_the_view_is_found() {
    let spans = [(0., 10.), (20., 60.), (55., 70.), (90., 95.)];
    let find = |l, r| crossing(spans.len(), |i| spans[i], l, r);
    assert_eq!(find(30., 57.), 1..3);
    assert_eq!(find(71., 80.), 3..3);
    assert_eq!(find(-5., 500.), 0..4);
}

#[test]
fn fit_shows_the_whole_tree_unless_it_cannot() {
    let view = Size { w: 634., h: 620. };
    let all = |w| Rect {
        x: 0.,
        y: 0.,
        w,
        h: 600.,
    };
    let c = Camera::whole(all(1_900.), view).unwrap();
    assert!(c.zoom < READABLE_ZOOM);
    let shown = |x: f32| (x - c.x) * c.zoom;
    assert!(shown(0.) >= 0. && shown(1_900.) <= view.w);
    assert_eq!(Camera::whole(all(100.), view).unwrap().zoom, 552. / 600.);
    let c = Camera::whole(all(6_000.), view).unwrap();
    assert!(c.zoom < layout::tree::MIN_ZOOM);
    assert!(c.zoom_at(1.25, 0., 0.).zoom < 0.2, "zooms in step by step");
    assert_eq!(c.zoom_at(0.8, 0., 0.).zoom, c.zoom);
    assert_eq!(Camera::whole(all(90_000.), view), None);
}
