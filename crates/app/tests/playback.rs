use cpp_tutor_app::{
    run::RunState,
    state::AppState,
    views::{editor_pane::Editor, root},
};
use eframe::egui::{pos2, vec2, Context, Event, Key, Modifiers, RawInput, Rect};
use std::time::{Duration, Instant};

fn key(key: Key, command: bool) -> Event {
    Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers: Modifiers {
            mac_cmd: command,
            command,
            ..Default::default()
        },
    }
}
fn paint(ctx: &Context, state: &mut AppState, editor: &mut Editor, events: Vec<Event>) {
    // A key tap includes release. Otherwise egui treats the next Esc as
    // auto-repeat and the shortcut correctly ignores it.
    let events = events
        .into_iter()
        .flat_map(|event| {
            let mut release = event.clone();
            if let Event::Key { pressed, .. } = &mut release {
                *pressed = false;
            }
            [event, release]
        })
        .collect();
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1280., 800.))),
        events,
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        state.poll(ctx);
        root::show(ctx, state, editor)
    });
}
#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn visualize_step_close_overlays_stop_and_compile_error() {
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let ctx = Context::default();
    let mut s = AppState::new(&ctx, true);
    let mut editor = Editor::default();
    let source = include_str!("../../../tests/fixtures/dp/coin-change.cpp");
    s.source = source.into();
    for pass in 0..2 {
        paint(&ctx, &mut s, &mut editor, vec![]);
        paint(&ctx, &mut s, &mut editor, vec![key(Key::Enter, true)]);
        assert!(s.run.busy());
        let start = Instant::now();
        while s.run.busy() && start.elapsed() < Duration::from_secs(55) {
            std::thread::sleep(Duration::from_millis(30));
            paint(&ctx, &mut s, &mut editor, vec![]);
        }
        if pass == 1 {
            assert!(matches!(
                s.run,
                RunState::CompileError { line: Some(_), .. }
            ));
            break;
        }
        assert!(s.trace(), "{}", s.run.stage());
        assert_eq!(s.source, source);
        paint(&ctx, &mut s, &mut editor, vec![key(Key::ArrowRight, false)]);
        assert_eq!(s.player.index, 1);
        paint(&ctx, &mut s, &mut editor, vec![key(Key::K, true)]);
        assert!(s.palette.is_some());
        paint(&ctx, &mut s, &mut editor, vec![key(Key::Escape, false)]);
        assert!(s.palette.is_none() && s.trace());
        paint(&ctx, &mut s, &mut editor, vec![key(Key::End, false)]);
        assert_eq!(s.player.index + 1, s.player.len);
        assert!(!s
            .run
            .session()
            .unwrap()
            .stdout_at(s.player.index)
            .is_empty());
        paint(&ctx, &mut s, &mut editor, vec![key(Key::Escape, false)]);
        assert!(s.editable());
        s.source = include_str!("../../../tests/fixtures/dp/compile-error.cpp").into();
    }
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn next_honors_breakpoints_across_reruns_and_clear() {
    use cpp_tutor_app::run::RunEvent;
    let ctx = Context::default();
    let mut state = AppState::new(&ctx, true);
    let mut editor = Editor::default();
    let recording = runner::record_compat(&state.source, state.lang, "").unwrap();
    let session = std::sync::Arc::new(engine::Session::open(&recording).unwrap());
    let target = (2..session.rows())
        .find(|i| session.row(*i).line != session.row(1).line)
        .unwrap();
    for run in 0..2 {
        state.run = RunState::Indexing;
        state.dispatch(RunEvent::Indexed(Ok(session.clone())));
        if run == 0 {
            state.player.toggle_breakpoint(session.row(target).line);
            state.player.toggle_breakpoint(1);
        }
        paint(&ctx, &mut state, &mut editor, vec![]);
        paint(
            &ctx,
            &mut state,
            &mut editor,
            vec![key(Key::ArrowRight, false)],
        );
        assert_eq!(state.player.index, target, "run {run}");
        assert_eq!(state.player.dead_breakpoint_lines(), [1]);
        if run == 1 {
            state.command("clear-bp", None);
            state.player.first();
            state.command("next", None);
            assert_eq!(state.player.index, 1);
            assert!(state.player.breakpoints.is_empty());
        }
        state.dispatch(RunEvent::Esc);
    }
}

#[test]
fn paste_and_undo_preserve_the_entire_editor_buffer() {
    let ctx = Context::default();
    let mut s = AppState::new(&ctx, true);
    let mut editor = Editor::default();
    let original = s.source.clone();
    paint(&ctx, &mut s, &mut editor, vec![]);
    paint(&ctx, &mut s, &mut editor, vec![key(Key::A, true)]);
    let input = RawInput {
        events: vec![Event::Paste("int main() { return 0; }".into())],
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| root::show(ctx, &mut s, &mut editor));
    assert_eq!(s.source, "int main() { return 0; }");
    paint(&ctx, &mut s, &mut editor, vec![key(Key::Z, true)]);
    assert_eq!(s.source, original);
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn ub_line_uses_error_highlight_during_playback() {
    use cpp_tutor_app::{run::RunEvent, theme::Theme, views::code_pane};
    let ctx = Context::default();
    let mut s = AppState::new(&ctx, true);
    let mut editor = Editor::default();
    s.source = include_str!("../../../tests/fixtures/ub/invalid-read.cpp").into();
    let recording = runner::record_compat(&s.source, s.lang, "").unwrap();
    let session = std::sync::Arc::new(engine::Session::open(&recording).unwrap());
    let step = (0..session.rows())
        .find(|&i| session.error_at(i).and_then(engine::ub::diagnose).is_some())
        .unwrap();
    s.run = RunState::Indexing;
    s.dispatch(RunEvent::Indexed(Ok(session)));
    s.player.goto(step);
    let frame = ctx.run(RawInput::default(), |ctx| {
        eframe::egui::CentralPanel::default()
            .show(ctx, |ui| code_pane::show(ui, &mut s, &mut editor));
    });
    assert!(frame
        .shapes
        .iter()
        .any(|item| matches!(&item.shape,eframe::egui::Shape::Rect(r) if r.fill == Theme::ERROR)));
}
