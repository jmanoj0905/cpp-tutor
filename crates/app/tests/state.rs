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

#[test]
fn first_step_never_waits_for_analyses() {
    use cpp_tutor_app::state::Background;
    use std::time::{Duration, Instant};
    let (tx, rx) = std::sync::mpsc::channel();
    let now = Instant::now();
    let mut task = Background::start(move || {
        rx.recv_timeout(Duration::from_millis(500)).ok();
        42
    });
    assert!(task.poll().is_none());
    assert!(now.elapsed() < Duration::from_millis(250));
    tx.send(()).unwrap();
    while task.poll().is_none() {
        assert!(now.elapsed() < Duration::from_secs(2));
        std::thread::yield_now();
    }
    assert_eq!(task.poll(), Some(&42));
}

#[test]
#[ignore = "requires a recording"]
fn enter_trace_paints_memory_while_analysis_is_blocked() {
    if std::env::var_os("CPP_TUTOR_DOCKER").is_none() {
        return;
    }
    use cpp_tutor_app::{
        keymap::Action,
        run::{RunEvent, RunState},
        state::{AppState, Background, View},
        views::{editor_pane::Editor, root},
    };
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };
    let ctx = eframe::egui::Context::default();
    let mut state = AppState::new(&ctx, true);
    state.source = include_str!("../../../frontend/tests/fixtures/recursion/fib.cpp").into();
    let rec = runner::record_compat(&state.source, runner::Lang::Cpp, "").unwrap();
    let session = Arc::new(engine::Session::open(&rec).unwrap());
    state.run = RunState::Indexing;
    state.dispatch(RunEvent::Indexed(Ok(session)));
    let (tx, rx) = std::sync::mpsc::channel();
    state.panels.work = Some(Background::start(move || {
        rx.recv_timeout(Duration::from_millis(500)).ok();
    }));
    let mut editor = Editor::default();
    let start = Instant::now();
    while !state.rendered {
        let _ = ctx.run(Default::default(), |ctx| {
            state.poll(ctx);
            root::show(ctx, &mut state, &mut editor);
        });
        assert!(start.elapsed() < Duration::from_millis(400));
    }
    assert_eq!(state.player.index, 0);
    assert!(!state.panels.ready);
    state.act(Action::ToggleTree);
    assert_eq!(state.panels.view, View::Calls);
    state.act(Action::ToggleTree);
    assert_eq!(state.panels.view, View::Memory);
    for id in [
        "call-log",
        "show-shapes",
        "show-graph",
        "show-dp",
        "show-heap",
    ] {
        state.command(id, None);
        assert_eq!(state.player.index, 0);
    }
    state.act(Action::Stop);
    tx.send(()).unwrap();
    assert!(state.panels.work.is_none());
    assert!(!state.trace());
}
