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
fn shift(k: Key) -> Event {
    let mut e = key(k, false);
    if let Event::Key { modifiers, .. } = &mut e {
        *modifiers = Modifiers::SHIFT
    }
    e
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
        while s.run.running() && start.elapsed() < Duration::from_secs(55) {
            std::thread::sleep(Duration::from_millis(30));
            paint(&ctx, &mut s, &mut editor, vec![]);
        }
        if pass == 1 {
            assert!(matches!(
                &s.run,
                RunState::CompileError(e) if e.line.is_some()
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
        paint(&ctx, &mut s, &mut editor, vec![key(Key::E, true)]);
        assert!(s.editable());
        s.source = include_str!("../../../tests/fixtures/dp/compile-error.cpp").into();
    }
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn breakpoints_stop_across_reruns_and_clear() {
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
        paint(&ctx, &mut state, &mut editor, vec![shift(Key::ArrowRight)]);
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
    assert!(frame.shapes.iter().any(
        |item| matches!(&item.shape,eframe::egui::Shape::Rect(r) if r.fill == Theme::error_line())
    ));
}

// ── The code pane and the step controls, as the site draws them ──────────

use cpp_tutor_app::{run::RunEvent, scene::css, scene::SceneRecorder, theme::Theme};
use eframe::egui::{PointerButton, Pos2};
use layout::scene::Node;

/// A fresh state traced over `src` at step 0, painted once.
fn traced(src: &str) -> (Context, AppState, Editor) {
    let ctx = Context::default();
    let mut s = AppState::new(&ctx, true);
    let mut editor = Editor::default();
    s.source = src.into();
    let recording = runner::record_compat(&s.source, s.lang, "").unwrap();
    let session = std::sync::Arc::new(engine::Session::open(&recording).unwrap());
    s.run = RunState::Indexing;
    s.dispatch(RunEvent::Indexed(Ok(session)));
    paint(&ctx, &mut s, &mut editor, vec![]);
    (ctx, s, editor)
}

/// The nodes one frame draws.
fn scene(ctx: &Context, s: &mut AppState, editor: &mut Editor) -> Vec<Node> {
    s.scene = SceneRecorder::on();
    paint(ctx, s, editor, vec![]);
    let nodes = s.scene.take();
    s.scene = SceneRecorder::off();
    nodes
}

fn find<'a>(nodes: &'a [Node], id: &str) -> Option<&'a Node> {
    nodes.iter().find(|n| n.id == id)
}

fn get<'a>(nodes: &'a [Node], id: &str) -> &'a Node {
    find(nodes, id).unwrap_or_else(|| panic!("no node {id}"))
}

fn centre(n: &Node) -> Pos2 {
    pos2(n.rect[0] + n.rect[2] / 2., n.rect[1] + n.rect[3] / 2.)
}

/// A press and release at `at`, the pointer resting there in between.
fn click(ctx: &Context, s: &mut AppState, editor: &mut Editor, at: Pos2) {
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::default(),
    };
    for events in [
        vec![Event::PointerMoved(at)],
        vec![button(true)],
        vec![button(false)],
        vec![Event::PointerMoved(pos2(1., 1.))],
    ] {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1280., 800.))),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            s.poll(ctx);
            root::show(ctx, s, editor)
        });
    }
}

fn click_node(ctx: &Context, s: &mut AppState, editor: &mut Editor, id: &str) {
    let nodes = scene(ctx, s, editor);
    let at = centre(get(&nodes, id));
    click(ctx, s, editor, at)
}

