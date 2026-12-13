use crate::theme::Theme as T;
use eframe::egui::*;
pub fn show(ui: &mut Ui, error: &str) {
    ui.painter().rect_filled(ui.max_rect(), 0., T::ERROR);
    ScrollArea::vertical().id_salt("ub").show(ui, |ui| {
        if let Some(d) = engine::ub::diagnose(error) {
            ui.label(RichText::new(d.title).strong().color(T::RED));
            ui.monospace(d.detail);
            ui.label(d.meaning);
            ui.label(d.why);
            ui.collapsing("Recorder message", |ui| {
                ui.monospace(error);
            });
        } else {
            ui.label(RichText::new(error).monospace().color(T::RED));
        }
    });
}
