use engine::analysis::dp::{
    eval_expr, project_keys, reassemble_statements, score_candidate, DpMode, DpWrite, TrackedTable,
};
use std::collections::{HashMap, HashSet};

#[test]
fn statements_reassemble_multiline_recurrence_and_strip_comments() {
    let lines = [
        "dp[i] = min(".into(),
        " dp[i-1] + 1, // comment".into(),
        " dp[i-2] + 2".into(),
        ");".into(),
    ];
    let joined = reassemble_statements(&lines);
    assert_eq!(joined[0], "dp[i] = min( dp[i-1] + 1, dp[i-2] + 2 );");
}

#[test]
fn integer_expression_evaluator_matches_cpp_truncation_and_rejects_calls() {
    let env = HashMap::from([("i".into(), 5), ("n".into(), -10)]);
    assert_eq!(eval_expr("(i + 1) * 2", &env), Some(12));
    assert_eq!(eval_expr("n / 3", &env), Some(-3));
    assert_eq!(eval_expr("n % 3", &env), Some(-1));
    assert_eq!(eval_expr("abs(i)", &env), None);
    assert_eq!(eval_expr("i / 0", &env), None);
}

#[test]
fn candidate_scoring_requires_self_reference_and_single_recurrence_function() {
    let table = TrackedTable {
        cell_id: "stack-main-dp".into(),
        name: "dp".into(),
        max_dims: vec![8],
        writes: vec![
            DpWrite {
                step: 3,
                coord: vec![2],
            },
            DpWrite {
                step: 4,
                coord: vec![3],
            },
        ],
        write_steps: HashSet::from([3, 4]),
        self_ref_steps: HashSet::from([4]),
        write_depths: HashSet::from([1]),
        write_funcs: HashSet::from(["main".into()]),
        self_ref_funcs: HashSet::from(["main".into()]),
        ..Default::default()
    };
    let candidate = score_candidate(&table).unwrap();
    assert_eq!(candidate.mode, DpMode::BottomUp);
    assert_eq!(candidate.dims, vec![8]);
    let mut fill = table.clone();
    fill.self_ref_steps.clear();
    assert!(score_candidate(&fill).is_none());
}

#[test]
fn keyed_projection_keeps_integer_coordinates_stable() {
    let projection = project_keys(&["8".into(), "2".into(), "5".into()]);
    assert_eq!(projection.coord_of_key["2"], vec![2]);
    assert_eq!(projection.dims, vec![9]);
    assert!(projection.numeric);
}

#[test]
fn keyed_pair_projection_and_fallback_order() {
    let pairs = project_keys(&["(2, 4)".into(), "(0, 3)".into()]);
    assert_eq!(pairs.coord_of_key["(2, 4)"], vec![2, 4]);
    assert_eq!(pairs.dims, vec![3, 5]);
    assert!(!pairs.numeric);
    let fallback = project_keys(&["alpha".into(), "beta".into()]);
    assert_eq!(fallback.coord_of_key["beta"], vec![1]);
}

#[test]
fn rehash_keeps_key_ids() {
    let before = project_keys(&["9".into(), "2".into()]);
    let after = project_keys(&["2".into(), "9".into(), "4".into()]);
    assert_eq!(before.coord_of_key["9"], after.coord_of_key["9"]);
    assert_eq!(before.coord_of_key["2"], after.coord_of_key["2"]);
}