fn rect_of(n: &Node) -> layout::Rect {
    layout::Rect {
        left: n.rect[0],
        top: n.rect[1],
        right: n.rect[0] + n.rect[2],
        bottom: n.rect[1] + n.rect[3],
    }
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn counter_reads_step_k_of_n_beside_slider() {
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let (ctx, mut s, mut ed) = traced(include_str!("../../../tests/fixtures/stl/vector-bool.cpp"));
    let n = s.player.len;
    assert!(n > 4 && n <= layout::vcr::STEP_MARK_LIMIT);
    let nodes = scene(&ctx, &mut s, &mut ed);
    let (bar, slider, counter) = (
        get(&nodes, "vcr"),
        get(&nodes, "vcr.slider"),
        get(&nodes, "vcr.counter"),
    );
    // "Step N of M" on the timeline row, right of the slider (gap 10),
    // ending at the bar's 12px padding.
    assert_eq!(
        counter.text.as_deref(),
        Some(format!("Step 1 of {n}").as_str())
    );
    assert_eq!(counter.rect[1], slider.rect[1]);
    assert!((counter.rect[0] - (slider.rect[0] + slider.rect[2] + 10.)).abs() < 0.01);
    assert!((counter.rect[0] + counter.rect[2] - (bar.rect[0] + bar.rect[2] - 12.)).abs() < 0.01);
    assert_eq!(
        counter.color.as_deref(),
        Some(css(Theme::ink_soft()).as_str())
    );
    // One mark per step on the thumb's travel range.
    for i in 0..n {
        let m = get(&nodes, &format!("vcr.mark[{i}]"));
        let want = layout::vcr::mark(i, n, rect_of(slider));
        assert!((m.rect[0] - want.left).abs() < 0.01, "mark {i}");
    }
    assert!(find(&nodes, &format!("vcr.mark[{n}]")).is_none());
    // First/Prev are disabled on the first step, Next/Last on the last.
    let opacity = |nodes: &[Node], id: &str| get(nodes, id).opacity;
    assert_eq!(opacity(&nodes, "vcr.first"), 0.35);
    assert_eq!(opacity(&nodes, "vcr.prev"), 0.35);
    assert_eq!(opacity(&nodes, "vcr.next"), 1.);
    click_node(&ctx, &mut s, &mut ed, "vcr.prev");
    assert_eq!(s.player.index, 0, "a disabled button does nothing");
    click_node(&ctx, &mut s, &mut ed, "vcr.next");
    assert_eq!(s.player.index, 1);
    let nodes = scene(&ctx, &mut s, &mut ed);
    assert_eq!(
        get(&nodes, "vcr.counter").text.as_deref(),
        Some(format!("Step 2 of {n}").as_str())
    );
    click_node(&ctx, &mut s, &mut ed, "vcr.last");
    assert_eq!(s.player.index, n - 1);
    let nodes = scene(&ctx, &mut s, &mut ed);
    assert_eq!(opacity(&nodes, "vcr.next"), 0.35);
    assert_eq!(opacity(&nodes, "vcr.last"), 0.35);
    assert_eq!(opacity(&nodes, "vcr.first"), 1.);
    click_node(&ctx, &mut s, &mut ed, "vcr.next");
    assert_eq!(s.player.index, n - 1, "clamped at the end");
    click_node(&ctx, &mut s, &mut ed, "vcr.first");
    assert_eq!(s.player.index, 0);
    // Pressing on the slider scrubs to the step under the pointer.
    let nodes = scene(&ctx, &mut s, &mut ed);
    let m = layout::vcr::mark(3, n, rect_of(get(&nodes, "vcr.slider")));
    click(
        &ctx,
        &mut s,
        &mut ed,
        pos2((m.left + m.right) / 2., (m.top + m.bottom) / 2.),
    );
    assert_eq!(s.player.index, 3);
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn relative_line_numbers_match_site() {
    use cpp_tutor_app::settings::LineNumbers;
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let (ctx, mut s, mut ed) = traced(include_str!("../../../tests/fixtures/stl/vector-bool.cpp"));
    s.settings.line_numbers = LineNumbers::Relative;
    let session = s.run.session().unwrap().clone();
    let label = |nodes: &[Node], line: i32| {
        let n = get(nodes, &format!("code.gutter[{line}]"));
        (
            n.text.clone().unwrap(),
            n.font.unwrap().weight,
            n.color.clone().unwrap(),
        )
    };
    let ink = css(Theme::ink());
    let dim = css(Theme::gutter());
    // Step 0: nothing ran yet, so the next line is current.
    let next = session.row(0).line;
    let nodes = scene(&ctx, &mut s, &mut ed);
    assert_eq!(label(&nodes, next), (next.to_string(), 700, ink.clone()));
    assert!(find(&nodes, "code.marker.prev").is_none());
    // Later: the just-executed line is current (bold ink, its own number),
    // every other line shows its distance; green arrow and tint on it, the
    // ink arrow on the next line, and the two words saying so.
    let k = (2..session.rows())
        .find(|&i| session.row(i).line != session.row(i - 1).line)
        .unwrap();
    s.player.goto(k);
    let (just, next) = (session.row(k - 1).line, session.row(k).line);
    let nodes = scene(&ctx, &mut s, &mut ed);
    assert_eq!(label(&nodes, just), (just.to_string(), 700, ink.clone()));
    for line in 1..=10 {
        if line != just {
            assert_eq!(
                label(&nodes, line),
                ((line - just).abs().to_string(), 400, dim.clone())
            );
        }
    }
    let row = |line: i32| get(&nodes, &format!("code.line[{line}]")).rect;
    let inside = |marker: &Node, line: i32| {
        let c = centre(marker).y;
        c > row(line)[1] && c < row(line)[1] + row(line)[3]
    };
    let prev = get(&nodes, "code.marker.prev");
    assert!(inside(prev, just));
    assert_eq!(prev.color.as_deref(), Some(css(Theme::green()).as_str()));
    let arrow = get(&nodes, "code.marker.next");
    assert!(inside(arrow, next));
    assert_eq!(arrow.color.as_deref(), Some(css(Theme::ink()).as_str()));
    let tags = |nodes: &[Node]| -> Vec<Node> {
        let tags = nodes.iter().filter(|n| n.id.starts_with("code.tag["));
        tags.cloned().collect()
    };
    for tag in tags(&nodes) {
        let line = match tag.text.as_deref() {
            Some("ran") => just,
            Some("next") => next,
            other => panic!("{other:?}"),
        };
        assert!(inside(&tag, line));
    }
    assert_eq!(tags(&nodes).len(), 2);
    assert_eq!(
        get(&nodes, &format!("code.next[{next}]")).fill,
        Some(css(Theme::ink()))
    );
    // The closing brace both ran and is current at the end: one word for it.
    let same = (1..session.rows())
        .find(|&i| session.row(i).line == session.row(i - 1).line)
        .unwrap();
    s.player.goto(same);
    let again = tags(&scene(&ctx, &mut s, &mut ed));
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].text.as_deref(), Some("end"));
    s.player.goto(k);
    let tint = |nodes: &[Node], line: i32| get(nodes, &format!("code.line[{line}]")).fill.clone();
    assert_eq!(tint(&nodes, just), Some(css(Theme::just_executed())));
    assert_eq!(tint(&nodes, next), None, "the next line is not tinted");
    // Absolute numbering is the stock gutter.
    s.settings.line_numbers = LineNumbers::Absolute;
    let nodes = scene(&ctx, &mut s, &mut ed);
    for line in 1..=10 {
        assert_eq!(label(&nodes, line), (line.to_string(), 400, dim.clone()));
    }
    // Editing: the cursor line is current and gets the active-line tint;
    // no arrows.
    s.settings.line_numbers = LineNumbers::Relative;
    s.dispatch(RunEvent::Esc);
    paint(&ctx, &mut s, &mut ed, vec![]);
    click_node(&ctx, &mut s, &mut ed, "code.line[5]");
    let nodes = scene(&ctx, &mut s, &mut ed);
    assert_eq!(label(&nodes, 5), ("5".into(), 700, ink.clone()));
    assert_eq!(label(&nodes, 3), ("2".into(), 400, dim.clone()));
    assert_eq!(tint(&nodes, 5), Some(css(Theme::active_line())));
    assert!(find(&nodes, "code.marker.next").is_none());
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn breakpoints_mark_lines_ticks_and_the_dead_notice() {
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let src = include_str!("../../../tests/fixtures/stl/vector-bool.cpp");
    let (ctx, mut s, mut ed) = traced(src);
    let nodes = scene(&ctx, &mut s, &mut ed);
    assert!(
        find(&nodes, "vcr.clear").is_none(),
        "no Clear without breakpoints"
    );
    // A click on a line in trace mode toggles a breakpoint: a 3px blue bar.
    click_node(&ctx, &mut s, &mut ed, "code.line[7]");
    assert!(s.player.breakpoints.contains(&7));
    let nodes = scene(&ctx, &mut s, &mut ed);
    let bar = get(&nodes, "code.breakpoint[7]");
    assert_eq!(
        (bar.rect[2], bar.fill.clone()),
        (3., Some(css(Theme::blue())))
    );
    assert_eq!(bar.rect[0], get(&nodes, "code.line[7]").rect[0]);
    // One tick per step on the line.
    let ticks: Vec<&Node> = nodes
        .iter()
        .filter(|n| n.id.starts_with("vcr.tick["))
        .collect();
    assert_eq!(ticks.len(), s.player.hits().len());
    assert!(!ticks.is_empty() && ticks.iter().all(|t| t.fill == Some(css(Theme::blue()))));
    assert!(find(&nodes, "vcr.clear").is_some());
    assert!(find(&nodes, "vcr.notice").is_none());
    // Line 2 never runs: a dead breakpoint, grey bar, dimmed line, and the
    // notice under the slider in ink on the notice yellow.
    click_node(&ctx, &mut s, &mut ed, "code.line[2]");
    let nodes = scene(&ctx, &mut s, &mut ed);
    let dead = get(&nodes, "code.dead[2]");
    assert_eq!(
        (dead.fill.clone(), dead.opacity),
        (Some(css(Theme::ink_soft())), 0.75)
    );
    assert_eq!(get(&nodes, "code.line[2]").opacity, 0.75);
    assert!(find(&nodes, "code.breakpoint[2]").is_none());
    let notice = get(&nodes, "vcr.notice");
    assert_eq!(
        notice.text.as_deref(),
        Some("Breakpoint on line 2 is never reached in this trace.")
    );
    assert_eq!(notice.fill, Some(css(Theme::notice())));
    assert_eq!(notice.color, Some(css(Theme::ink())));
    assert!(notice.rect[1] > get(&nodes, "vcr.slider").rect[1]);
    assert!(notice.rect[1] < get(&nodes, "vcr.first").rect[1]);
    // Clear removes them all, and itself.
    click_node(&ctx, &mut s, &mut ed, "vcr.clear");
    assert!(s.player.breakpoints.is_empty());
    let nodes = scene(&ctx, &mut s, &mut ed);
    assert!(find(&nodes, "vcr.clear").is_none() && find(&nodes, "code.breakpoint[7]").is_none());
    // Edit-mode clicks place the cursor and never toggle; breakpoints
    // survive Stop and the next trace.
    click_node(&ctx, &mut s, &mut ed, "code.line[7]");
    click_node(&ctx, &mut s, &mut ed, "code.line[2]");
    s.dispatch(RunEvent::Esc);
    paint(&ctx, &mut s, &mut ed, vec![]);
    click_node(&ctx, &mut s, &mut ed, "code.line[4]");
    assert_eq!(
        s.player.breakpoints.iter().copied().collect::<Vec<_>>(),
        [2, 7]
    );
    // While editing the bars stay (the site hands the editor its
    // breakpoints too); none is dead without a trace.
    let nodes = scene(&ctx, &mut s, &mut ed);
    for line in [2, 7] {
        let bar = get(&nodes, &format!("code.breakpoint[{line}]"));
        assert_eq!(bar.fill, Some(css(Theme::blue())));
        assert_eq!(get(&nodes, &format!("code.line[{line}]")).opacity, 1.);
    }
    assert!(find(&nodes, "code.dead[2]").is_none());
    s.player.toggle_breakpoint(2);
    let recording = runner::record_compat(&s.source, s.lang, "").unwrap();
    let session = std::sync::Arc::new(engine::Session::open(&recording).unwrap());
    s.run = RunState::Indexing;
    s.dispatch(RunEvent::Indexed(Ok(session)));
    let nodes = scene(&ctx, &mut s, &mut ed);
    assert!(find(&nodes, "code.breakpoint[7]").is_some());
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn compile_error_marks_its_line_until_the_next_visualize() {
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let ctx = Context::default();
    let mut s = AppState::new(&ctx, true);
    let mut ed = Editor::default();
    let broken = include_str!("../../../tests/fixtures/dp/compile-error.cpp");
    let visualize = |s: &mut AppState, ed: &mut Editor| {
        paint(&ctx, s, ed, vec![key(Key::Enter, true)]);
        let start = Instant::now();
        while s.run.running() && start.elapsed() < Duration::from_secs(55) {
            std::thread::sleep(Duration::from_millis(30));
            paint(&ctx, s, ed, vec![]);
        }
    };
    s.source = broken.into();
    paint(&ctx, &mut s, &mut ed, vec![]);
    visualize(&mut s, &mut ed);
    let line = match &s.run {
        RunState::CompileError(e) => e.line.unwrap() as i32,
        _ => panic!("expected a compile error, got {}", s.run.stage()),
    };
    assert_eq!(line, 10);
    let nodes = scene(&ctx, &mut s, &mut ed);
    let cross = get(&nodes, "code.marker.error");
    assert_eq!(cross.text.as_deref(), Some("\u{2716}"));
    assert_eq!(cross.color, Some(css(Theme::red())));
    let row = get(&nodes, "code.line[10]");
    assert!(centre(cross).y > row.rect[1] && centre(cross).y < row.rect[1] + row.rect[3]);
    assert_eq!(row.fill, Some(css(Theme::error_line())));
    assert_eq!(
        get(&nodes, "code.line[10].inset").fill,
        Some(css(Theme::red()))
    );
    s.source = format!("#include <climits>\n{broken}");
    visualize(&mut s, &mut ed);
    assert!(s.trace(), "{}", s.run.stage());
    let nodes = scene(&ctx, &mut s, &mut ed);
    assert!(find(&nodes, "code.marker.error").is_none());
    assert!(nodes.iter().all(|n| !n.id.ends_with(".inset")));
}
