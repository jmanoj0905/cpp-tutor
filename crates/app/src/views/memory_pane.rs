use crate::theme::Theme;
use eframe::egui::{self, Align2, Color32, FontId, Id, Pos2, Rect as ERect, Sense, Stroke, Vec2};
use engine::diff::ChangedSet;
use engine::model::VisualMemory;
use layout::{MemoryLayout, Rect};

/// Request that the next memory-pane paint scroll the active frame into view.
pub fn reveal_active_on_next_paint(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(Id::new("memory-reveal-active"), true));
}

/// Paint the memory model into a clipped, two-column scrollable canvas.
/// Return the arena index of a clicked header action.
pub fn paint(
    ui: &mut egui::Ui,
    mem: &VisualMemory,
    layout: &MemoryLayout,
    changed: &ChangedSet,
    toggles: &std::collections::HashMap<u32, Vec<String>>,
    font_px: f32,
    chip: impl Fn(&str) -> Option<&'static str>,
) -> Option<u32> {
    let width = layout.content_size.0.max(ui.available_width());
    let height = layout.content_size.1.max(ui.available_height());
    let mut clicked = None;
    egui::ScrollArea::both()
        .id_salt("memory-pane-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let (canvas, _response) =
                ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
            let painter = ui.painter_at(canvas);
            let to_screen = |r: Rect| {
                ERect::from_min_max(
                    Pos2::new(canvas.left() + r.left, canvas.top() + r.top),
                    Pos2::new(canvas.left() + r.right, canvas.top() + r.bottom),
                )
            };
            let reveal = ui.ctx().data_mut(|d| {
                let requested = d
                    .get_temp::<bool>(Id::new("memory-reveal-active"))
                    .unwrap_or(false);
                if requested {
                    d.remove::<bool>(Id::new("memory-reveal-active"));
                }
                requested
            });
            if reveal {
                if let Some(active) = layout.active_frame_rect() {
                    let mut target = to_screen(active);
                    target.max.y = target
                        .max
                        .y
                        .min(target.top() + ui.clip_rect().height() * 0.8);
                    ui.scroll_to_rect(target, None);
                }
            }
            for (i, section) in layout.sections.iter().enumerate() {
                if i == 0 && mem.globals.len == 0 {
                    continue;
                }
                let title = match i {
                    0 => "G L O B A L S",
                    1 => "S T A C K",
                    _ => "H E A P",
                };
                let at = to_screen(section.title_rect);
                painter.text(
                    Pos2::new(at.left() + 7.0, at.center().y),
                    Align2::LEFT_CENTER,
                    title,
                    FontId::monospace((font_px - 2.0).max(9.0)),
                    Theme::SOFT,
                );
            }
            for frame in &layout.frames {
                let head = to_screen(frame.title_rect);
                if frame.active {
                    painter.rect_filled(head, 0.0, Theme::YELLOW);
                }
                dotted(&painter, head, Theme::INK);
                if let Some(f) = mem.frames.get(frame.frame) {
                    let label = mem
                        .cells
                        .get(f.name)
                        .split('(')
                        .next()
                        .unwrap_or("FRAME")
                        .to_uppercase();
                    painter.text(
                        Pos2::new(head.left() + 7.0, head.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        FontId::monospace((font_px - 1.0).max(10.0)),
                        Theme::BLUE,
                    );
                }
                dotted(&painter, to_screen(frame.rect), Theme::INK);
            }
            for b in &layout.boxes {
                let cell = mem.cells.cell(b.cell);
                let r = to_screen(b.rect);
                if !painter.clip_rect().intersects(r) {
                    continue;
                }
                if changed.headers.contains(&b.cell) {
                    painter.rect_filled(
                        ERect::from_min_max(r.min, Pos2::new(r.right(), r.top() + font_px + 10.)),
                        0.,
                        Theme::PALE,
                    );
                }
                if changed.cells.contains(&b.cell) {
                    painter.rect_filled(r, 0.0, Theme::PALE);
                }
                let name = mem.cells.get(cell.name);
                let value = mem.cells.get(cell.display_value);
                let header = ERect::from_min_max(
                    r.min,
                    Pos2::new(r.right(), canvas.top() + b.value_rect.bottom + 4.),
                );
                let action = if toggles.contains_key(&b.cell) {
                    Some("↔")
                } else if cell
                    .container_kind
                    .is_some_and(|k| mem.cells.get(k) == "priority_queue")
                {
                    Some("tree")
                } else {
                    chip(mem.cells.get(cell.id))
                };
                let value_right = r.right() - if action.is_some() { 39. } else { 6. };
                let full_type = cell.ty.map(|ty| mem.cells.get(ty)).unwrap_or("");
                if !full_type.is_empty() || b.clamped {
                    ui.interact(header, Id::new(("cell-details", b.cell)), Sense::hover())
                        .on_hover_ui(|ui| {
                            if !full_type.is_empty() {
                                ui.monospace(full_type);
                            }
                            ui.monospace(format!("{name}   {value}"));
                        });
                }
                let name_pos = Pos2::new(
                    canvas.left() + b.name_rect.left,
                    canvas.top() + b.name_rect.center_y(),
                );
                let name_color = if cell.unresolved == Some(true) {
                    Theme::RED
                } else {
                    Theme::INK
                };
                let name_right = (value_right - 30.).max(name_pos.x + 5.);
                painter
                    .with_clip_rect(ERect::from_min_max(
                        header.min,
                        Pos2::new(name_right, header.bottom()),
                    ))
                    .text(
                        name_pos,
                        Align2::LEFT_CENTER,
                        name,
                        FontId::monospace(font_px),
                        name_color,
                    );
                let mut value_x = canvas.left()
                    + b.name_rect.left
                    + (name.chars().count() as f32 * font_px * 0.625)
                    + 5.0;
                if let Some(ty) = cell.ty {
                    let ty = mem.cells.get(ty);
                    if let Some(tr) = b.type_rect.filter(|_| action.is_none()) {
                        let rr = to_screen(tr);
                        dotted(&painter, rr, Theme::INK);
                        painter.text(
                            Pos2::new(rr.left() + 3.0, rr.center().y),
                            Align2::LEFT_CENTER,
                            ty,
                            FontId::monospace((font_px - 2.0).max(9.0)),
                            Theme::SOFT,
                        );
                        value_x = rr.right() + 5.0;
                    }
                }
                let vr = to_screen(b.value_rect);
                let value_x = value_x.min(name_right + 3.);
                let shown = display_value(value);
                let value_color = if cell.unresolved == Some(true) {
                    Theme::RED
                } else if cell.target_id.is_some() {
                    Theme::BLUE
                } else {
                    name_color
                };
                let clip = ERect::from_min_max(
                    Pos2::new(value_x, vr.top() - 1.),
                    Pos2::new(value_right, vr.bottom() + 1.),
                );
                let extra = (shown.chars().count() as f32 * font_px * 0.625 - clip.width()).max(0.);
                let mut scroll = 0.;
                if extra > 0. {
                    let id = Id::new(("memory-value-scroll", mem.cells.get(cell.id)));
                    let response = ui
                        .interact(clip, id, Sense::drag())
                        .on_hover_cursor(egui::CursorIcon::Grab);
                    scroll = ui.ctx().data_mut(|d| d.get_temp::<f32>(id).unwrap_or(0.));
                    if response.dragged() {
                        scroll -= response.drag_delta().x
                    }
                    if response.hovered() {
                        scroll -= ui.input(|i| i.smooth_scroll_delta.x)
                    }
                    scroll = scroll.clamp(0., extra);
                    ui.ctx().data_mut(|d| d.insert_temp(id, scroll));
                }
                let (x, align) = if extra > 0. {
                    (value_x - scroll, Align2::LEFT_CENTER)
                } else {
                    (value_right, Align2::RIGHT_CENTER)
                };
                painter.with_clip_rect(clip).text(
                    Pos2::new(x, vr.center().y),
                    align,
                    shown,
                    FontId::monospace(font_px),
                    value_color,
                );
                if let Some(action) = action {
                    let toggle = ERect::from_min_size(
                        Pos2::new(r.right() - 33.0, r.top() + 3.0),
                        Vec2::new(29.0, font_px + 4.0),
                    );
                    let response = ui.interact(
                        toggle,
                        Id::new(("char-view-toggle", b.cell)),
                        Sense::click(),
                    );
                    dotted(&painter, toggle, Theme::BLUE);
                    painter.text(
                        toggle.center(),
                        Align2::CENTER_CENTER,
                        action,
                        FontId::monospace(font_px),
                        Theme::BLUE,
                    );
                    if response.clicked() {
                        clicked = Some(b.cell);
                    }
                }
                dotted(&painter, r, Theme::INK);
            }
            super::connectors::paint(
                ui,
                layout,
                &mem.links,
                layout::Point {
                    x: -canvas.left(),
                    y: -canvas.top(),
                },
            );
        });
    clicked
}

fn display_value(s: &str) -> &str {
    if s == "<UNINITIALIZED>" {
        "?"
    } else {
        s
    }
}
fn dotted(p: &egui::Painter, r: ERect, color: Color32) {
    if color == Theme::INK {
        crate::theme::dotted(p, r)
    } else {
        p.rect_stroke(r, 0., Stroke::new(1., color), egui::StrokeKind::Inside);
    }
}
trait RectCenterY {
    fn center_y(self) -> f32;
}
impl RectCenterY for Rect {
    fn center_y(self) -> f32 {
        (self.top + self.bottom) * 0.5
    }
}
