use crate::{commands::commands, keymap::Action, state::AppState, theme::Theme as T};
use eframe::egui::*;
pub fn show(ctx: &Context, s: &mut AppState) {
    let trace = s.trace();
    let palette = s.palette.as_mut().unwrap();
    let mut chosen = None;
    let modal = Modal::new(Id::new("commands")).show(ctx, |ui| {
        ui.set_width(478.);
        let (up, down, enter) = ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::Enter),
            )
        });
        let input = ui.add(
            TextEdit::singleline(&mut palette.query)
                .font(TextStyle::Monospace)
                .desired_width(f32::INFINITY)
                .hint_text(if trace {
                    "Search commands or type a step number"
                } else {
                    "Search commands and settings"
                }),
        );
        if palette.focus {
            input.request_focus();
            palette.focus = false
        }
        if input.changed() {
            palette.selection = 0
        }
        let choices = commands(trace, &s.settings, &palette.query);
        let n = choices.len();
        if n == 0 {
            ui.label("No matching commands");
            return;
        }
        if down {
            palette.selection = (palette.selection + 1) % n
        }
        if up {
            palette.selection = (palette.selection + n - 1) % n
        }
        palette.selection = palette.selection.min(n - 1);
        ScrollArea::vertical()
            .max_height((ctx.content_rect().height() - 120.).min(445.))
            .show(ui, |ui| {
                for (i, c) in choices.iter().enumerate() {
                    let (r, hit) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 27.), Sense::click());
                    let selected = palette.selection == i;
                    if selected || hit.hovered() {
                        ui.painter()
                            .rect_filled(r, 0., if selected { T::PALE } else { T::LINE });
                    }
                    if selected && (up || down || input.changed()) {
                        hit.scroll_to_me(None)
                    }
                    let group = if palette.query.is_empty()
                        && s.settings.recent.iter().any(|id| id == c.id)
                    {
                        "Recent"
                    } else {
                        c.group
                    };
                    ui.painter().text(
                        r.left_center() + vec2(6., 0.),
                        Align2::LEFT_CENTER,
                        group,
                        FontId::monospace(11.),
                        T::SOFT,
                    );
                    ui.painter().text(
                        r.left_center() + vec2(87., 0.),
                        Align2::LEFT_CENTER,
                        &c.title,
                        FontId::monospace(13.),
                        T::INK,
                    );
                    ui.painter().text(
                        r.right_center() - vec2(8., 0.),
                        Align2::RIGHT_CENTER,
                        c.hint,
                        FontId::monospace(12.),
                        T::BLUE,
                    );
                    if hit.clicked() || (selected && enter) {
                        chosen = Some((c.id, c.jump))
                    }
                }
            });
    });
    if let Some((id, jump)) = chosen {
        s.command(id, jump)
    } else if modal.should_close() {
        s.act(Action::ClosePalette)
    }
}
