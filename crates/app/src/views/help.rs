//! The keyboard help overlay, as the site's `HelpOverlay` and its CSS
//! (`.help-backdrop`, `.help-panel`, `.help-head`, `.help-table`): a dimmed
//! backdrop over the window, a white panel with a 2px ink border centred in
//! it, the title and a browser-default "×" button, then one table row per
//! [`SHORTCUTS`] entry with dotted rules between rows.
use crate::{
    keymap::SHORTCUTS,
    scene::{FontSpec, Line, NodeStyle, SceneRecorder},
    theme::{css_galley, css_text, dots, Theme as T},
};
use eframe::egui::*;
use layout::shell::{centred, help_keys_width, help_panel_height, help_rows, HELP_HEAD_H, HELP_W};

const Z: i32 = 50;
const TEXT: FontSpec = FontSpec::mono(12.);
const LINE_H: f32 = 18.;
const PAD: f32 = 14. + 2.;
const PAD_X: f32 = 18. + 2.;

fn er(r: layout::Rect) -> Rect {
    Rect::from_min_max(pos2(r.left, r.top), pos2(r.right, r.bottom))
}

/// Draws the overlay; true when it asks to close (its × or the backdrop).
pub fn show(ctx: &Context, rec: &mut SceneRecorder) -> bool {
    let screen = ctx.content_rect();
    let inner_w = HELP_W - 2. * PAD_X;
    let table: Vec<(String, &str)> = SHORTCUTS
        .iter()
        .map(|s| {
            let keys: Vec<_> = s.keys.iter().map(|k| k.1).collect();
            (keys.join(" / "), s.does)
        })
        .collect();
    let longest = table.iter().map(|r| r.0.chars().count()).max().unwrap_or(0);
    let keys_w = help_keys_width(longest);
    // A cell wraps inside its 10px right padding.
    let desc_wrap = inner_w - keys_w - 10.;
    let lines: Vec<usize> = table
        .iter()
        .map(|(_, desc)| {
            css_galley(ctx, desc, TEXT, 0., LINE_H, T::ink(), Some(desc_wrap))
                .rows
                .len()
                .max(1)
        })
        .collect();
    let height = help_panel_height(&help_rows(0., &lines));
    let panel = er(centred(screen.width(), screen.height(), HELP_W, height))
        .translate(screen.min.to_vec2());
    let head_top = panel.top() + PAD;
    let rows = help_rows(head_top + HELP_HEAD_H + 8., &lines);
    let mut close = false;
    Area::new(Id::new("keyboard-help"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let backdrop = ui.interact(screen, Id::new("help-backdrop"), Sense::click());
            let on_panel = ui.interact(panel, Id::new("help-panel"), Sense::click());
            let p = ui.painter();
            p.rect_filled(screen, 0., T::backdrop());
            rec.node(
                || "help.backdrop".into(),
                screen,
                NodeStyle::new().fill(T::backdrop()).z(Z),
            );
            p.rect_filled(panel, 0., T::panel());
            p.rect_stroke(
                panel.shrink(1.),
                0.,
                Stroke::new(2., T::ink()),
                StrokeKind::Middle,
            );
            rec.node(
                || "help".into(),
                panel,
                NodeStyle::new()
                    .fill(T::panel())
                    .border(Line::solid(2., T::ink()))
                    .z(Z),
            );
            let title = "KEYBOARD SHORTCUTS";
            let font = FontSpec::new(12., 500);
            let at = pos2(panel.left() + PAD_X, head_top + (HELP_HEAD_H - LINE_H) / 2.);
            let drawn = css_text(p, at, title, font, 1., LINE_H, T::ink(), None);
            rec.node(
                || "help.title".into(),
                drawn,
                NodeStyle::new().text(title, font, T::ink()).z(Z),
            );
            // `.help-close` has no rule of its own: Chrome's default button,
            // 13.33px, 1px 6px padding, 2px border.
            let x_font = FontSpec::mono(13.33);
            let glyph = css_galley(ui.ctx(), "×", x_font, 0., 15., T::button_ink(), None);
            let w = glyph.size().x + 2. * (6. + 2.);
            let button = Rect::from_min_size(
                pos2(panel.right() - PAD_X - w, head_top),
                vec2(w, HELP_HEAD_H),
            );
            let hit = ui
                .interact(button, Id::new("help-close"), Sense::click())
                .on_hover_text("Close  (Esc)")
                .on_hover_cursor(CursorIcon::PointingHand);
            let p = ui.painter();
            p.rect_filled(button, 0., T::button_face());
            p.rect_stroke(
                button.shrink(1.),
                0.,
                Stroke::new(2., T::button_ink()),
                StrokeKind::Middle,
            );
            p.galley(button.center() - glyph.size() / 2., glyph, T::button_ink());
            rec.node(
                || "help.close".into(),
                button,
                NodeStyle::new()
                    .fill(T::button_face())
                    .border(Line::solid(2., T::button_ink()))
                    .text("×", x_font, T::button_ink())
                    .z(Z),
            );
            let left = panel.left() + PAD_X;
            let last = rows.len().saturating_sub(1);
            for (i, ((keys, desc), &(top, h))) in table.iter().zip(&rows).enumerate() {
                let row = Rect::from_min_size(pos2(left, top), vec2(inner_w, h));
                rec.node(|| format!("help.row[{i}]"), row, NodeStyle::new().z(Z));
                // A collapsed border: half of it in each neighbouring row.
                let above = if i > 0 { 0.5 } else { 0. };
                let inner_top = top + above + 5.;
                let inner_h = lines[i] as f32 * LINE_H;
                let rule = if i < last {
                    dots(
                        p,
                        pos2(row.left(), row.bottom() - 0.5),
                        pos2(row.right(), row.bottom() - 0.5),
                    );
                    Line::dotted(T::ink())
                } else {
                    Line::NONE
                };
                for (part, text, x, w, n) in [
                    ("keys", keys.as_str(), left, keys_w, 1),
                    ("desc", *desc, left + keys_w, inner_w - keys_w, lines[i]),
                ] {
                    let cell = Rect::from_min_size(pos2(x, top), vec2(w, h));
                    let y = inner_top + (inner_h - n as f32 * LINE_H) / 2.;
                    let wrap = (part == "desc").then_some(desc_wrap);
                    css_text(p, pos2(x, y), text, TEXT, 0., LINE_H, T::ink(), wrap);
                    let mut style = NodeStyle::new().text(text, TEXT, T::ink()).z(Z);
                    if i < last {
                        style = style.sides(Line::NONE, Line::NONE, rule, Line::NONE);
                    }
                    rec.node(|| format!("help.row[{i}].{part}"), cell, style);
                }
            }
            close = hit.clicked() || (backdrop.clicked() && !on_panel.hovered());
        });
    close
}
