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
    let source = include_str!("../../../frontend/tests/fixtures/dp/coin-change.cpp");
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
        s.source = include_str!("../../../frontend/tests/fixtures/dp/compile-error.cpp").into();
    }
}
