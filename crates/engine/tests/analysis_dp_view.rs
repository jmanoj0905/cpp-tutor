use engine::analysis::dp::*;
#[test]
fn out_of_bounds_indices_are_misses_too() {
    let reads = resolve_occurrences(
        "dp[x-1] + dp[x]",
        "dp",
        &[("x".into(), 0)].into(),
        &ArrayEnv::new(),
    );
    assert_eq!(reads, vec![vec![-1], vec![0]]);
}
#[test]
fn read_heat_stops_at_current_step() {
    let log = [("1".into(), vec![3, 5, 12]), ("2".into(), vec![11])].into();
    let counts = read_counts(&log, 5);
    assert_eq!(counts.len(), 1);
    assert_eq!(counts["1"], 2);
}
#[test]
fn provenance_keeps_nested_operands() {
    let (op, args) = split_operands("std::min(dp[i-1], f(a, b))");
    assert_eq!(op.as_deref(), Some("min"));
    assert_eq!(args, ["dp[i-1]", "f(a, b)"]);
}

#[test]
#[ignore = "requires a recording"]
fn hit_and_miss_same_step() {
    if std::env::var_os("CPP_TUTOR_DOCKER").is_none() {
        return;
    }
    let source = include_str!("../../../frontend/tests/fixtures/dp/edit-distance.cpp");
    let rec = runner::record_compat(source, runner::Lang::Cpp, "").unwrap();
    let s = engine::Session::open(&rec).unwrap();
    let a = s.dp();
    let c = &a.candidates[0];
    let view = a.dp_view(&s, c, 9);
    assert!(view.reads.iter().any(|r| r.coord == [1, 2] && !r.hit));
    assert!(view.reads.iter().any(|r| r.coord == [0, 1] && r.hit));
    let cone = a.cone(&s, c);
    assert!(cone["3,3"].operands.contains(&vec![2, 2]));
    assert!(cone["2,2"].dependents.contains(&vec![3, 3]));
    assert!(std::sync::Arc::ptr_eq(&cone, &a.cone(&s, c)));
    let log = a.read_steps(&s, c);
    assert!(std::sync::Arc::ptr_eq(&log, &a.read_steps(&s, c)));
    assert!(explain_write(&s, c, &vec![3, 3], 35).is_some());
}
#[test]
fn assignments_and_winners() {
    assert_eq!(
        split_assignment("dp[i] += dp[i-1];", "dp"),
        Some(("+=".into(), "dp[i-1]".into()))
    );
    assert_eq!(split_assignment("dp[i] == dp[i-1]", "dp"), None);
    let ops = [4, 2, 2].map(|value| DpOperand {
        text: value.to_string(),
        value: Some(value),
    });
    assert_eq!(pick_winner(Some("min"), &ops, "2"), Some(1));
    assert_eq!(pick_winner(Some("max"), &ops, "4"), Some(0));
}
#[test]
fn fill_order_uses_distinct_steps_and_excludes_ghosts() {
    let cells = [Some(4), None, Some(1), Some(4)]
        .into_iter()
        .enumerate()
        .map(|(i, write_step)| DpCellView {
            id: i.to_string(),
            coord: vec![i as i64],
            value: "0".into(),
            write_step,
            label: None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        fill_order(&cells),
        [("0".into(), 2), ("2".into(), 1), ("3".into(), 2)].into()
    );
}
