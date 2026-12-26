//! The step controls under the code: the slider (dotted track, step marks,
//! breakpoint ticks, square thumb) with "Step N of M" beside it, the notice
//! about breakpoints never reached, the step buttons, and the breakpoint
//! buttons while there are breakpoints. Geometry is `layout::vcr`.
use crate::{
    keymap::tip,
    scene::{FontSpec, Line, NodeStyle},
    state::AppState,
    theme::{css_text, dots, dotted_in, Theme as T},
};
use eframe::egui::*;
use layout::vcr;

fn rect(r: layout::Rect) -> Rect {
    Rect::from_min_max(pos2(r.left, r.top), pos2(r.right, r.bottom))
}

fn notice(s: &AppState) -> Option<String> {
    vcr::notice_text(&s.player.dead_breakpoint_lines())
}

/// The bar's height in a column `width` wide.
pub fn height(s: &AppState, width: f32) -> f32 {
    vcr::height(
        width,
        notice(s).as_deref(),
        !s.player.breakpoints.is_empty(),
    )
}

/// White with a dotted border and 13px ink text, `solid` in ink with white
/// text; the other way round under the pointer; faint when disabled.
fn button(
    ui: &mut Ui,
    s: &mut AppState,
    id: &'static str,
    r: Rect,
    label: &str,
    tip: &str,
    (solid, enabled): (bool, bool),
) -> bool {
    let response = ui
        .interact(r, Id::new(id), Sense::click())
        .on_hover_cursor(if enabled {
            CursorIcon::PointingHand
        } else {
            CursorIcon::NotAllowed
        })
        .on_hover_text(tip);
    let hot = enabled && response.hovered();
    let alpha = if enabled { 1. } else { 0.35 };
    let (fill, ink) = if hot != solid {
        (T::INK, T::WHITE)
    } else {
        (T::PANEL, T::INK)
    };
    let p = ui.painter();
    p.rect_filled(r, 0., fill.gamma_multiply(alpha));
    dotted_in(p, r, T::INK.gamma_multiply(alpha));
    let font = FontSpec::mono(13.);
    let w = label.chars().count() as f32 * 13. * 0.6;
    let at = pos2(r.center().x - w / 2., r.top() + 6.);
    css_text(p, at, label, font, 0., 17., ink.gamma_multiply(alpha), None);
    let mut style = NodeStyle::new()
        .fill(fill)
        .border(Line::dotted(T::INK))
        .text(label, font, ink);
    style.opacity = alpha;
    s.scene.node(|| id.into(), r, style);
    enabled && response.clicked()
}

