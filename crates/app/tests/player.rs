use cpp_tutor_app::player::*;
#[test]
fn clamped_navigation_breakpoints_and_dead_lines() {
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
    // Past the last one it stays: a breakpoint button never does one step.
    for expected in [1, 3, 3] {
        p.next_breakpoint();
        assert_eq!(p.index, expected);
    }
    assert_eq!(p.hits_around(), (true, false));
    for expected in [1, 1] {
        p.prev_breakpoint();
        assert_eq!(p.index, expected);
    }
    assert_eq!(p.hits_around(), (false, true));
    // Step is one step, breakpoints or not.
    p.next();
    assert_eq!(p.index, 2);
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

/// The site's `.stdout-region`: content-sized between 10 % and 60 % of the
/// column, or pinned by a drag (8–60 %, see `divider.stdout`).
#[test]
fn resizable_stdout_reserves_space_for_the_trace() {
    use cpp_tutor_app::views::stdout_pane::height;
    let one_line = layout::shell::stdout_content_height(1);
    assert_eq!(height(one_line, 600., None, 6., None), 60.);
    assert_eq!(height(200., 600., None, 6., None), 200.);
    assert_eq!(height(1000., 600., None, 6., None), 360.);
    assert_eq!(height(one_line, 600., Some(0.4), 6., None), 240.);
    assert!(height(one_line, 435., Some(0.6), 6., None) <= 435. * 0.6);
    assert!(height(one_line, 600., Some(0.08), 6., None) >= 48.);
}

/// A pinned region still leaves the tabs and some memory under the
/// diagnostics (a desktop rule the site does not have: bb1e431).
#[test]
fn expanded_stdout_leaves_room_for_memory_on_error_steps() {
    use cpp_tutor_app::views::stdout_pane::height;
    for available in [390_f32, 435., 755., 1100.] {
        let diagnostics = (available * 0.32).min(185.) + 11. + 48. + 6.;
        let output = height(40., available, Some(0.6), diagnostics, None);
        let memory = available - output - diagnostics - 18. - 39. - 18.;
        assert!(memory >= 80., "{memory} px of memory at {available}");
    }
}

/// A recording still growing: `lines` so far, breakpoint on line 9.
fn live(lines: &[i32]) -> Player {
    let mut p = Player::default();
    p.toggle_breakpoint(9);
    p.begin_live(lines.iter().copied());
    p
}
#[test]
fn last_follows_a_growing_trace_until_the_user_moves() {
    let mut p = live(&[1, 2]);
    p.extend([3]);
    assert_eq!((p.index, p.len), (0, 3), "growth alone never moves it");
    p.last();
    p.extend([4, 5]);
    assert_eq!(p.index, 4);
    p.prev();
    p.extend([6]);
    assert_eq!(p.index, 3);
    p.last();
    p.goto(1); // a scrub
    p.extend([7]);
    assert_eq!(p.index, 1);
    p.last();
    p.extend([8]);
    p.finish(8);
    assert_eq!((p.index, p.len), (7, 8));
    // Finished: Last is a plain jump again.
    p.extend([9]);
    assert_eq!(p.len, 8);
}
#[test]
fn the_next_breakpoint_can_be_still_to_come() {
    let mut p = live(&[1, 2, 3]);
    p.next_breakpoint();
    assert_eq!(p.waiting(), Some(Until::Breakpoint));
    assert_eq!(p.index, 0, "it waits where it was");
    p.extend([4, 5]);
    assert_eq!(p.waiting(), Some(Until::Breakpoint));
    // Several hits in one update: the first one.
    p.extend([9, 6, 9]);
    assert_eq!((p.index, p.waiting()), (5, None));
    p.next_breakpoint();
    assert_eq!(p.index, 7);
    p.next_breakpoint();
    assert_eq!(p.waiting(), Some(Until::Breakpoint));
    // Moving, clearing or finishing gives up waiting.
    p.prev();
    assert_eq!(p.waiting(), None);
    p.last();
    p.next_breakpoint();
    p.toggle_breakpoint(4);
    assert_eq!(p.waiting(), None);
    p.last();
    p.next_breakpoint();
    p.finish(8);
    assert_eq!((p.index, p.waiting()), (7, None));
    // Without breakpoints there is nothing to wait for.
    let mut p = Player::default();
    p.begin_live([1, 2]);
    p.next_breakpoint();
    assert_eq!((p.index, p.waiting()), (0, None));
}
#[test]
fn over_and_out_stop_at_a_breakpoint_on_the_way() {
    let mut p = Player::new([1, 2, 9, 2, 3]);
    p.run(Until::Over, Some(4));
    assert_eq!(p.index, 4);
    p.first();
    p.toggle_breakpoint(9);
    p.run(Until::Over, Some(4));
    assert_eq!(p.index, 2);
    p.run(Until::Out, Some(4));
    assert_eq!(p.index, 4, "not at the one it is on");
    // A breakpoint after the landing does not matter.
    p.first();
    p.run(Until::Out, Some(1));
    assert_eq!(p.index, 1);
    // The call never returns: the end of the run.
    p.goto(3);
    p.run(Until::Out, None);
    assert_eq!((p.index, p.waiting()), (4, None));
}
#[test]
fn over_and_out_wait_for_a_call_still_running() {
    let mut p = live(&[1, 2, 3]);
    p.run(Until::Over, None);
    assert_eq!((p.index, p.waiting()), (0, Some(Until::Over)));
    p.extend_to([4, 5], None);
    assert_eq!((p.index, p.waiting()), (0, Some(Until::Over)));
    // It returned, and a breakpoint was hit after that, in one update.
    p.extend_to([6, 7, 9], Some(6));
    assert_eq!((p.index, p.waiting()), (6, None));
    // A breakpoint inside the call comes first.
    p.goto(7);
    p.run(Until::Out, None);
    p.extend_to([1, 9, 1, 1], Some(11));
    assert_eq!(p.index, 9);
    // The step asked for last is the one that counts.
    p.run(Until::Out, None);
    p.next();
    p.extend_to([1], Some(12));
    assert_eq!((p.index, p.waiting()), (10, None));
    // Ended inside the call.
    p.run(Until::Out, None);
    p.finish(13);
    assert_eq!((p.index, p.waiting()), (12, None));
}
#[test]
fn a_shorter_final_trace_trims_hits_and_clamps() {
    let mut p = live(&[1, 9, 2, 9, 9]);
    p.goto(4);
    p.finish(3);
    assert_eq!((p.index, p.len, p.hits()), (2, 3, &[1][..]));
    p.toggle_breakpoint(2);
    assert_eq!(p.hits(), &[1, 2]);
    p.toggle_breakpoint(9);
    p.toggle_breakpoint(9);
    assert_eq!(p.hits(), &[1, 2], "no hit past the end comes back");
    assert_eq!(p.dead_breakpoint_lines(), Vec::<i32>::new());
}

/// Output that does not fit starts with a whole line: it shows its end.
#[test]
fn output_that_is_cut_starts_with_a_whole_line() {
    use cpp_tutor_app::views::stdout_pane::whole_lines;
    let content = layout::shell::stdout_content_height(7);
    let h = whole_lines(content - 11., content, 12.);
    assert!(h <= content - 11.);
    let lines = (h - layout::shell::stdout_content_height(0) + 8.) / 18.;
    assert!((lines - lines.round()).abs() < 1e-3, "{lines} lines");
    assert_eq!(whole_lines(content, content, 12.), content);
}
