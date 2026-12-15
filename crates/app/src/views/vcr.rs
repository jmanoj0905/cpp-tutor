use crate::{
    keymap::Action,
    scene::{self, glyph_span, FontSpec, Line, NodeStyle},
    state::AppState,
    theme::{dots, Theme as T},
};
use eframe::egui::*;
pub fn height(s: &AppState) -> f32 {
    if s.player.breakpoints.is_empty() {
        92.
    } else {
        126.
    }
}
pub fn show(ui: &mut Ui, s: &mut AppState) {
    let r = ui.max_rect();
    let p = ui.painter().clone();
    let n = s.player.len;
    dots(&p, r.left_top(), r.right_top());
    s.scene.node(
        || "vcr".into(),
        r,
        NodeStyle::new().sides(Line::dotted(T::INK), Line::NONE, Line::NONE, Line::NONE),
    );
    let track = Rect::from_min_max(r.min + vec2(14., 7.), pos2(r.right() - 14., r.top() + 26.));
    let drag = ui
        .interact(track, Id::new("scrub"), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::PointingHand);
    if let Some(at) = drag.interact_pointer_pos() {
        s.player.goto(
            (remap_clamp(at.x, track.x_range(), 0.0..=1.) * n.saturating_sub(1) as f32).round()
                as usize,
        )
    }
    dots(&p, track.left_center(), track.right_center());
    // The track; its dotted line runs through the middle.
    s.scene
        .node(|| "vcr.slider".into(), track, NodeStyle::new());
    if (2..=60).contains(&n) {
        for i in 0..n {
            let x = track.left() + track.width() * i as f32 / (n - 1) as f32;
            s.scene.node(
                || format!("vcr.mark[{i}]"),
                Rect::from_min_max(
                    pos2(x - 0.5, track.center().y - 2.),
                    pos2(x + 0.5, track.center().y + 2.),
                ),
                NodeStyle::new().fill(T::INK_SOFT),
            );
            p.vline(
                x,
                track.center().y - 2. ..=track.center().y + 2.,
                Stroke::new(1., T::INK_SOFT),
            );
        }
    }
    if !s.player.breakpoints.is_empty() {
        let clear = Rect::from_min_size(pos2(r.left() + 8., r.top() + 94.), vec2(66., 24.));
        let dead = s.player.dead_breakpoint_lines();
        let message = if dead.is_empty() {
            format!("{} marked", s.player.breakpoints.len())
        } else {
            format!(
                "Unreached {}",
                dead.iter()
                    .map(i32::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        let notice = Rect::from_min_max(clear.right_top() + vec2(7., 0.), r.max);
        let color = if dead.is_empty() { T::INK_SOFT } else { T::RED };
        let at = crate::theme::text(
            &ui.painter_at(notice),
            notice.left_center(),
            &message,
            11.,
            color,
        );
        let viewport = s.scene.clip(notice);
        s.scene.node(
            || "vcr.notice".into(),
            at,
            NodeStyle::new().text(&message, FontSpec::mono(11.), color),
        );
        s.scene.clip(viewport);
        ui.interact(notice, Id::new("breakpoint-status"), Sense::hover())
            .on_hover_text(message);
        if scene::button(
            ui,
            &mut s.scene,
            || "vcr.clear".into(),
            clear,
            "Clear",
            None,
        ) {
            s.player.clear();
        }
    }
    for &i in s.player.hits() {
        let x = track.left() + track.width() * i as f32 / (n - 1).max(1) as f32;
        s.scene.node(
            || format!("vcr.tick[{i}]"),
            Rect::from_min_max(
                pos2(x - 0.5, track.center().y - 4.),
                pos2(x + 0.5, track.center().y + 4.),
            ),
            NodeStyle::new().fill(T::RED),
        );
        p.vline(
            x,
            track.center().y - 4. ..=track.center().y + 4.,
            Stroke::new(1., T::RED),
        );
    }
    let x = track.left() + track.width() * s.player.index as f32 / (n - 1).max(1) as f32;
    let thumb = Rect::from_center_size(pos2(x, track.center().y), Vec2::splat(11.));
    p.rect_filled(thumb, 0., T::INK);
    s.scene
        .node(|| "vcr.thumb".into(), thumb, NodeStyle::new().fill(T::INK));
    let compact = r.width() < 345.;
    let w = ((r.width() - 24.) / 4.).min(79.);
    let x = r.center().x - 2. * w - 6.;
    for (i, (label, short, action, id)) in [
        ("<< First", "<<", Action::First, "vcr.first"),
        ("< Prev", "<", Action::Prev, "vcr.prev"),
        ("Next >", ">", Action::Next, "vcr.next"),
        ("Last >>", ">>", Action::Last, "vcr.last"),
    ]
    .into_iter()
    .enumerate()
    {
        if scene::button(
            ui,
            &mut s.scene,
            || id.into(),
            Rect::from_min_size(pos2(x + i as f32 * (w + 4.), r.top() + 32.), vec2(w, 29.)),
            if compact { short } else { label },
            None,
        ) {
            s.act(action)
        }
    }
    let label = if compact {
        format!("{} / {}", s.player.index + 1, n)
    } else {
        format!(
            "Step {} of {n}    ·    {:.2} s",
            s.player.index + 1,
            s.elapsed.at(std::time::Instant::now()).as_secs_f32()
        )
    };
    // `Painter::text`, unrolled to keep the galley for the scene.
    let galley = p.layout_no_wrap(label, FontId::monospace(12.), T::INK_SOFT);
    let at = Align2::CENTER_CENTER.anchor_size(pos2(r.center().x, r.top() + 77.), galley.size());
    if s.scene.recording() {
        // One drawn text, recorded as the site's two: the step counter and,
        // after the `·`, the elapsed time.
        let text = galley.text();
        let (counter, elapsed) = match text.split_once('·') {
            Some((a, b)) => (a.trim_end(), Some(b.trim_start())),
            None => (text, None),
        };
        let font = FontSpec::mono(12.);
        let n = counter.chars().count();
        s.scene.node(
            || "vcr.counter".into(),
            glyph_span(at.min, &galley, 0..n),
            NodeStyle::new().text(counter, font, T::INK_SOFT),
        );
        if let Some(elapsed) = elapsed {
            let total = text.chars().count();
            let start = total - elapsed.chars().count();
            s.scene.node(
                || "vcr.elapsed".into(),
                glyph_span(at.min, &galley, start..total),
                NodeStyle::new().text(elapsed, font, T::INK_SOFT),
            );
        }
    }
    p.galley(at.min, galley, T::INK_SOFT);
}
