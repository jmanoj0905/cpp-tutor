use cpp_tutor_app::player::*;
#[test]
fn clamped_navigation_breakpoint_fallback_and_dead_lines() {
    let mut p = Player::new([1, 3, 2, 3, 4]);
    p.prev();
    assert_eq!(p.index, 0);
    p.goto(99);
    assert_eq!(p.index, 4);
    p.next();
    assert_eq!(p.index, 4);
    p.first();
    for line in [10, 2, 5, 2, 3] {
        p.toggle_breakpoint(line)
    }
    assert_eq!(p.dead_breakpoint_lines(), vec![5, 10]);
    assert_eq!(p.hits(), &[1, 3]);
    for expected in [1, 3, 4] {
        p.next_breakpoint();
        assert_eq!(p.index, expected);
    }
    p.prev_breakpoint();
    assert_eq!(p.index, 3);
    p.prev_breakpoint();
    assert_eq!(p.index, 1);
    p.prev_breakpoint();
    assert_eq!(p.index, 0);
    p.last();
    assert_eq!(p.index, 4);
    p.clear();
    assert!(p.hits().is_empty());
    let mut empty = Player::default();
    empty.last();
    empty.next();
    assert_eq!(empty.index, 0);
}
#[test]
fn hold_to_scrub_drops_stale_requests() {
    let mut s = StepScheduler::default();
    for i in 0..100 {
        s.request(i);
    }
    assert_eq!(s.take(), Some(99));
    assert_eq!(s.take(), None);
}
#[test]
fn elapsed_resets_and_freezes() {
    let mut timer = Elapsed::default();
    let start = std::time::Instant::now();
    let later = start + std::time::Duration::from_millis(2800);
    timer.start(start);
    assert_eq!(timer.at(later).as_secs(), 2);
    timer.stop(later);
    assert_eq!(
        timer
            .at(later + std::time::Duration::from_secs(7))
            .as_secs(),
        2
    );
    timer.start(later);
    assert_eq!(timer.at(later).as_secs(), 0);
}

#[test]
fn resizable_stdout_reserves_space_for_the_trace() {
    use cpp_tutor_app::views::stdout_pane::height;
    assert_eq!(height(None, 600., 0.), 69.);
    assert_eq!(height(Some(0.4), 600., 0.), 240.);
    assert!(height(Some(1.), 435., 0.) <= 175.);
    assert!(height(Some(-1.), 600., 0.) >= 40.);
}

#[test]
fn expanded_stdout_leaves_room_for_memory_on_error_steps() {
    use cpp_tutor_app::views::stdout_pane::height;
    for available in [390_f32, 435., 755., 1100.] {
        let diagnostics = (available * 0.32).min(185.) + 11. + 48.;
        let output = height(Some(1.), available, diagnostics);
        let memory = available - output - diagnostics - 18. - 39. - 18.;
        assert!(memory >= 80., "{memory} px of memory at {available}");
    }
}
