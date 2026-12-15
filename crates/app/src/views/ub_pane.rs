use crate::{
    scene::{FontSpec, NodeStyle, SceneRecorder},
    theme::Theme as T,
};
use eframe::egui::*;
pub fn show(ui: &mut Ui, error: &str, rec: &mut SceneRecorder) {
    ui.painter().rect_filled(ui.max_rect(), 0., T::PANEL);
    rec.node(
        || "ub".into(),
        ui.max_rect(),
        NodeStyle::new().fill(T::PANEL),
    );
    let body = FontSpec::ui_body(ui);
    let mono = FontSpec::ui_mono(ui);
    let button = FontSpec::body(ui.style().text_styles[&TextStyle::Button].size);
    ScrollArea::vertical().id_salt("ub").show(ui, |ui| {
        let viewport = rec.clip(ui.clip_rect());
        // Labels consume the diagnosis Strings; copies only while recording.
        let on = rec.recording();
        let keep = |s: String| {
            let kept = on.then(|| s.clone());
            (s, kept)
        };
        let mut part = |id: &'static str, r: Response, text: Option<&str>, font, color| {
            rec.node(
                || id.into(),
                r.rect,
                NodeStyle::new().text(text.unwrap_or(""), font, color),
            )
        };
        if let Some(d) = engine::ub::diagnose(error) {
            let (title, kept) = keep(d.title);
            let r = ui.label(RichText::new(title).strong().color(T::RED));
            part("ub.title", r, kept.as_deref(), body, T::RED);
            let (detail, kept) = keep(d.detail);
            let r = ui.monospace(detail);
            part("ub.detail", r, kept.as_deref(), mono, T::INK);
            let (meaning, kept) = keep(d.meaning);
            let r = ui.label(meaning);
            part("ub.meaning", r, kept.as_deref(), body, T::INK);
            let (why, kept) = keep(d.why);
            let r = ui.label(why);
            part("ub.why", r, kept.as_deref(), body, T::INK);
            let title = "Recorder message";
            let c = ui.collapsing(title, |ui| ui.monospace(error));
            part(
                "ub.recorder",
                c.header_response,
                Some(title),
                button,
                T::INK,
            );
            if let Some(r) = c.body_returned {
                part("ub.message", r, Some(error), mono, T::INK);
            }
        } else {
            let r = ui.label(RichText::new(error).monospace().color(T::RED));
            part("ub.title", r, Some(error), mono, T::RED);
        }
        rec.clip(viewport);
    });
}
