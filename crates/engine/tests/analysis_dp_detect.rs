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

#[test]
fn sparse_keys_preserve_labels_without_a_dense_grid() {
    for k in ["999999999", "(99999, 99999)"] {
        let p = project_keys(&[k.to_owned()]);
        assert_eq!(p.dims, [1]);
        assert!(!p.numeric);
        assert_eq!(p.label_at["0"], k);
        assert_eq!(p.coord_of_key[k], [0]);
    }
}

#[test]
fn index_expressions_with_secondary_arrays_reject_invalid_coordinates() {
    use engine::analysis::dp::{
        eval_index_expr,
        ArrayValue::{Array, Scalar},
    };
    let env = HashMap::from([("i".into(), 5), ("j".into(), 2), ("n".into(), 10)]);
    let row = |xs: &[i64]| Array(xs.iter().copied().map(Scalar).collect());
    let arrays = HashMap::from([
        ("coins".into(), row(&[1, 3, 4])),
        ("w".into(), row(&[1, 3, 4, 5])),
        ("grid".into(), Array(vec![row(&[1, 2]), row(&[3, 4])])),
    ]);
    for (src, n) in [
        ("i", 5),
        ("i - 1", 4),
        ("i-2", 3),
        ("j + 1", 3),
        ("2 * i", 10),
        ("n / 3", 3),
        ("-n / 3", -3),
        ("n % 3", 1),
        ("(i + j) * 2", 14),
        ("-i + 6", 1),
        ("7", 7),
        ("coins[j]", 4),
        ("n - coins[0]", 9),
        ("i - coins[j - 1]", 2),
        ("w[i - 4] * 2", 6),
        ("grid[1][0]", 3),
        ("grid[j - 2][j - 1]", 2),
    ] {
        assert_eq!(eval_index_expr(src, &env, &arrays), Some(n), "{src}");
    }
    for src in [
        "k",
        "f(i)",
        "i++",
        "arr[i]",
        "i / 0",
        "i % 0",
        "(int)i",
        "",
        "i +",
        "coins[9]",
        "coins[j - 5]",
        "coins[k]",
        "coins",
        "coins[0][0]",
        "grid[0]",
        "other[0]",
    ] {
        assert_eq!(eval_index_expr(src, &env, &arrays), None, "{src}");
    }
}

#[test]
fn read_set_preserves_source_order_and_skips_unknown_indices() {
    use engine::analysis::dp::{count_subscripts, resolve_occurrences, subscript_occurrences};
    let env = HashMap::from([("i".into(), 2), ("j".into(), 3)]);
    let one = "dp[i] = dp[i - 1] + dp[i - 2];";
    let two = "dp[i][j] = dp[i - 1][j] + dp[i][j - 1];";
    assert_eq!(
        subscript_occurrences(one, "dp"),
        [["i"], ["i - 1"], ["i - 2"]]
    );
    assert_eq!(
        subscript_occurrences(two, "dp"),
        [["i", "j"], ["i - 1", "j"], ["i", "j - 1"]]
    );
    assert!(subscript_occurrences("memo2[i] = xdp[i];", "dp").is_empty());
    assert_eq!(
        subscript_occurrences("if (memo[n] != -1) return memo[n];", "memo"),
        [["n"], ["n"]]
    );
    assert_eq!(
        resolve_occurrences(two, "dp", &env, &HashMap::new()),
        [[2, 3], [1, 3], [2, 2]]
    );
    assert_eq!(
        resolve_occurrences("dp[i] = dp[f(i)] + dp[i - 1];", "dp", &env, &HashMap::new()),
        [[2], [1]]
    );
    assert_eq!(count_subscripts(one, "dp"), 3);
    assert_eq!(count_subscripts("a[i] = i * 2;", "a"), 1);
}

#[test]
fn statements_stop_at_braces_comments_and_the_lookahead_limit() {
    use engine::analysis::dp::statement_at_exec_line;
    for (source, line, expected) in [
        (
            "  dp[i] = dp[i-1] + dp[i-2];",
            1,
            "dp[i] = dp[i-1] + dp[i-2];",
        ),
        (
            "if (dp[n] != -1) {\n    return dp[n];\n}",
            1,
            "if (dp[n] != -1) {",
        ),
        (
            "if (dp[n] != -1) {\n    return dp[n];\n}",
            2,
            "return dp[n];",
        ),
        (
            "if (s[i] == s[j]\n    && dp[i+1][j-1]) {\n  dp[i][j] = true;\n}",
            1,
            "if (s[i] == s[j] && dp[i+1][j-1]) {",
        ),
        (
            "printf(\"dp[%d) = \", i);\nnext();",
            1,
            "printf(\"dp[%d) = \", i);",
        ),
        (
            "dp[i] = 1; // dp[i-1] + dp[i-2]\ndp[j] = 2;",
            1,
            "dp[i] = 1;",
        ),
        (
            "dp[i] = dp[i-1]\n + dp[i-2];",
            2,
            "dp[i] = dp[i-1] + dp[i-2];",
        ),
        (
            "dp[i] = min(\n dp[i-1],\n dp[i-2]\n);",
            4,
            "dp[i] = min( dp[i-1], dp[i-2] );",
        ),
        (
            "if (coins[k] <= a && dp[a - coins[k]] + 1 < dp[a])\n  dp[a] = dp[a - coins[k]] + 1;",
            2,
            "dp[a] = dp[a - coins[k]] + 1;",
        ),
    ] {
        let lines: Vec<_> = source.lines().map(str::to_owned).collect();
        let statements = reassemble_statements(&lines);
        assert_eq!(
            statement_at_exec_line(&lines, &statements, line),
            expected,
            "{source}"
        );
    }
    let lines: Vec<_> = "f(\n1,\n2,\n3,\n4,\n5,\n6,\n7,\n8,\n9,"
        .lines()
        .map(str::to_owned)
        .collect();
    let statements = reassemble_statements(&lines);
    assert_eq!(statements.len(), 10);
    assert_eq!(statements[0], "f( 1, 2, 3, 4, 5, 6, 7,");
}

#[test]
fn keyed_projection_retains_first_write_order_for_negative_keys_and_handles_empty_maps() {
    let p = project_keys(&["-1".into(), "8".into()]);
    assert!(!p.numeric);
    assert_eq!(p.dims, [2]);
    assert_eq!(p.label_at["0"], "-1");
    let p = project_keys(&[]);
    assert_eq!(p.dims, [0]);
    assert!(p.coord_of_key.is_empty());
}

#[test]
fn last_seen_is_manual_even_when_a_lookup_precedes_every_write() {
    let mut table = TrackedTable {
        keyed: true,
        name: "lastSeen".into(),
        cell_id: "last".into(),
        write_steps: HashSet::from([3, 4]),
        writes: vec![DpWrite {
            step: 3,
            coord: vec![0],
        }],
        key_order: vec!["'a'".into()],
        write_depths: HashSet::from([1]),
        self_ref_steps: HashSet::from([3, 4]),
        self_ref_funcs: HashSet::from(["main".into()]),
        ..Default::default()
    };
    assert!(score_candidate(&table).is_none());
    let tables = HashMap::from([("last".into(), table.clone())]);
    assert!(engine::analysis::dp::promote_to_dp(&tables, "last")
        .unwrap()
        .keyed
        .is_some());
    table.name = "memo".into();
    assert!(score_candidate(&table).is_some());
}
