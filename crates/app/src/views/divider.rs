use crate::{
    settings::split,
    state::AppState,
    theme::{dots, Theme},
};
use eframe::egui::*;
pub fn show(ui: &mut Ui, r: Rect, s: &mut AppState) -> (Rect, Rect) {
    let x = r.left() + r.width() * s.settings.split;
    let grip = Rect::from_center_size(pos2(x, r.center().y), vec2(8., r.height()));
    let response = ui
        .interact(grip, Id::new("divider"), Sense::drag())
        .on_hover_cursor(CursorIcon::ResizeHorizontal);
    if response.dragged() {
        if let Some(p) = response.interact_pointer_pos() {
            s.settings.split = split((p.x - r.left()) / r.width())
        }
    }
    if response.drag_stopped() {
        s.persist()
    }
    if response.hovered() || response.dragged() {
        ui.painter()
            .vline(x, r.y_range(), Stroke::new(2., Theme::BLUE));
    } else {
        dots(ui.painter(), pos2(x, r.top()), pos2(x, r.bottom()))
    }
    (
        Rect::from_min_max(r.min, pos2(x - 4., r.bottom())),
        Rect::from_min_max(pos2(x + 4., r.top()), r.max),
    )
}
