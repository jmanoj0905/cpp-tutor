//! The step controls under the code, as the site's `Vcr.tsx` draws them:
//! the slider (dotted track, step marks, breakpoint ticks, square thumb)
//! with "Step N of M" beside it, the dead-breakpoint notice, and the
//! button row. Geometry is `layout::vcr`.
use crate::{
    keymap::Action,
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

/// `.vcr button`: white with a dotted border and 13px ink text; ink with
/// white text under the pointer; 35% opacity when disabled. Labels that do
/// not fit break at their space, one line box (17px) each.
fn button(
    ui: &mut Ui,
    s: &mut AppState,
    id: &'static str,
    b: vcr::Button,
    label: &str,
    enabled: bool,
) -> bool {
    let r = rect(b.rect);
    let response = ui.interact(r, Id::new(id), Sense::click());
    let response = if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response.on_hover_cursor(CursorIcon::NotAllowed)
    };
    let hot = enabled && response.hovered();
    let alpha = if enabled { 1. } else { 0.35 };
    let (fill, ink) = if hot {
        (T::INK, T::WHITE)
    } else {
        (T::PANEL, T::INK)
    };
    let p = ui.painter();
    p.rect_filled(r, 0., fill.gamma_multiply(alpha));
    dotted_in(p, r, T::INK.gamma_multiply(alpha));
    let font = FontSpec::mono(13.);
    let parts: Vec<&str> = if b.lines > 1 {
        label.splitn(2, ' ').collect()
    } else {
        vec![label]
    };
    for (i, part) in parts.iter().enumerate() {
        let w = part.chars().count() as f32 * 13. * 0.6;
        let at = pos2(r.center().x - w / 2., r.top() + 6. + 17. * i as f32);
        css_text(p, at, part, font, 0., 17., ink.gamma_multiply(alpha), None);
    }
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
    let clear = !s.player.breakpoints.is_empty();
    let v = vcr::layout(
        r.left(),
        r.top(),
        r.width(),
        &counter,
        message.as_deref(),
        clear,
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
        p.rect_filled(t, 0., T::RED);
        s.scene.node(
            || format!("vcr.tick[{i}]"),
            t,
            NodeStyle::new().fill(T::RED),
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

    let last = n.saturating_sub(1);
    let ids = ["vcr.first", "vcr.prev", "vcr.next", "vcr.last", "vcr.clear"];
    let actions = [
        Some(Action::First),
        Some(Action::Prev),
        Some(Action::Next),
        Some(Action::Last),
        None,
    ];
    for (i, b) in v.buttons.iter().enumerate() {
        let enabled = match i {
            0 | 1 => index > 0,
            // While recording there can be more: Next waits for a breakpoint
            // and Last follows the newest step.
            2 => index < last || s.player.live() && clear,
            3 => index < last || s.player.live(),
            _ => true,
        };
        if button(ui, s, ids[i], *b, vcr::LABELS[i], enabled) {
            match actions[i] {
                Some(a) => s.act(a),
                None => s.player.clear(),
            }
        }
    }
}
