use crate::theme::Theme;
use eframe::egui::*;
pub fn height(fraction: Option<f32>, available: f32, diagnostics: f32) -> f32 {
    // Leave room for diagnostics, the view switcher and the visualizer
    // even after shrinking a window with a manually enlarged stdout pane.
    // Top and bottom spacing, view tabs, body insets and at least 85 px
    // of visible content, even with both a limit label and an error.
    let reserved = (18. + 39. + 18. + 85. + diagnostics).max(260.);
    fraction
        .map_or(69., |v| available * v)
        .clamp(44., (available - reserved).min(available * 0.60).max(44.))
}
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
