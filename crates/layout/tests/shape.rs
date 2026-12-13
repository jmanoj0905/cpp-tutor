use layout::shape::{
    layout_shape, shape_node_width, ShapeEdge, ShapeKind, ShapeModel, SNODE_H, S_H_GAP, S_V_GAP,
};

#[test]
fn list_chains_stack_as_rows_with_cycle_clearance() {
    let model = ShapeModel {
        kind: ShapeKind::List,
        groups: vec![vec!["a".into(), "b".into()], vec!["c".into()]],
        edges: vec![ShapeEdge {
            from_id: "b".into(),
            to_id: "a".into(),
            slot: 0,
            cycle_back: true,
        }],
    };
    let l = layout_shape(&model, |_| 44.0);
    assert_eq!(l.pos["a"].x, 0.0);
    assert_eq!(l.pos["b"].x, 44.0 + S_H_GAP);
    assert_eq!(l.pos["c"].y, SNODE_H + 22.0 + S_V_GAP);
}

#[test]
fn tree_places_left_and_right_in_separate_bands() {
    let model = ShapeModel {
        kind: ShapeKind::Tree,
        groups: vec![vec!["r".into(), "l".into(), "rr".into()]],
        edges: vec![
            ShapeEdge {
                from_id: "r".into(),
                to_id: "l".into(),
                slot: 0,
                cycle_back: false,
            },
            ShapeEdge {
                from_id: "r".into(),
                to_id: "rr".into(),
                slot: 1,
                cycle_back: false,
            },
        ],
    };
    let l = layout_shape(&model, |_| 44.0);
    assert!(l.pos["l"].x < l.pos["r"].x);
    assert!(l.pos["rr"].x > l.pos["r"].x);
    assert_eq!(l.pos["l"].y, SNODE_H + S_V_GAP);
}

#[test]
fn trie_follows_slot_sorted_nary_edges_and_width_is_text_based() {
    let model = ShapeModel {
        kind: ShapeKind::Trie,
        groups: vec![vec!["r".into(), "b".into(), "a".into()]],
        edges: vec![
            ShapeEdge {
                from_id: "r".into(),
                to_id: "b".into(),
                slot: 1,
                cycle_back: false,
            },
            ShapeEdge {
                from_id: "r".into(),
                to_id: "a".into(),
                slot: 0,
                cycle_back: false,
            },
        ],
    };
    let l = layout_shape(&model, |_| 44.0);
    assert!(l.pos["a"].x < l.pos["b"].x);
    assert_eq!(shape_node_width(""), 44.0);
    assert!(shape_node_width("0123456789") > 44.0);
    assert!(l.width >= 88.0 + S_H_GAP);
}

#[test]
fn transient_back_edges_do_not_recurse_into_the_root() {
    for kind in [ShapeKind::Tree, ShapeKind::Trie] {
        let shape = ShapeModel {
            kind,
            groups: vec![vec!["a".into(), "b".into()]],
            edges: [("a", "b"), ("b", "a")]
                .map(|(from, to)| ShapeEdge {
                    from_id: from.into(),
                    to_id: to.into(),
                    slot: 0,
                    cycle_back: false,
                })
                .to_vec(),
        };
        let layout = layout_shape(&shape, |_| 44.);
        assert_eq!(layout.pos.len(), 2);
        assert!(layout.pos["a"].y < layout.pos["b"].y);
    }
}
