use layout::tree::{layout_tree, Camera, Node, NODE_H, NODE_W, V_GAP};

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
