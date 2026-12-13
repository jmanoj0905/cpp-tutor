use crate::{keymap::SHORTCUT_TABLE, theme::Theme as T};
use eframe::egui::*;
pub fn show(ctx: &Context) -> bool {
    let response = Modal::new(Id::new("keyboard-help")).show(ctx, |ui| {
        ui.set_width(460.);
        ui.horizontal(|ui| {
            ui.strong("KEYBOARD SHORTCUTS");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    ui.close()
                }
            });
        });
        ui.add_space(10.);
        Grid::new("shortcuts")
            .spacing(vec2(16., 11.))
            .show(ui, |ui| {
                for &(keys, action) in SHORTCUT_TABLE {
                    ui.label(RichText::new(keys).monospace().color(T::BLUE));
                    ui.label(action);
                    ui.end_row();
                }
            });
    });
    response.should_close()
}
