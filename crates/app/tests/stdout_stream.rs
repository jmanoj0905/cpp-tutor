//! The stdout pane on outputs far too big to lay out whole.
use cpp_tutor_app::{output_rows::OutputRows, scene::SceneRecorder, theme, views::stdout_pane};
use eframe::egui::*;
use std::time::{Duration, Instant};

const PANE: Vec2 = vec2(600., 300.);

/// Draws the pane; returns the text on screen and how long it took.
fn draw(
    ctx: &Context,
    output: &str,
    rows: &mut OutputRows,
    events: Vec<Event>,
) -> (String, Duration) {
    let mut texts = Vec::new();
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, PANE)),
        events,
        ..Default::default()
    };
    let t = Instant::now();
    let out = ctx.run(input, |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            stdout_pane::content_height(ui.ctx(), &output, 12., PANE.x, rows);
            stdout_pane::show(ui, &output, 12., rows, &mut SceneRecorder::off());
        });
    });
    let took = t.elapsed();
    for s in &out.shapes {
        if let Shape::Text(t) = &s.shape {
            texts.push(t.galley.text().to_owned());
        }
    }
    (texts.join("|"), took)
}

fn context() -> Context {
    let ctx = Context::default();
    ctx.set_fonts(theme::fonts());
    ctx
}

#[test]
fn a_million_lines_draw_only_the_ones_in_view() {
    let ctx = context();
    let output: String = (0..1_000_000).map(|i| format!("line {i}\n")).collect();
    let mut rows = OutputRows::default();
    // The first frame indexes; the pane opens at the bottom.
    for _ in 0..3 {
        draw(&ctx, &output, &mut rows, vec![]);
    }
    let (text, _) = draw(&ctx, &output, &mut rows, vec![]);
    assert!(text.contains("line 999999"), "{text}");
    assert!(!text.contains("line 999900"), "{text}");
    assert!(text.len() < 2000, "{} bytes shaped", text.len());
    let best = (0..5)
        .map(|_| draw(&ctx, &output, &mut rows, vec![]).1)
        .min()
        .unwrap();
    assert!(best < Duration::from_millis(8), "{best:?}");
    // Wheel up: earlier lines, still in order.
    let at = Event::PointerMoved(pos2(300., 200.));
    let wheel = Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0., 5000.),
        modifiers: Modifiers::NONE,
    };
    draw(&ctx, &output, &mut rows, vec![at, wheel]);
    let mut text = String::new();
    for _ in 0..40 {
        text = draw(&ctx, &output, &mut rows, vec![]).0;
    }
    assert!(!text.contains("line 999999"), "{text}");
    // A step back to shorter output shows its end, not blank space.
    let end = output.find("line 500000\n").unwrap();
    for _ in 0..3 {
        text = draw(&ctx, &output[..end], &mut rows, vec![]).0;
    }
    assert!(text.contains("line 4999"), "{text}");
    assert!(!text.contains("line 500000"), "{text}");
}

#[test]
fn one_endless_line_wraps_without_being_shaped_whole() {
    let ctx = context();
    let output = "0123456789".repeat(200_000);
    let mut rows = OutputRows::default();
    let mut text = String::new();
    for _ in 0..3 {
        text = draw(&ctx, &output, &mut rows, vec![]).0;
    }
    assert!(text.len() < 4000, "{} bytes shaped", text.len());
    assert!(text.lines().count() > 5, "wrapped");
    assert!(text.trim_end().ends_with('9'), "the end is in view");
}
