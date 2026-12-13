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
