use crate::{
    scene::{segment, FontSpec, Line, NodeStyle, SceneRecorder},
    theme::Theme,
};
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
#[allow(clippy::too_many_arguments)]
pub fn paint(
    ui: &mut egui::Ui,
    mem: &VisualMemory,
    layout: &MemoryLayout,
    changed: &ChangedSet,
    toggles: &std::collections::HashMap<u32, Vec<String>>,
    font_px: f32,
    rec: &mut SceneRecorder,
    chip: impl Fn(&str) -> Option<&'static str>,
) -> Option<u32> {
    // Scene ids by arena index, built only while recording.
    let ids = rec.recording().then(|| cell_paths(mem));
    let path = |i: u32| path_of(&ids, i);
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
            let viewport = rec.clip(painter.clip_rect());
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
            // `divider.memory`: the 6px gap between the stack and heap panes,
            // as tall as the taller pane's content (`.panes` has no definite
            // height to stretch to).
            let (stack, heap) = (layout.sections[1].rect, layout.sections[2].rect);
            rec.node(
                || "divider.memory".into(),
                ERect::from_min_max(
                    Pos2::new(canvas.left() + stack.right, canvas.top()),
                    Pos2::new(
                        canvas.left() + heap.left,
                        canvas.top() + layout.content_size.1,
                    ),
                ),
                NodeStyle::new(),
            );
            for (i, section) in layout.sections.iter().enumerate() {
                if i == 0 && mem.globals.len == 0 {
                    continue;
                }
                let (title, id) = match i {
                    0 => ("G L O B A L S", "globals"),
                    1 => ("S T A C K", "stack"),
                    _ => ("H E A P", "heap"),
                };
                let at = to_screen(section.title_rect);
                let font = FontSpec::new((font_px - 1.0).max(10.0), 700);
                rec.node(|| id.into(), to_screen(section.rect), NodeStyle::new());
                let drawn = painter.text(
                    Pos2::new(at.left() + 7.0, at.center().y),
                    Align2::LEFT_CENTER,
                    title,
                    font.id(),
                    Theme::INK_SOFT,
                );
                rec.node(
                    || format!("{id}.title"),
                    drawn,
                    NodeStyle::new().text(title, font, Theme::INK_SOFT),
                );
            }
            for frame in &layout.frames {
                let head = to_screen(frame.title_rect);
                let name = mem.frames.get(frame.frame).map(|f| mem.cells.get(f.name));
                let id = || format!("frame[{}:{}]", frame.frame, name.unwrap_or(""));
                rec.node(
                    id,
                    to_screen(frame.rect),
                    NodeStyle::new().border(Line::dotted(Theme::INK)),
                );
                if frame.active {
                    painter.rect_filled(head, 0.0, Theme::YELLOW);
                }
                dotted(&painter, head, Theme::INK);
                let mut style = NodeStyle::new()
                    .fill_if(frame.active, Theme::YELLOW)
                    .border(Line::dotted(Theme::INK));
                let font = FontSpec::new((font_px - 1.0).max(10.0), 700);
                let label =
                    name.map(|name| name.split('(').next().unwrap_or("FRAME").to_uppercase());
                if let Some(label) = &label {
                    painter.text(
                        Pos2::new(head.left() + 7.0, head.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        font.id(),
                        Theme::BLUE,
                    );
                    style = style.text(label, font, Theme::BLUE);
                }
                rec.node(|| id() + "/header", head, style);
                dotted(&painter, to_screen(frame.rect), Theme::INK);
            }
            // `.cell-name` / `.cell-value`: weight 600, drawn by the 700 face.
            let data = FontSpec::new(font_px, 700);
            for b in &layout.boxes {
                let cell = mem.cells.cell(b.cell);
                let r = to_screen(b.rect);
                if !painter.clip_rect().intersects(r) {
                    continue;
                }
                let changed_cell = changed.cells.contains(&b.cell);
                rec.node(
                    || path(b.cell).to_owned(),
                    r,
                    NodeStyle::new()
                        .fill_if(changed_cell, Theme::CHANGED)
                        .border(Line::dotted(Theme::INK)),
                );
                if changed.headers.contains(&b.cell) {
                    let tint =
                        ERect::from_min_max(r.min, Pos2::new(r.right(), r.top() + font_px + 10.));
                    changed_tint(&painter, tint);
                    // Only the header is tinted when a container's summary changes.
                    rec.node(
                        || format!("{}/header", path(b.cell)),
                        tint,
                        NodeStyle::new().fill(Theme::CHANGED),
                    );
                }
                if changed_cell {
                    changed_tint(&painter, r);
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
                let drawn = painter
                    .with_clip_rect(ERect::from_min_max(
                        header.min,
                        Pos2::new(name_right, header.bottom()),
                    ))
                    .text(name_pos, Align2::LEFT_CENTER, name, data.id(), name_color);
                rec.node(
                    || format!("{}/label", path(b.cell)),
                    drawn,
                    NodeStyle::new().text(name, data, name_color),
                );
                let mut value_x = canvas.left()
                    + b.name_rect.left
                    + (name.chars().count() as f32 * layout::Metrics::for_font_px(font_px).char_w)
                    + 5.0;
                if let Some(ty) = cell.ty {
                    let ty = mem.cells.get(ty);
                    if let Some(tr) = b.type_rect.filter(|_| action.is_none()) {
                        let rr = to_screen(tr);
                        dotted(&painter, rr, Theme::INK);
                        let size = (font_px - 2.0).max(9.0);
                        painter.text(
                            Pos2::new(rr.left() + 3.0, rr.center().y),
                            Align2::LEFT_CENTER,
                            ty,
                            FontId::monospace(size),
                            Theme::INK_SOFT,
                        );
                        rec.node(
                            || format!("{}/type", path(b.cell)),
                            rr,
                            NodeStyle::new().border(Line::dotted(Theme::INK)).text(
                                ty,
                                FontSpec::mono(size),
                                Theme::INK_SOFT,
                            ),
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
                let extra = (shown.chars().count() as f32
                    * layout::Metrics::for_font_px(font_px).char_w
                    - clip.width())
                .max(0.);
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
                let drawn = painter.with_clip_rect(clip).text(
                    Pos2::new(x, vr.center().y),
                    align,
                    shown,
                    data.id(),
                    value_color,
                );
                rec.node(
                    || format!("{}/value", path(b.cell)),
                    drawn,
                    NodeStyle::new().text(shown, data, value_color),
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
                    // Drawn solid: `dotted` strokes any colour but ink.
                    rec.node(
                        || format!("{}/chip", path(b.cell)),
                        toggle,
                        NodeStyle::new().border(Line::solid(1., Theme::BLUE)).text(
                            action,
                            FontSpec::mono(font_px),
                            Theme::BLUE,
                        ),
                    );
                    if response.clicked() {
                        clicked = Some(b.cell);
                    }
                }
                dotted(&painter, r, Theme::INK);
            }
            let scroll = layout::Point {
                x: -canvas.left(),
                y: -canvas.top(),
            };
            super::connectors::paint(ui, layout, &mem.links, scroll);
            if rec.recording() {
                super::connectors::record(rec, mem, layout, scroll, |i| path(i).to_owned());
            }
            rec.clip(viewport);
        });
    clicked
}

/// Every cell's scene id: a path of visible labels from its frame (counted
/// from the bottom of the stack), `globals` or its heap position.
fn cell_paths(mem: &VisualMemory) -> Vec<String> {
    fn walk(mem: &VisualMemory, i: u32, id: String, out: &mut Vec<String>) {
        if let Some(kids) = mem.cells.cell(i).children {
            for (pos, j) in kids.indices().enumerate() {
                let label = mem.cells.get(mem.cells.cell(j as u32).name);
                walk(mem, j as u32, format!("{id}/{}", segment(label, pos)), out)
            }
        }
        out[i as usize] = id;
    }
    let mut out = vec![String::new(); mem.cells.len()];
    let top = |range: engine::model::CellRange| {
        range
            .indices()
            .enumerate()
            .map(move |(pos, j)| (pos, j as u32))
    };
    for (pos, j) in top(mem.globals) {
        let label = mem.cells.get(mem.cells.cell(j).name);
        walk(mem, j, format!("globals/{}", segment(label, pos)), &mut out)
    }
    for (k, f) in mem.frames.iter().enumerate() {
        let frame = format!("frame[{k}:{}]", mem.cells.get(f.name));
        for (pos, j) in top(f.cells) {
            let label = mem.cells.get(mem.cells.cell(j).name);
            walk(mem, j, format!("{frame}/{}", segment(label, pos)), &mut out)
        }
    }
    for (k, j) in top(mem.heap) {
        walk(mem, j, format!("heap[{k}]"), &mut out)
    }
    out
}

fn display_value(s: &str) -> &str {
    if s == "<UNINITIALIZED>" {
        "?"
    } else {
        s
    }
}
/// `.cell-changed`: a translucent yellow wash with a 2px yellow bar inside
/// the left edge.
fn changed_tint(p: &egui::Painter, r: ERect) {
    p.rect_filled(r, 0., Theme::CHANGED);
    p.rect_filled(
        ERect::from_min_size(r.min, Vec2::new(2., r.height())),
        0.,
        Theme::YELLOW,
    );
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

fn path_of(ids: &Option<Vec<String>>, i: u32) -> &str {
    ids.as_ref().map_or("", |ids| ids[i as usize].as_str())
}