pub fn show(ui: &mut Ui, s: &mut AppState) {
    let r = ui.max_rect();
    let p = ui.painter().clone();
    let n = s.player.len;
    let index = s.player.index;
    dots(&p, r.left_top(), r.right_top());
    s.scene.node(
        || "vcr".into(),
        r,
        NodeStyle::new().sides(Line::dotted(T::INK), Line::NONE, Line::NONE, Line::NONE),
    );
    let counter = vcr::counter_text(index, n);
    let message = notice(s);
    let breakpoints = !s.player.breakpoints.is_empty();
    let v = vcr::layout(
        r.left(),
        r.top(),
        r.width(),
        &counter,
        message.as_deref(),
        breakpoints,
    );

    // The range input: a dotted track through its middle; pressing or
    // dragging anywhere on it scrubs.
    let slider = rect(v.slider);
    let drag = ui
        .interact(slider, Id::new("scrub"), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::PointingHand);
    if let Some(at) = drag.interact_pointer_pos() {
        s.player.goto(vcr::step_at(at.x, n, v.slider))
    }
    let mid = slider.center().y.floor();
    dots(&p, pos2(slider.left(), mid), pos2(slider.right(), mid));
    s.scene
        .node(|| "vcr.slider".into(), slider, NodeStyle::new());
    for (i, _) in vcr::marks(n, v.slider.left, slider.width())
        .iter()
        .enumerate()
    {
        let m = rect(vcr::mark(i, n, v.slider));
        p.rect_filled(m, 0., T::INK_SOFT);
        s.scene.node(
            || format!("vcr.mark[{i}]"),
            m,
            NodeStyle::new().fill(T::INK_SOFT),
        );
    }
    // One tick a pixel at most: a breakpoint in a loop can be hit at every
    // other step of 200,000.
    let hits = s.player.hits();
    let dense = hits.len() > slider.width() as usize;
    let mut next = 0;
    while let Some(&i) = hits.get(next) {
        next = if dense {
            let x = vcr::mark_x(i, n, slider.left(), slider.width()) + 1.;
            let far = vcr::step_at(x, n, v.slider).max(i + 1);
            hits.partition_point(|&h| h < far)
        } else {
            next + 1
        };
        let t = rect(vcr::tick_on(i, n, v.slider));
        p.rect_filled(t, 0., T::BLUE);
        s.scene.node(
            || format!("vcr.tick[{i}]"),
            t,
            NodeStyle::new().fill(T::BLUE),
        );
    }
    // The thumb is the input's own pseudo-element on the site, so the web
    // scene has no node for it; `vcr.slider` stands for the whole input.
    p.rect_filled(rect(vcr::thumb(index, n, v.slider)), 0., T::INK);

    let font = FontSpec::mono(12.);
    let at = rect(v.counter);
    css_text(&p, at.min, &counter, font, 0., 18., T::INK_SOFT, None);
    // The site shows the recording time only on the Visualize button while
    // it runs; here it stays one hover away.
    let took = s.elapsed.at(std::time::Instant::now()).as_secs_f32();
    ui.interact(at, Id::new("vcr-counter"), Sense::hover())
        .on_hover_text(format!("Recorded in {took:.2} s"));
    s.scene.node(
        || "vcr.counter".into(),
        at,
        NodeStyle::new().text(&counter, font, T::INK_SOFT),
    );

    // `.bp-dead-notice`: ink on the notice yellow, padding 4px 8px.
    if let (Some(message), Some(box_)) = (&message, v.notice) {
        let b = rect(box_);
        p.rect_filled(b, 0., T::NOTICE);
        css_text(
            &p,
            b.min + vec2(8., 4.),
            message,
            font,
            0.,
            18.,
            T::INK,
            Some(b.width() - 16.),
        );
        s.scene.node(
            || "vcr.notice".into(),
            b,
            NodeStyle::new().fill(T::NOTICE).text(message, font, T::INK),
        );
    }

    // While recording there can be more: Last follows the newest step, and
    // the others wait for what they look for.
    let more = index + 1 < n;
    let ahead = more || s.player.live();
    let (hit_before, hit_after) = s.player.hits_around();
    let buttons = [
        ("first", "vcr.first", "First step", index > 0),
        ("prev", "vcr.prev", "One step back", index > 0),
        ("next", "vcr.next", "One step", more),
        (
            "over",
            "vcr.over",
            "Step over: run the calls this step makes",
            ahead,
        ),
        (
            "out",
            "vcr.out",
            "Step out: run until this call returns",
            ahead,
        ),
        ("last", "vcr.last", "Last step", ahead),
        (
            "prev-hit",
            "vcr.prev-hit",
            "Back to the breakpoint before",
            hit_before,
        ),
        (
            "next-hit",
            "vcr.next-hit",
            "Run to the next breakpoint",
            hit_after || s.player.live(),
        ),
        ("clear-bp", "vcr.clear", "Remove all breakpoints", true),
    ];
    let labels = vcr::STEPS.iter().chain(&vcr::BREAKPOINTS);
    for (((id, node, what, enabled), label), r) in buttons.into_iter().zip(labels).zip(&v.buttons) {
        let what = match id {
            "prev-hit" if !enabled => "No breakpoint is reached before this step",
            "next-hit" if !enabled => "No breakpoint is reached after this step",
            _ => what,
        };
        let look = (id == "next", enabled);
        if button(ui, s, node, rect(*r), label, &tip(what, id), look) {
            s.menu(id)
        }
    }
}
