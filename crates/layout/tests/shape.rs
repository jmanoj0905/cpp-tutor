use layout::shape::{
    layout_shape, place_rows, shape_node_width, Role, ShapeEdge, ShapeKind, ShapeModel, SNODE_H,
    S_H_GAP, S_V_GAP,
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
            role: Role::Next,
        }],
    };
    let l = layout_shape(&model, f32::INFINITY, |_| 44.0);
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
                role: Role::Next,
            },
            ShapeEdge {
                from_id: "r".into(),
                to_id: "rr".into(),
                slot: 1,
                cycle_back: false,
                role: Role::Next,
            },
        ],
    };
    let l = layout_shape(&model, f32::INFINITY, |_| 44.0);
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
                role: Role::Next,
            },
            ShapeEdge {
                from_id: "r".into(),
                to_id: "a".into(),
                slot: 0,
                cycle_back: false,
                role: Role::Next,
            },
        ],
    };
    let l = layout_shape(&model, f32::INFINITY, |_| 44.0);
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
                    role: Role::Next,
                })
                .to_vec(),
        };
        let layout = layout_shape(&shape, f32::INFINITY, |_| 44.);
        assert_eq!(layout.pos.len(), 2);
        assert!(layout.pos["a"].y < layout.pos["b"].y);
    }
}

#[test]
fn a_list_below_another_starts_under_its_node() {
    // 1 2 3, with 4 5 6 under 2 and 7 under 3.
    let rows = [vec![0, 1, 2], vec![3, 4, 5], vec![6]];
    let at = place_rows(&rows, |_| 1., 0., &[(1, 3), (2, 6)]);
    assert_eq!(at[..3], [(0., 0), (1., 0), (2., 0)]);
    assert_eq!(at[6], (2., 1));
    // No room beside 7, so one line further down.
    assert_eq!(at[3..6], [(1., 2), (2., 2), (3., 2)]);
    // Lists that hang in a chain go straight down, and share their lines.
    let rows = [vec![0, 1], vec![2], vec![3], vec![4]];
    let at = place_rows(&rows, |_| 1., 0., &[(0, 2), (2, 3), (1, 4)]);
    assert_eq!(at, [(0., 0), (1., 0), (0., 1), (0., 2), (1., 1)]);
    // A ring of them ends.
    place_rows(&[vec![0], vec![1]], |_| 1., 0., &[(0, 1), (1, 0)]);
}

#[test]
fn an_edge_past_a_node_has_room_under_its_row() {
    let edge = |from: &str, to: &str, role| ShapeEdge {
        from_id: from.into(),
        to_id: to.into(),
        slot: 0,
        cycle_back: false,
        role,
    };
    let height = |edges| {
        let groups = vec![vec!["a".into(), "b".into(), "c".into()]];
        let kind = ShapeKind::List;
        layout_shape(
            &ShapeModel {
                kind,
                groups,
                edges,
            },
            f32::INFINITY,
            |_| 44.,
        )
        .height
    };
    assert_eq!(height(vec![edge("b", "a", Role::Prev)]), SNODE_H);
    assert_eq!(height(vec![edge("a", "c", Role::Down)]), SNODE_H + 22.);
}

#[test]
fn a_long_list_goes_on_in_the_next_line() {
    let ids = ["a", "b", "c", "d", "e"];
    let model = ShapeModel {
        kind: ShapeKind::List,
        groups: vec![
            ids[..4].iter().map(|s| s.to_string()).collect(),
            vec!["e".into()],
        ],
        edges: vec![],
    };
    let l = layout_shape(&model, 3. * 44. + 2. * S_H_GAP, |_| 44.);
    let at = |id: &str| (l.pos[id].x, l.pos[id].y);
    let line = SNODE_H + S_V_GAP;
    assert_eq!(at("c"), (2. * (44. + S_H_GAP), 0.));
    assert_eq!(at("d"), (0., line));
    assert_eq!(at("e"), (0., 2. * line));
    // One that fits nowhere still has a line.
    let l = layout_shape(&model, 10., |_| 44.);
    assert_eq!(l.pos["b"].y, line);
}

/// A tree wider than its room is drawn closer together.
#[test]
fn a_wide_tree_closes_up_before_it_is_cut() {
    let edge = |a: usize, b: usize, slot| ShapeEdge {
        from_id: a.to_string(),
        to_id: b.to_string(),
        slot,
        cycle_back: false,
        role: Role::Next,
    };
    let model = ShapeModel {
        kind: ShapeKind::Tree,
        groups: vec![(0..7).map(|i| i.to_string()).collect()],
        edges: (1..7).map(|i| edge((i - 1) / 2, i, (i + 1) % 2)).collect(),
    };
    let free = layout_shape(&model, f32::INFINITY, |_| 44.);
    let tight = layout_shape(&model, free.width - 1., |_| 44.);
    assert!(tight.width < free.width, "{} {}", tight.width, free.width);
    let mut row: Vec<f32> = (3..7).map(|i| tight.pos[&i.to_string()].x).collect();
    row.sort_by(f32::total_cmp);
    assert!(row.windows(2).all(|w| w[1] - w[0] >= 44. + 8. - 0.01));
}
