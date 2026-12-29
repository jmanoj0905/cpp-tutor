//! The command palette. The site defines one (`palette/CommandPalette.tsx`,
//! `commands.ts`) but never mounts it and gives it no CSS, so this is
//! desktop-only (ruling R19): it keeps the site's behaviour and order and
//! borrows the look of the site's other overlay, the help panel (dimmed
//! backdrop, white panel with a 2px ink border, 12px text, dotted rules).
//!
//! One row is highlighted, the selection (ruling R24: hover is selection,
//! as on the site): ↑/↓ move it, and moving the pointer onto a row moves it
//! there, as the site's `onMouseEnter` does. A resting pointer never
//! selects: rows that open, scroll or refilter under it stay unselected, so
//! opening and typing leave the selection on the first row.
use crate::{
    commands::palette_commands,
    keymap::Action,
    scene::{FontSpec, Line, NodeStyle},
    state::AppState,
    theme::{css_text, dots, dotted, Theme as T},
};
use eframe::egui::*;

const W: f32 = 560.;
const PAD: f32 = 14. + 2.;
const PAD_X: f32 = 18. + 2.;
const ROW_H: f32 = 26.;
const LINE_H: f32 = 18.;
const TEXT: FontSpec = FontSpec::mono(12.);
const Z: i32 = 60;

