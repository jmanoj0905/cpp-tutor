use crate::{
    keymap::Action,
    state::AppState,
    theme::{button, dots, Theme as T},
};
use eframe::egui::*;
pub fn show(ui: &mut Ui, s: &mut AppState) {
    let r = ui.max_rect();
    let p = ui.painter().clone();
    let n = s.player.len;
    dots(&p, r.left_top(), r.right_top());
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
    for &i in s.player.hits() {
        let x = track.left() + track.width() * i as f32 / (n - 1).max(1) as f32;
        p.vline(
            x,
            track.center().y - 4. ..=track.center().y + 4.,
            Stroke::new(1., T::RED),
        );
    }
    let x = track.left() + track.width() * s.player.index as f32 / (n - 1).max(1) as f32;
    p.rect_filled(
        Rect::from_center_size(pos2(x, track.center().y), Vec2::splat(11.)),
        0.,
        T::INK,
    );
    let compact = r.width() < 345.;
    let w = ((r.width() - 24.) / 4.).min(79.);
    let x = r.center().x - 2. * w - 6.;
    for (i, (label, short, action)) in [
        ("<< First", "<<", Action::First),
        ("< Prev", "<", Action::Prev),
        ("Next >", ">", Action::Next),
        ("Last >>", ">>", Action::Last),
    ]
    .into_iter()
    .enumerate()
    {
        if button(
            ui,
            Rect::from_min_size(pos2(x + i as f32 * (w + 4.), r.top() + 32.), vec2(w, 29.)),
            if compact { short } else { label },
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
    p.text(
        pos2(r.center().x, r.top() + 77.),
        Align2::CENTER_CENTER,
        label,
        FontId::monospace(12.),
        T::SOFT,
    );
}
