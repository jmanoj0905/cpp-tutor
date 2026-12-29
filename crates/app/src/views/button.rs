//! The app's buttons: white with a dotted border and ink text, or in ink with
//! white text for the one to press; the other way round under the pointer.
use crate::{
    scene::{FontSpec, Line, NodeStyle, SceneRecorder},
    theme::{css_text, dotted_in, is_dark, Theme as T},
};
use eframe::egui::*;

/// The height of a button's line of text.
const LINE: f32 = 17.;

#[derive(Clone, Copy)]
pub struct Look {
    pub solid: bool,
    pub enabled: bool,
}
impl Look {
    pub const PLAIN: Look = Look {
        solid: false,
        enabled: true,
    };
    pub const SOLID: Look = Look {
        solid: true,
        enabled: true,
    };
    pub const fn enabled(self, enabled: bool) -> Look {
        Look { enabled, ..self }
    }
}

/// Draws a button at `r`, records it as `id`, and tells whether it was
/// clicked. `tip` says what it does; when it is disabled, why.
pub fn show(
    ui: &mut Ui,
    rec: &mut SceneRecorder,
    id: &'static str,
    r: Rect,
    label: &str,
    tip: &str,
    look: Look,
) -> bool {
    let response = ui
        .interact(r, Id::new(id), Sense::click())
        .on_hover_cursor(if look.enabled {
            CursorIcon::PointingHand
        } else {
            CursorIcon::NotAllowed
        })
        .on_hover_text(tip);
    let hot = look.enabled && response.hovered();
    let alpha = if look.enabled { 1. } else { 0.35 };
    // A faded solid button hides its own label in dark: it goes hollow there.
    let hollow = !look.enabled && is_dark();
    let (fill, ink) = if hot != look.solid && !hollow {
        (T::ink(), T::on_ink())
    } else {
        (T::panel(), T::ink())
    };
    let p = ui.painter();
    p.rect_filled(r, 0., fill.gamma_multiply(alpha));
    dotted_in(p, r, T::ink().gamma_multiply(alpha));
    let font = FontSpec::mono(13.);
    let w = label.chars().count() as f32 * 13. * 0.6;
    let at = r.center() - vec2(w, LINE) / 2.;
    css_text(
        p,
        at,
        label,
        font,
        0.,
        LINE,
        ink.gamma_multiply(alpha),
        None,
    );
    let mut style = NodeStyle::new()
        .fill(fill)
        .border(Line::dotted(T::ink()))
        .text(label, font, ink);
    style.opacity = alpha;
    rec.node(|| id.into(), r, style);
    look.enabled && response.clicked()
}