pub fn show(ctx: &Context, s: &mut AppState) {
    let trace = s.trace();
    let screen = ctx.content_rect();
    let palette = s.palette.as_mut().unwrap();
    let (up, down, enter) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::ArrowDown),
            i.consume_key(Modifiers::NONE, Key::Enter),
        )
    });
    let choices = palette_commands(
        trace,
        s.panels.found.graph,
        &s.settings,
        s.lang,
        &palette.query,
    );
    let n = choices.len();
    let grouped = palette.query.trim().is_empty();
    // Visible lines: a header before each group on an empty query.
    let mut lines: Vec<(Option<usize>, &str)> = vec![];
    for (i, c) in choices.iter().enumerate() {
        if grouped && (i == 0 || choices[i - 1].group != c.group) {
            lines.push((None, c.group));
        }
        lines.push((Some(i), ""));
    }
    if n > 0 {
        if down {
            palette.selection = (palette.selection + 1) % n
        }
        if up {
            palette.selection = (palette.selection + n - 1) % n
        }
        palette.selection = palette.selection.min(n - 1);
    }
    let list_h = (lines.len().max(1) as f32 * ROW_H).min((screen.height() - 220.).max(ROW_H));
    let input_h = LINE_H + 2. * 6. + 2.;
    let height = 2. * PAD + input_h + 8. + list_h;
    let panel = Rect::from_min_size(
        pos2(screen.center().x - W / 2., screen.top() + 80.),
        vec2(W, height),
    );
    let mut chosen = None;
    let mut close = false;
    let rec = &mut s.scene;
    Area::new(Id::new("commands"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let backdrop = ui.interact(screen, Id::new("palette-backdrop"), Sense::click());
            let on_panel = ui.interact(panel, Id::new("palette-panel"), Sense::click());
            ui.painter().rect_filled(screen, 0., T::backdrop());
            ui.painter().rect_filled(panel, 0., T::panel());
            ui.painter().rect_stroke(
                panel.shrink(1.),
                0.,
                Stroke::new(2., T::ink()),
                StrokeKind::Middle,
            );
            rec.node(
                || "palette".into(),
                panel,
                NodeStyle::new()
                    .fill(T::panel())
                    .border(Line::solid(2., T::ink()))
                    .z(Z),
            );
            let left = panel.left() + PAD_X;
            let inner_w = W - 2. * PAD_X;
            let field = Rect::from_min_size(pos2(left, panel.top() + PAD), vec2(inner_w, input_h));
            dotted(ui.painter(), field);
            let mut child = ui.new_child(
                UiBuilder::new()
                    .max_rect(field.shrink2(vec2(9., 7.)))
                    .layout(Layout::left_to_right(Align::Center)),
            );
            let input = child.add(
                TextEdit::singleline(&mut palette.query)
                    .frame(false)
                    .font(TEXT.id())
                    .text_color(T::ink())
                    .desired_width(f32::INFINITY)
                    .hint_text(
                        RichText::new("Type a command, or a step number…").color(T::ink_soft()),
                    ),
            );
            rec.node(
                || "palette.input".into(),
                field,
                NodeStyle::new()
                    .border(Line::dotted(T::ink()))
                    .text(&palette.query, TEXT, T::ink())
                    .z(Z),
            );
            if palette.focus {
                input.request_focus();
                palette.focus = false
            }
            if input.changed() {
                palette.selection = 0;
            }
            let list = Rect::from_min_size(pos2(left, field.bottom() + 8.), vec2(inner_w, list_h));
            if n == 0 {
                // `.empty-state`: centred 12px ink-soft.
                let text = "No matching commands";
                let g =
                    crate::theme::css_galley(ui.ctx(), text, TEXT, 0., LINE_H, T::ink_soft(), None);
                let at = list.center() - g.size() / 2.;
                let r = Rect::from_min_size(at, g.size());
                let lead = crate::theme::half_leading(ui.ctx(), TEXT, LINE_H);
                ui.painter().galley(at + vec2(0., lead), g, T::ink_soft());
                rec.node(
                    || "palette.empty".into(),
                    r,
                    NodeStyle::new().text(text, TEXT, T::ink_soft()).z(Z),
                );
            } else {
                let mut body = ui.new_child(
                    UiBuilder::new()
                        .max_rect(list)
                        .layout(Layout::top_down(Align::Min)),
                );
                ScrollArea::vertical()
                    .max_height(list_h)
                    .auto_shrink([false, true])
                    .show(&mut body, |ui| {
                        let viewport = rec.clip(ui.clip_rect());
                        // The row under the pointer, found before any row
                        // paints so the selection is settled for the frame.
                        // Like the site's `onMouseEnter`, only a pointer that
                        // moves onto a row selects it: rows that open, scroll
                        // or refilter under a resting pointer do not.
                        let origin = ui.cursor().min;
                        let under = ui
                            .ctx()
                            .pointer_hover_pos()
                            .filter(|p| {
                                ui.clip_rect().contains(*p)
                                    && (origin.x..=origin.x + inner_w).contains(&p.x)
                            })
                            .map(|p| ((p.y - origin.y) / ROW_H).floor())
                            .filter(|k| *k >= 0.)
                            .and_then(|k| lines.get(k as usize))
                            .and_then(|l| l.0);
                        // Moved: the pointer is not where it was last frame
                        // (the first frame open only notes where it is).
                        let now = ui.ctx().pointer_hover_pos();
                        let moved = palette.pointer.is_some_and(|was| was != now);
                        palette.pointer = Some(now);
                        // A row is entered when the pointer moves onto it (a
                        // row that slid under a resting pointer is entered by
                        // the next move, as a browser fires `mouseenter`).
                        if moved && under != palette.hover {
                            if let Some(i) = under {
                                palette.selection = i;
                            }
                            palette.hover = under;
                        }
                        let mut shown = 0;
                        for &(line, group) in &lines {
                            let (r, hit) = ui.allocate_exact_size(
                                vec2(inner_w, ROW_H),
                                if line.is_some() {
                                    Sense::click()
                                } else {
                                    Sense::hover()
                                },
                            );
                            let p = ui.painter();
                            let Some(i) = line else {
                                // `.stack-pane h3`'s look: 11px bold
                                // uppercase, ink-soft.
                                let font = FontSpec::new(11., 700);
                                let title = group.to_uppercase();
                                let at = pos2(r.left() + 8., r.center().y - 16.5 / 2.);
                                let d =
                                    css_text(p, at, &title, font, 1., 16.5, T::ink_soft(), None);
                                rec.node(
                                    || format!("palette.group[{group}]"),
                                    d,
                                    NodeStyle::new().text(&title, font, T::ink_soft()).z(Z),
                                );
                                continue;
                            };
                            let c = &choices[i];
                            let selected = palette.selection == i;
                            if selected {
                                p.rect_filled(r, 0., T::blue_pale());
                                p.rect_filled(
                                    Rect::from_min_size(r.min, vec2(2., r.height())),
                                    0.,
                                    T::blue(),
                                );
                                if up || down || input.changed() {
                                    hit.scroll_to_me(None)
                                }
                            }
                            dots(
                                p,
                                pos2(r.left(), r.bottom() - 1.),
                                pos2(r.right(), r.bottom() - 1.),
                            );
                            let y = r.center().y - LINE_H / 2.;
                            css_text(
                                p,
                                pos2(r.left() + 8., y),
                                &c.title,
                                TEXT,
                                0.,
                                LINE_H,
                                T::ink(),
                                None,
                            );
                            if !c.hint.is_empty() {
                                let g = crate::theme::css_galley(
                                    ui.ctx(),
                                    c.hint,
                                    TEXT,
                                    0.,
                                    LINE_H,
                                    T::ink_soft(),
                                    None,
                                );
                                let lead = crate::theme::half_leading(ui.ctx(), TEXT, LINE_H);
                                p.galley(
                                    pos2(r.right() - 8. - g.size().x, y + lead),
                                    g,
                                    T::ink_soft(),
                                );
                            }
                            rec.node(
                                || format!("palette.row[{shown}]"),
                                r,
                                NodeStyle::new()
                                    .fill_if(selected, T::blue_pale())
                                    .sides(
                                        Line::NONE,
                                        Line::NONE,
                                        Line::dotted(T::ink()),
                                        Line::NONE,
                                    )
                                    .text(&c.title, TEXT, T::ink())
                                    .z(Z),
                            );
                            shown += 1;
                            if hit.clicked() || (selected && enter) {
                                chosen = Some((c.id, c.jump))
                            }
                        }
                        rec.clip(viewport);
                    });
            }
            close = backdrop.clicked() && !on_panel.hovered();
        });
    if let Some((id, jump)) = chosen {
        s.command(id, jump)
    } else if close {
        s.act(Action::ClosePalette)
    }
}
