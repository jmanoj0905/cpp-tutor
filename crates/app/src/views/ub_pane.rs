use crate::{
    scene::{FontSpec, NodeStyle, SceneRecorder},
    theme::Theme as T,
};
use eframe::egui::*;
pub fn show(ui: &mut Ui, error: &str, rec: &mut SceneRecorder) {
    ui.painter().rect_filled(ui.max_rect(), 0., T::ERROR);
    rec.node(
        || "ub".into(),
        ui.max_rect(),
        NodeStyle::new().fill(T::ERROR),
    );
    let body = FontSpec::ui_body(ui);
    let mono = FontSpec::ui_mono(ui);
    let button = FontSpec::body(ui.style().text_styles[&TextStyle::Button].size);
    ScrollArea::vertical().id_salt("ub").show(ui, |ui| {
        let viewport = rec.clip(ui.clip_rect());
        let mut part = |id: &'static str, r: Response, text: &str, font, color| {
            rec.node(
                || id.into(),
                r.rect,
                NodeStyle::new().text(text, font, color),
            )
        };
        if let Some(d) = engine::ub::diagnose(error) {
            let r = ui.label(RichText::new(&d.title).strong().color(T::RED));
            part("ub.title", r, &d.title, body, T::RED);
            let r = ui.monospace(&d.detail);
            part("ub.detail", r, &d.detail, mono, T::INK);
            let r = ui.label(&d.meaning);
            part("ub.meaning", r, &d.meaning, body, T::INK);
            let r = ui.label(&d.why);
            part("ub.why", r, &d.why, body, T::INK);
            let title = "Recorder message";
            let c = ui.collapsing(title, |ui| ui.monospace(error));
            part("ub.recorder", c.header_response, title, button, T::INK);
            if let Some(r) = c.body_returned {
                part("ub.message", r, error, mono, T::INK);
            }
        } else {
            let r = ui.label(RichText::new(error).monospace().color(T::RED));
            part("ub.title", r, error, mono, T::RED);
        }
        rec.clip(viewport);
    });
}
