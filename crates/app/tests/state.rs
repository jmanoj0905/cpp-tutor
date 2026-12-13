use cpp_tutor_app::state::Generation;
#[test]
fn stale_results_cannot_replace_a_new_or_cancelled_run() {
    let mut g = Generation::default();
    let first = g.begin();
    let next = g.begin();
    assert!(!g.accepts(first));
    assert!(g.accepts(next));
    g.cancel();
    assert!(!g.accepts(next));
}
