use crate::theme::Theme;
use eframe::egui::*;
pub fn show(ui: &mut Ui, output: &str, size: f32) {
    ui.label(
        RichText::new("STDOUT")
            .monospace()
            .size(11.)
            .color(Theme::SOFT),
    );
    ScrollArea::both()
        .id_salt("stdout")
        .stick_to_bottom(true)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add(
                Label::new(
                    RichText::new(output)
                        .monospace()
                        .size(size)
                        .color(Theme::INK),
                )
                .extend()
                .selectable(true),
            );
        });
}
