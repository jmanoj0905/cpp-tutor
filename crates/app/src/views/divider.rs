//! The workspace split, as the site's `.workspace`: the left column (whose
//! dotted right border is the line you see), the 6px `.divider` that drags
//! the split between 20 % and 80 % and resets it on a double click, then the
//! right column. The site gives the divider no look of its own, hovered or
//! dragged; only the pointer changes.
use crate::{scene::NodeStyle, state::AppState, theme::dots};
use eframe::egui::*;
use layout::shell::{columns, split_from_pointer};
/// Draws the split in `r`; returns the left column (inside its border) and
/// the right column.
pub fn show(ui: &mut Ui, r: Rect, s: &mut AppState) -> (Rect, Rect) {
    let c = columns(r.left(), r.width(), s.settings.split);
    let grip = Rect::from_min_max(pos2(c.divider, r.top()), pos2(c.right, r.bottom()));
    let response = ui
        .interact(grip, Id::new("divider"), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::ResizeHorizontal);
    if response.double_clicked() {
        s.settings.split = 0.5;
        s.persist()
    } else if response.dragged() {
        if let Some(p) = response.interact_pointer_pos() {
            s.settings.split = split_from_pointer(p.x, r.left(), r.width(), 0.2, 0.8)
        }
    }
    if response.drag_stopped() {
        s.persist()
    }
    // `.left-col { border-right: var(--border-dotted) }`: its last pixel.
    dots(
        ui.painter(),
        pos2(c.left - 1., r.top()),
        pos2(c.left - 1., r.bottom()),
    );
    s.scene.node(|| "divider".into(), grip, NodeStyle::new());
    (
        Rect::from_min_max(r.min, pos2(c.left - 1., r.bottom())),
        Rect::from_min_max(pos2(c.right, r.top()), r.max),
    )
}
