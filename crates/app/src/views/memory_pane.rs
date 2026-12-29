//! The Memory tab: the site's `MemoryView` (stack | heap panes, frames,
//! cells, chips and pointer arrows), painted from `layout::layout_memory`.
use crate::{
    scene::{segment, FontSpec, Line, NodeStyle, SceneRecorder},
    theme::{css_text, dots, Theme},
};
use eframe::egui::{
    self, Color32, CursorIcon, Id, Pos2, Rect as ERect, Sense, Stroke, StrokeKind, Vec2,
};
use engine::model::{Addr, Cell, CellRange, Kind, VisualMemory};
use layout::{
    Border, Chip, MemoryLayout, Rect, BADGE_PX, CAPTION_PX, CHIP_PX, DATA_PX, TITLE_PX,
    TITLE_SPACING, TYPE_PX,
};

fn fit(text: &str, width: f32, px: f32) -> std::borrow::Cow<'_, str> {
    let n = ((width + 0.05) / (0.6 * px)).floor().max(0.) as usize;
    if text.chars().count() <= n {
        return text.into();
    }
    if n == 0 {
        return "".into();
    }
    let mut s = text.chars().take(n - 1).collect::<String>();
    s.push('…');
    s.into()
}
fn pointer_hint(m: &VisualMemory, l: &MemoryLayout, i: u32) -> String {
    let c = m.cells.cell(i);
    let mut s = String::from(m.cells.get(c.name));
    if let Some(Addr::Num(t)) = c.target_address {
        s.push_str(&format!("  {t:#x}"))
    }
    if let Some(&j) = l.destinations.get(&i) {
        s.push_str(" → ");
        s.push_str(&l.target_name(m, j));
    }
    if c.is_reference {
        s.push_str("\nClick to show or hide the address");
    } else if l.destinations.contains_key(&i) {
        s.push_str("\nClick to select this pointer");
    }
    s
}

/// The variables a folded caller shows: its parameters before its locals,
/// and of those first what tells it from the other calls of its function.
fn summarised(m: &VisualMemory, frame: usize) -> impl Iterator<Item = &Cell> {
    let own = m.frames[frame];
    let text = |s| m.cells.get(s);
    let others = m.frames.iter().enumerate();
    let others: Vec<CellRange> = others
        .filter(|(i, f)| *i != frame && text(f.name) == text(own.name))
        .map(|(_, f)| f.cells)
        .collect();
    let differs = |c: &Cell| {
        let (name, value) = (text(c.name), text(c.display_value));
        let same = |o: &Cell| text(o.name) != name || text(o.display_value) == value;
        others.iter().any(|&r| !m.cells.cells(r).iter().all(same))
    };
    let mut shown: Vec<&Cell> = m
        .cells
        .cells(own.cells)
        .iter()
        .filter(|c| c.internal != Some(true) && text(c.name) != "this" && !c.is_reference)
        .collect();
    shown.sort_by_cached_key(|c| match c.is_param {
        true if differs(c) => 0,
        true => 1,
        false => 2,
    });
    shown.into_iter().take(3)
}

/// What a click in the memory pane asks the app to do.
#[derive(Debug, Clone, PartialEq)]
pub enum MemoryAction {
    /// A head chip on the cell at this arena index.
    Chip(u32, Chip),
    /// "… N more" on this cell id.
    Expand(String),
    /// "▸ N internals" on this frame id.
    Internals(String),
    Caller(String),
    CallerPage(usize),
    Address(String),
    /// The stack/heap divider: a new share, or `None` (double click) for
    /// half and half.
    Split(Option<f32>),
    /// A click in a shape panel.
    Shape(super::shape_panel::ShapeAction),
    /// A click in a DP panel.
    Dp(super::dp_panel::DpAction),
}

/// What the heap pane's shape panels draw beyond the layout.
#[derive(Default)]
pub struct ShapeView<'a> {
    pub shapes: &'a [engine::analysis::shapes::ShapeModel],
    pub changes: Option<&'a engine::diff::ChangedSet>,
    /// The selected node's cell id.
    pub selected: Option<&'a str>,
    /// `.shape-detail-steps` for the selected node.
    pub steps: String,
    /// The restore row's text.
    pub off: String,
    /// The promoted tables' paint.
    pub dp: &'a [super::dp_panel::DpPaint],
}

/// The arrow the learner clicked (`MemoryView` `selected`), by cell id; a
/// step change clears it.
#[derive(Clone, Default, PartialEq)]
struct Selected {
    step: usize,
    from: String,
    to: String,
}

/// No value to read: not written yet, or its container is gone.
fn pending(mem: &VisualMemory, c: &engine::model::Cell) -> bool {
    matches!(
        mem.cells.get(c.display_value),
        "<UNINITIALIZED>" | "<UNALLOCATED>" | "<DESTROYED>"
    )
}

/// Paints the memory model into a scrollable canvas; returns the click's
/// action, if any. `nudge` moves the drawing down by the fraction of a
/// point the pane's top was snapped up by (egui scroll content starts on a
/// whole pixel; the site's pane need not).
pub fn paint(
    ui: &mut egui::Ui,
    mem: &VisualMemory,
    layout: &MemoryLayout,
    step: usize,
    nudge: f32,
    rec: &mut SceneRecorder,
) -> Option<MemoryAction> {
    paint_with(ui, mem, layout, step, nudge, rec, &ShapeView::default())
}

/// [`paint`], with the heap pane's shape panels.
pub fn paint_with(
    ui: &mut egui::Ui,
    mem: &VisualMemory,
    layout: &MemoryLayout,
    step: usize,
    nudge: f32,
    rec: &mut SceneRecorder,
    sv: &ShapeView,
) -> Option<MemoryAction> {
    // Scene ids by arena index, built only while recording.
    let ids = rec.recording().then(|| {
        let mut ids = cell_paths_hiding(mem, &|j| layout.heap_hidden.contains(&j));
        // A detail's cell is named under its panel (`shapes[T].detail/[0]`).
        for (shape, l) in sv.shapes.iter().zip(&layout.shapes) {
            if let Some(cell) = l.detail.and(sv.selected).and_then(|sel| {
                let n = shape.nodes.iter().position(|n| n.id == sel)?;
                let i = l.nodes.get(n)?.0;
                let c = mem.cells.cell(i);
                Some(match c.children {
                    Some(r) if c.kind == Kind::Array && r.len == 1 => r.start,
                    _ => i,
                })
            }) {
                let root = ids[cell as usize].clone();
                let parent = root.rfind('/').map_or(root.len(), |i| i);
                let prefix = format!("shapes[{}].detail", shape.type_name);
                for id in ids.iter_mut() {
                    if *id == root || id.starts_with(&format!("{root}/")) {
                        *id = format!("{prefix}{}", &id[parent..]);
                    }
                }
            }
        }
        ids
    });
    // Arrows into a shape end at its node.
    let node_ids: std::collections::HashMap<u32, String> = sv
        .shapes
        .iter()
        .zip(&layout.shapes)
        .flat_map(|(shape, l)| {
            l.nodes
                .iter()
                .enumerate()
                .map(move |(i, n)| (n.0, format!("shapes[{}].node[{i}]", shape.type_name)))
        })
        .collect();
    let path = |i: u32| path_of(&ids, i);
    let width = layout.content_size.0.max(ui.available_width());
    let height = (layout.content_size.1 + nudge).max(ui.available_height());
    let k = layout.k;
    let mut action = None;
    egui::ScrollArea::both()
        .id_salt("memory-pane-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let (canvas, response) =
                ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
            let painter = ui.painter_at(canvas);
            let viewport = rec.clip(painter.clip_rect());
            let o = canvas.min + Vec2::new(0., nudge);
            let at = |r: Rect| {
                ERect::from_min_max(
                    Pos2::new(o.x + r.left, o.y + r.top),
                    Pos2::new(o.x + r.right, o.y + r.bottom),
                )
            };
            let id_of = |i: u32| mem.cells.get(mem.cells.cell(i).id).to_owned();

            // The panes, their titles and the divider between them.
            let stack = at(layout.stack.rect);
            let none = Line::NONE;
            let empty = layout.heap.rect.width() == 0.;
            let mut style = NodeStyle::new();
            if !empty {
                dots(
                    &painter,
                    stack.right_top() - Vec2::new(1., 0.),
                    stack.right_bottom() - Vec2::new(1., 0.),
                );
                style = style.sides(none, Line::dotted(Theme::ink()), none, none);
            }
            rec.node(|| "stack".into(), stack, style);
            if !empty {
                rec.node(|| "heap".into(), at(layout.heap.rect), NodeStyle::new());
            }
            let title = FontSpec::new(TITLE_PX * k, 700);
            for (id, text, r, hint) in [
                (
                    "stack.title",
                    "STACK",
                    layout.stack.title_rect,
                    "The functions being called now, the newest on top, each with \
                     its own variables. They go when the function returns.",
                ),
                (
                    "heap.title",
                    "HEAP",
                    layout.heap.title_rect,
                    "Memory asked for while the program runs, with `new` or by a \
                     container. It stays until it is freed.",
                ),
            ] {
                if empty && id == "heap.title" {
                    continue;
                }
                let r = at(r);
                css_text(
                    &painter,
                    r.min,
                    text,
                    title,
                    TITLE_SPACING * k,
                    r.height(),
                    Theme::ink_soft(),
                    None,
                );
                rec.node(
                    || id.into(),
                    r,
                    NodeStyle::new().text(text, title, Theme::ink_soft()),
                );
                let word = ERect::from_min_size(r.min, Vec2::new(50. * k, r.height()));
                ui.interact(word, Id::new(id), Sense::hover())
                    .on_hover_text(hint);
            }
            if !layout.heap_note.is_empty() {
                let mut r = at(if empty {
                    layout.stack.title_rect
                } else {
                    layout.heap.title_rect
                });
                let text = layout.heap_note.as_str();
                r.min.x = r.max.x - layout::advance(text) * TITLE_PX * k;
                let font = FontSpec::mono(TITLE_PX * k);
                css_text(
                    &painter,
                    r.min,
                    text,
                    font,
                    0.,
                    r.height(),
                    Theme::ink_soft(),
                    None,
                );
                rec.node(
                    || "heap.empty".into(),
                    r,
                    NodeStyle::new().text(text, font, Theme::ink_soft()),
                );
            }
            if !empty {
                let divider = at(layout.divider);
                rec.node(|| "divider.memory".into(), divider, NodeStyle::new());
                let grip = ui
                    .interact(divider, Id::new("memory-divider"), Sense::click_and_drag())
                    .on_hover_cursor(CursorIcon::ResizeHorizontal)
                    .on_hover_text("Drag to resize the stack and heap. Double-click to reset.");
                if grip.double_clicked() {
                    action = Some(MemoryAction::Split(None));
                } else if grip.dragged() {
                    if let Some(p) = grip.interact_pointer_pos() {
                        let f = layout::shell::split_from_pointer(
                            p.x,
                            o.x,
                            layout.content_size.0.min(width),
                            0.2,
                            0.8,
                        );
                        action = Some(MemoryAction::Split(Some(f)));
                    }
                }
            }
            // Running frame first, then callers and globals.
            let header_font = FontSpec::new(TITLE_PX * k, 700);
            for (r, page, text) in &layout.pages {
                let r = at(*r);
                css_text(
                    &painter,
                    r.min,
                    text,
                    header_font,
                    0.,
                    r.height(),
                    Theme::blue(),
                    None,
                );
                rec.node(
                    || format!("stack.page[{page}]"),
                    r,
                    NodeStyle::new().text(text, header_font, Theme::blue()),
                );
                let hit = ui
                    .interact(r, Id::new(("stack-page", *page)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("Inspect another page of callers at this step");
                if hit.clicked() {
                    action = Some(MemoryAction::CallerPage(*page));
                }
            }
            for f in &layout.frames {
                let r = at(f.rect);
                if !painter.clip_rect().intersects(r) {
                    continue;
                }
                let (fid, name) = match f.frame {
                    Some(i) => {
                        let name = mem.frames.get(i).map_or("", |fr| mem.cells.get(fr.name));
                        (format!("frame[{i}:{name}]"), name.to_owned())
                    }
                    None => ("globals".to_owned(), "Globals".to_owned()),
                };
                let border = if f.active {
                    painter.rect_stroke(
                        r,
                        0.,
                        Stroke::new(1., Theme::blue()),
                        egui::StrokeKind::Inside,
                    );
                    Line::solid(1., Theme::blue())
                } else {
                    crate::theme::dotted(&painter, r);
                    Line::dotted(Theme::ink())
                };
                rec.node(|| fid.clone(), r, NodeStyle::new().border(border));
                let head = at(f.title_rect);
                // A folded caller with nothing under its line is closed by
                // its own box.
                let ruled = !f.folded || r.bottom() > head.bottom() + 2. * k;
                if ruled {
                    dots(
                        &painter,
                        head.left_bottom() - Vec2::new(0., 1.),
                        head.right_bottom() - Vec2::new(0., 1.),
                    );
                }
                let mut summary: Vec<(&str, String, Color32)> = Vec::new();
                let mut label = f
                    .frame
                    .map_or_else(|| name.clone(), |i| MemoryLayout::frame_name(mem, i));
                let mut hint = name;
                if let Some(fi) = f.frame {
                    let frame = &mem.frames[fi];
                    if !f.active {
                        label.insert_str(0, if f.folded { "▸ " } else { "▾ " });
                        hint.push_str(if f.folded {
                            "\nClick to expand this caller"
                        } else {
                            "\nClick to fold this caller"
                        });
                        if f.folded {
                            for c in summarised(mem, fi) {
                                let (v, _) = layout::value_text(mem, c);
                                let name = mem.cells.get(c.name);
                                let color = if pending(mem, c) {
                                    Theme::gutter()
                                } else {
                                    Theme::ink()
                                };
                                summary.push((name, format!("{name} = {v}"), color));
                            }
                        }
                        let hit = ui
                            .interact(
                                head,
                                Id::new(("caller", mem.cells.get(frame.id))),
                                Sense::click(),
                            )
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text(hint);
                        if hit.clicked() {
                            action = Some(MemoryAction::Caller(mem.cells.get(frame.id).to_owned()));
                        }
                    } else {
                        ui.interact(head, Id::new(("function", fi)), Sense::hover())
                            .on_hover_text(hint);
                    }
                }
                let running = if layout.ended {
                    "finished"
                } else {
                    "running now"
                };
                let mut avail = head.width() - 16. * k;
                let run_w = running.len() as f32 * 0.6 * TITLE_PX + 1.4;
                if f.active && avail > 200. * k {
                    let font = FontSpec::mono(TITLE_PX * k);
                    let r = ERect::from_min_size(
                        Pos2::new(head.right() - (8. + run_w) * k, head.top() + 4. * k),
                        Vec2::new(run_w * k, 16.5 * k),
                    );
                    css_text(
                        &painter,
                        r.min,
                        running,
                        font,
                        0.,
                        r.height(),
                        Theme::ink_soft(),
                        None,
                    );
                    rec.node(
                        || format!("{fid}/running"),
                        r,
                        NodeStyle::new().text(running, font, Theme::ink_soft()),
                    );
                    avail -= 84. * k;
                }
                let label = fit(&label, avail, header_font.size);
                css_text(
                    &painter,
                    head.min + Vec2::new(8. * k, 4. * k),
                    &label,
                    header_font,
                    0.,
                    TITLE_PX * 1.5 * k,
                    Theme::blue(),
                    None,
                );
                rec.node(
                    || {
                        if f.frame.is_some() {
                            format!("{fid}/header")
                        } else {
                            "globals.title".into()
                        }
                    },
                    head,
                    if ruled {
                        NodeStyle::new().sides(none, none, Line::dotted(Theme::ink()), none)
                    } else {
                        NodeStyle::new()
                    }
                    .text(&label, header_font, Theme::blue()),
                );
                let font = FontSpec::mono(TITLE_PX * k);
                let gap = 16. * k;
                let mut x = head.left() + 8. * k + layout::advance(&label) * font.size + gap;
                for (name, text, color) in summary {
                    let room = head.right() - 8. * k - x;
                    if room < 40. * k {
                        break;
                    }
                    let shown = fit(&text, room, font.size);
                    let at = ERect::from_min_size(
                        Pos2::new(x, head.top() + 4. * k),
                        Vec2::new(layout::advance(&shown) * font.size, TITLE_PX * 1.5 * k),
                    );
                    css_text(&painter, at.min, &shown, font, 0., at.height(), color, None);
                    rec.node(
                        || format!("{fid}/summary[{name}]"),
                        at,
                        NodeStyle::new().text(&shown, font, color),
                    );
                    x = at.right() + gap;
                }
                if let Some(row) = f.internals {
                    let rr = at(row.rect);
                    let text = row.text();
                    let font = FontSpec::mono(TITLE_PX * k);
                    let hovered = ui
                        .interact(rr, Id::new(("internals", &fid)), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(
                            "Variables the compiler made for itself, such as a loop's \
                             place in a list",
                        );
                    let color = if hovered.hovered() {
                        Theme::ink()
                    } else {
                        Theme::ink_soft()
                    };
                    css_text(
                        &painter,
                        rr.min + Vec2::new(0., 2. * k),
                        &text,
                        font,
                        0.,
                        rr.height() - 4. * k,
                        color,
                        None,
                    );
                    rec.node(
                        || format!("{fid}/internals"),
                        rr,
                        NodeStyle::new().text(&text, font, Theme::ink_soft()),
                    );
                    if hovered.clicked() {
                        if let Some(fr) = f.frame.and_then(|i| mem.frames.get(i)) {
                            action = Some(MemoryAction::Internals(mem.cells.get(fr.id).to_owned()));
                        }
                    }
                }
            }

            // The selected arrow's ends get the selection outline.
            let sel_key = Id::new("memory-selected-arrow");
            // Any step change clears it for good, as the site's
            // `useEffect(() => setSelected(null), [point])`: stepping back
            // to the step it was made on does not bring it back.
            let selected = ui.ctx().data_mut(|d| {
                let s = d.get_temp::<Selected>(sel_key);
                if s.as_ref().is_some_and(|s| s.step != step) {
                    d.remove::<Selected>(sel_key);
                    return None;
                }
                s
            });
            let picked = |i: u32| {
                selected.as_ref().is_some_and(|s| {
                    let id = mem.cells.get(mem.cells.cell(i).id);
                    s.from == id || s.to == id
                })
            };

            // Shape panels, under the detail cells drawn in them.
            let mut shape_scroll: std::collections::HashMap<u32, (Vec2, ERect)> =
                Default::default();
            for (shape, l) in sv.shapes.iter().zip(&layout.shapes) {
                let changes = engine::diff::ChangedSet::default();
                let (a, offset) = super::shape_panel::paint(
                    ui,
                    &painter,
                    &at,
                    shape,
                    l,
                    mem,
                    sv.changes.unwrap_or(&changes),
                    sv.selected,
                    &sv.steps,
                    step,
                    rec,
                );
                if let Some(a) = a {
                    action = Some(MemoryAction::Shape(a));
                }
                shape_scroll.extend(l.nodes.iter().map(|n| (n.0, (offset, at(l.scroll)))));
            }

            for l in &layout.dp {
                let Some(d) = sv.dp.iter().find(|d| d.cell == l.cell) else {
                    continue;
                };
                let name = mem.cells.get(mem.cells.cell(l.cell).name).to_owned();
                if let Some(a) =
                    super::dp_panel::paint(ui, &painter, &at, l, d, &name, path(l.cell), rec)
                {
                    action = Some(MemoryAction::Dp(a));
                }
            }
            if let Some(row) = layout.shapes_off {
                let rr = at(row);
                let font = FontSpec::mono(TITLE_PX * k);
                let hit = ui
                    .interact(rr, Id::new("shapes-restore"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                let color = if hit.hovered() {
                    Theme::ink()
                } else {
                    Theme::ink_soft()
                };
                let text = &sv.off;
                css_text(
                    &painter,
                    rr.min + Vec2::new(0., 2. * k),
                    text,
                    font,
                    0.,
                    rr.height() - 4. * k,
                    color,
                    None,
                );
                rec.node(
                    || "heap.shapes-off".into(),
                    rr,
                    NodeStyle::new().text(text, font, Theme::ink_soft()),
                );
                if hit.clicked() {
                    action = Some(MemoryAction::Shape(
                        super::shape_panel::ShapeAction::Restore,
                    ));
                }
            }
            use std::fmt::Write;
            // Under the boxes they join.
            for (n, [a, b]) in layout.tree_edges.iter().enumerate() {
                let (a, b) = (o + Vec2::new(a.x, a.y), o + Vec2::new(b.x, b.y));
                painter.line_segment([a, b], Stroke::new(1., Theme::blue()));
                rec.node(
                    || format!("stack.tree-edge[{n}]"),
                    ERect::from_two_pos(a, b),
                    NodeStyle::new().border(Line::solid(1., Theme::blue())),
                );
            }
            let mut scratch = String::with_capacity(24);
            let mut hover_cell = None;
            let mut clicked_cell = None;
            let data = FontSpec::new(DATA_PX * k, 700);
            let line_h = 18. * k;
            for b in layout.boxes.iter().rev() {
                let r = at(b.rect);
                if !painter.clip_rect().intersects(r.expand(4.)) {
                    continue;
                }
                let cell = mem.cells.cell(b.cell);
                let mut painter = painter.clone();
                painter.multiply_opacity(b.opacity);
                let op = b.opacity;
                fn with<'s>(s: NodeStyle<'s>, opacity: f32) -> NodeStyle<'s> {
                    NodeStyle { opacity, ..s }
                }
                let style = |s| with(s, op);
                let mut node = NodeStyle::new();
                if b.tinted {
                    painter.rect_filled(r, 0., Theme::changed());
                    painter.rect_filled(
                        ERect::from_min_size(r.min, Vec2::new(2., r.height())),
                        0.,
                        Theme::yellow(),
                    );
                    node = node.fill(Theme::changed());
                    rec.node(
                        || format!("{}.inset", path(b.cell)),
                        ERect::from_min_size(r.min, Vec2::new(2., r.height())),
                        style(NodeStyle::new().fill(Theme::yellow())),
                    );
                }
                match b.border {
                    Border::All => {
                        crate::theme::dotted(&painter, r);
                        node = node.border(Line::dotted(Theme::ink()));
                    }
                    Border::Bottom => {
                        dots(
                            &painter,
                            r.left_bottom() - Vec2::new(0., 1.),
                            r.right_bottom() - Vec2::new(0., 1.),
                        );
                        node = node.sides(none, none, Line::dotted(Theme::ink()), none);
                    }
                    Border::None => {}
                }
                if picked(b.cell) {
                    let ring = r.expand(3.);
                    painter.rect_stroke(
                        r.expand(1.),
                        0.,
                        Stroke::new(2., Theme::blue()),
                        egui::StrokeKind::Outside,
                    );
                    rec.node(
                        || format!("{}.outline", path(b.cell)),
                        ring,
                        style(NodeStyle::new().border(Line::solid(2., Theme::blue()))),
                    );
                }
                let name = mem.cells.get(cell.name);
                let label = if let Some(n) = b.index {
                    scratch.clear();
                    let _ = write!(scratch, "{n}");
                    scratch.as_str()
                } else if name.starts_with("0x") && cell.source == engine::model::Source::Heap {
                    scratch.clear();
                    scratch.push_str(name);
                    scratch.make_ascii_lowercase();
                    scratch.as_str()
                } else {
                    name
                };
                if !label.is_empty()
                    && !b.hide_head
                    && b.name_rect.width() > 0.
                    && b.name_rect.height() > 0.
                {
                    let (font, color, lh) = if b.caption {
                        (FontSpec::mono(CAPTION_PX * k), Theme::ink_soft(), 15. * k)
                    } else {
                        (data, Theme::ink(), line_h)
                    };
                    let nr = at(b.name_rect);
                    let shown = fit(label, nr.width(), font.size);
                    let x = if b.index.is_some() {
                        nr.center().x - layout::advance(&shown) * font.size / 2.
                    } else {
                        nr.left()
                    };
                    css_text(
                        &painter,
                        Pos2::new(x, nr.top()),
                        &shown,
                        font,
                        0.,
                        lh,
                        color,
                        None,
                    );
                    if shown != label {
                        ui.interact(nr, Id::new(("long-name", b.cell)), Sense::hover())
                            .on_hover_text(label);
                    }
                    rec.node(
                        || format!("{}/label", path(b.cell)),
                        nr,
                        NodeStyle::new().text(&shown, font, color).opacity(op),
                    );
                }
                let value = mem.cells.get(cell.display_value);
                if b.char_box {
                    let font = FontSpec::mono(DATA_PX * k);
                    let w = layout::advance(value) * DATA_PX * k;
                    css_text(
                        &painter,
                        Pos2::new(r.center().x - w / 2., r.top() + 3. * k),
                        value,
                        font,
                        0.,
                        line_h,
                        Theme::ink(),
                        None,
                    );
                    rec.node(
                        || path(b.cell).to_owned(),
                        r,
                        style(node.text(value, font, Theme::ink())),
                    );
                    continue;
                }
                rec.node(|| path(b.cell).to_owned(), r, style(node));
                if let Some(tr) = b.type_rect {
                    let ty = if let Some(ty) = layout.type_name(b) {
                        ty
                    } else if !cell.pointer_type.is_empty() {
                        mem.cells.get(cell.pointer_type)
                    } else {
                        mem.cells
                            .get(cell.container_kind.or(cell.ty).unwrap_or_default())
                    };
                    let tr = at(tr);
                    let font = FontSpec::mono(TYPE_PX * k);
                    let shown = fit(ty, tr.width(), font.size);
                    css_text(
                        &painter,
                        tr.min,
                        &shown,
                        font,
                        0.,
                        line_h,
                        Theme::ink_soft(),
                        None,
                    );
                    if shown != ty {
                        ui.interact(tr, Id::new(("long-type", b.cell)), Sense::hover())
                            .on_hover_text(ty);
                    }
                    rec.node(
                        || format!("{}/type", path(b.cell)),
                        tr,
                        NodeStyle::new()
                            .text(&shown, font, Theme::ink_soft())
                            .opacity(op),
                    );
                }
                let full = layout.value(b);
                let vr = at(b.value_rect);
                let reference = cell.kind == Kind::Reference;
                let unknown = layout::bad_pointer(cell);
                let color = if pending(mem, cell) {
                    Theme::gutter()
                } else if unknown {
                    Theme::red()
                } else if reference {
                    Theme::blue()
                } else {
                    Theme::ink()
                };
                if !b.hide_head {
                    let wraps = reference || vr.height() > 1.5 * line_h;
                    let shown = if wraps {
                        std::borrow::Cow::Borrowed(full)
                    } else {
                        fit(full, vr.width(), data.size)
                    };
                    let x = if b.index.is_some() {
                        vr.center().x - layout::advance(&shown) * data.size / 2.
                    } else {
                        vr.left()
                    };
                    let clipped = painter.with_clip_rect(painter.clip_rect().intersect(r));
                    if b.clamped && wraps {
                        let per = ((vr.width() / (DATA_PX * k * 0.6)).floor() as usize).max(1);
                        let mut y = vr.top();
                        for text in layout::value_lines(full, per) {
                            css_text(
                                &clipped,
                                Pos2::new(x, y),
                                text,
                                data,
                                0.,
                                line_h,
                                color,
                                None,
                            );
                            y += line_h;
                        }
                    } else {
                        css_text(
                            &clipped,
                            Pos2::new(x, vr.top()),
                            &shown,
                            data,
                            0.,
                            line_h,
                            color,
                            None,
                        );
                    }
                    rec.node(
                        || format!("{}/value", path(b.cell)),
                        vr,
                        NodeStyle::new().text(&shown, data, color).opacity(op),
                    );
                    if reference && layout.destinations.contains_key(&b.cell) {
                        let resp = ui
                            .interact(
                                r,
                                Id::new(("inspect-pointer", mem.cells.get(cell.id))),
                                Sense::click(),
                            )
                            .on_hover_cursor(CursorIcon::PointingHand);
                        if resp.hovered() {
                            hover_cell = Some(b.cell);
                            resp.clone()
                                .on_hover_text_at_pointer(pointer_hint(mem, layout, b.cell));
                        }
                        if resp.clicked() {
                            if cell.is_reference {
                                action = Some(MemoryAction::Address(id_of(b.cell)));
                            } else {
                                clicked_cell = Some(b.cell);
                            }
                        }
                    } else if shown != full {
                        ui.interact(vr, Id::new(("full-value", b.cell)), Sense::hover())
                            .on_hover_text(full);
                    }
                }
                if let Some(p) = b.port {
                    let pr = at(p);
                    let mut node = NodeStyle::new();
                    if unknown {
                        painter.extend(egui::Shape::dashed_line(
                            &ring_points(pr.center(), pr.width() / 2. - 1.),
                            Stroke::new(2., Theme::red()),
                            2.,
                            2.,
                        ));
                        node = node.border(Line::dashed(2., Theme::red()));
                    } else {
                        painter.circle_filled(pr.center(), pr.width() / 2., Theme::blue());
                        node = node.fill(Theme::blue());
                    }
                    rec.node(|| format!("{}/port", path(b.cell)), pr, style(node));
                }
                if let Some(br) = b.badge {
                    let br = at(br);
                    let (text, hint) = match cell.heap_kind {
                        Some(engine::model::HeapKind::Min) => {
                            ("min-heap", "The smallest item is always on top")
                        }
                        Some(engine::model::HeapKind::Max) => {
                            ("max-heap", "The largest item is always on top")
                        }
                        _ => ("heap", "The item that comes first is always on top"),
                    };
                    ui.interact(br, Id::new(("heap-kind", b.cell)), Sense::hover())
                        .on_hover_text(hint);
                    let font = FontSpec::mono(BADGE_PX * k);
                    css_text(
                        &painter,
                        br.min + Vec2::new(5. * k, k),
                        text,
                        font,
                        0.,
                        br.height() - 2. * k,
                        Theme::ink_soft(),
                        None,
                    );
                    rec.node(
                        || format!("{}/badge", path(b.cell)),
                        br,
                        style(NodeStyle::new().text(text, font, Theme::ink_soft())),
                    );
                }
                if let Some((cr, kind)) = b.children {
                    let cr = at(cr);
                    if kind.rule() {
                        dots(&painter, cr.left_top(), cr.left_bottom());
                    }
                    rec.node(
                        || format!("{}/children", path(b.cell)),
                        cr,
                        style(NodeStyle::new()),
                    );
                }
            }
            for (n, g) in layout.glyphs.iter().enumerate() {
                let r = at(g.rect);
                if !painter.clip_rect().intersects(r) {
                    continue;
                }
                let mut painter = painter.clone();
                painter.multiply_opacity(g.opacity);
                let color = if g.faint {
                    Theme::gutter()
                } else {
                    Theme::ink_soft()
                };
                let font = FontSpec::mono(DATA_PX * k);
                css_text(&painter, r.min, g.text, font, 0., line_h, color, None);
                rec.node(
                    || format!("{}/{}[{n}]", path(g.cell), g.text.trim()),
                    r,
                    NodeStyle::new()
                        .text(g.text, font, color)
                        .opacity(g.opacity),
                );
            }
            // Chips off screen are neither painted nor hit-tested, as boxes.
            let visible = |r: ERect| painter.clip_rect().intersects(r.expand(4.));
            // Head chips and "more" chips.
            let chip_font = FontSpec::mono(CHIP_PX * k);
            let chip = |r: ERect,
                        id: Id,
                        label: &str,
                        color: Color32,
                        border: Color32,
                        opacity: f32,
                        hint: &str| {
                let mut painter = painter.clone();
                painter.multiply_opacity(opacity);
                let response = ui
                    .interact(r, id, Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                let color = if response.hovered() && color == Theme::ink_soft() {
                    Theme::ink()
                } else {
                    color
                };
                painter.rect_filled(r, 0., Theme::panel());
                if border == Theme::ink() {
                    crate::theme::dotted(&painter, r);
                } else {
                    crate::theme::dotted_in(&painter, r, border);
                }
                css_text(
                    &painter,
                    r.min + Vec2::new(7. * k, k),
                    label,
                    chip_font,
                    0.,
                    15.4 * k,
                    color,
                    None,
                );
                response.on_hover_text(hint).clicked()
            };
            for c in &layout.chips {
                let r = at(c.rect);
                if !visible(r) {
                    continue;
                }
                let color = if c.chip.on() {
                    Theme::blue()
                } else {
                    Theme::ink_soft()
                };
                let border = if c.chip.on() {
                    Theme::blue()
                } else {
                    Theme::ink()
                };
                let op = c.opacity;
                if chip(
                    r,
                    Id::new(("memory-chip", c.cell, c.chip.text())),
                    c.chip.text(),
                    color,
                    border,
                    op,
                    c.chip.hint(),
                ) {
                    action = Some(MemoryAction::Chip(c.cell, c.chip));
                }
                rec.node(
                    || format!("{}/chip", path(c.cell)),
                    r,
                    NodeStyle {
                        opacity: op,
                        ..NodeStyle::new()
                            .fill(Theme::panel())
                            .border(Line::dotted(border))
                            .text(c.chip.text(), chip_font, color)
                    },
                );
            }
            for m in &layout.more {
                let r = at(m.rect);
                if !visible(r) {
                    continue;
                }
                let text = m.text();
                let op = m.opacity;
                let mut hint = format!("Expand {text}");
                for &(_, j) in layout
                    .folded_targets
                    .iter()
                    .filter(|(owner, _)| *owner == m.cell)
                {
                    hint.push_str("\n");
                    hint.push_str(&layout.target_name(mem, j));
                }
                if chip(
                    r,
                    Id::new(("memory-more", m.cell)),
                    &text,
                    Theme::ink_soft(),
                    Theme::ink(),
                    op,
                    &hint,
                ) {
                    action = Some(MemoryAction::Expand(id_of(m.cell)));
                }
                rec.node(
                    || format!("{}/more", path(m.cell)),
                    r,
                    NodeStyle {
                        opacity: op,
                        ..NodeStyle::new()
                            .fill(Theme::panel())
                            .border(Line::dotted(Theme::ink()))
                            .text(&text, chip_font, Theme::ink_soft())
                    },
                );
            }

            for &j in &layout.pointed {
                if let Some(b) = layout.targets.get(&j) {
                    let r = at(*b);
                    painter.rect_stroke(r, 0., Stroke::new(2., Theme::blue()), StrokeKind::Inside);
                    rec.node(
                        || format!("{}/pointed", path(j)),
                        r,
                        NodeStyle::new().border(Line::solid(2., Theme::blue())),
                    );
                }
            }
            for m in &layout.marks {
                let r = at(m.rect);
                if !painter.clip_rect().intersects(r) {
                    continue;
                }
                let font = FontSpec::new(layout::MARK_PX * k, 700);
                css_text(
                    &painter,
                    r.min,
                    &m.text,
                    font,
                    0.,
                    r.height(),
                    Theme::blue(),
                    None,
                );
                rec.node(
                    || format!("{}/mark", path(m.cell)),
                    r,
                    NodeStyle::new().text(&m.text, font, Theme::blue()),
                );
            }
            for &(j, first, r) in &layout.row_labels {
                let r = at(r);
                if !painter.clip_rect().intersects(r) {
                    continue;
                }
                let label = mem.cells.get(mem.cells.cell(j).name);
                css_text(&painter, r.min, label, data, 0., line_h, Theme::ink(), None);
                rec.node(
                    || format!("{}/label[{first}]", path(j)),
                    r,
                    NodeStyle::new().text(label, data, Theme::ink()),
                );
            }
            for &(j, r) in &layout.addresses {
                let Some(Addr::Num(n)) = mem.cells.cell(j).address else {
                    continue;
                };
                let r = at(r);
                if !painter.clip_rect().intersects(r) {
                    continue;
                }
                scratch.clear();
                if let Some(index) = layout.strip_index(mem, j) {
                    let _ = write!(scratch, "[{index}] ");
                }
                let _ = write!(scratch, "{n:#x}");
                let address = scratch.as_str();
                let font = FontSpec::mono(TYPE_PX * k);
                css_text(
                    &painter,
                    r.min,
                    address,
                    font,
                    0.,
                    r.height(),
                    Theme::blue(),
                    None,
                );
                rec.node(
                    || format!("{}/address", path(j)),
                    r,
                    NodeStyle::new().text(address, font, Theme::blue()),
                );
            }
            // Pointer arrows, over everything.
            let scroll = layout::Point { x: -o.x, y: -o.y };
            let mut edges = layout::edges(layout, &mem.links, scroll);
            edges.retain_mut(|e| {
                if layout.implicit.contains(&e.from_cell)
                    && !selected
                        .as_ref()
                        .is_some_and(|s| s.from == mem.cells.get(mem.cells.cell(e.from_cell).id))
                    && clicked_cell != Some(e.from_cell)
                {
                    return false;
                }
                if let Some((d, clip)) = e
                    .to_cell
                    .and_then(|t| shape_scroll.get(layout.shape_alias.get(&t).unwrap_or(&t)))
                {
                    e.shape_offset(d.x, d.y);
                    return clip.contains(Pos2::new(e.to.x, e.to.y))
                        && clip.contains(Pos2::new(e.ctrl[2].x, e.ctrl[2].y));
                }
                true
            });
            let hovered = ui
                .input(|i| i.pointer.hover_pos())
                .filter(|&p| painter.clip_rect().contains(p))
                .and_then(|p| {
                    let point = layout::Point { x: p.x, y: p.y };
                    edges
                        .iter()
                        .filter(|e| e.resolved)
                        .map(|e| (layout::distance_to(e, point), e.from_cell))
                        .filter(|(d, _)| *d <= 6.)
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|(_, id)| id)
                });
            let is_selected = |e: &layout::Edge| {
                hover_cell == Some(e.from_cell)
                    || hovered == Some(e.from_cell)
                    || selected
                        .as_ref()
                        .is_some_and(|s| s.from == mem.cells.get(mem.cells.cell(e.from_cell).id))
            };
            if let Some(i) = hovered.filter(|_| hover_cell.is_none()) {
                response
                    .clone()
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text_at_pointer(pointer_hint(mem, layout, i));
            }
            super::connectors::paint(&painter, &edges, k, &is_selected);
            if rec.recording() {
                super::connectors::record(rec, &edges, k, &is_selected, |i| {
                    node_ids
                        .get(layout.shape_alias.get(&i).unwrap_or(&i))
                        .cloned()
                        .unwrap_or_else(|| path(i).to_owned())
                });
            }
            // A click on an arrow selects it; anywhere else clears it.
            if (response.clicked() || clicked_cell.is_some()) && action.is_none() {
                let next = clicked_cell.or(hovered).and_then(|i| {
                    Some(Selected {
                        step,
                        from: id_of(i),
                        to: id_of(*layout.destinations.get(&i)?),
                    })
                });
                ui.ctx().data_mut(|d| match next {
                    Some(s) => d.insert_temp(sel_key, s),
                    None => d.remove::<Selected>(sel_key),
                });
            }
            rec.clip(viewport);
        });
    action
}

fn ring_points(c: Pos2, r: f32) -> Vec<Pos2> {
    (0..=24)
        .map(|i| {
            let a = i as f32 / 24. * std::f32::consts::TAU;
            c + Vec2::new(a.cos(), a.sin()) * r
        })
        .collect()
}

/// Every cell's scene id: a path of visible labels from its frame (counted
/// from the bottom of the stack), `globals` or its heap position. A matrix
/// row has no box of its own; its index is a segment of its cells' ids.
pub fn cell_paths(mem: &VisualMemory) -> Vec<String> {
    cell_paths_hiding(mem, &|_| false)
}

/// [`cell_paths`], with heap positions counting only the cells drawn.
pub fn cell_paths_hiding(mem: &VisualMemory, hidden: &dyn Fn(u32) -> bool) -> Vec<String> {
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
    let named = |range: engine::model::CellRange, hide_internal: bool| {
        // Positions count only the cells the frame shows.
        let mut pos = 0;
        range
            .indices()
            .map(|j| j as u32)
            .filter(move |j| !hide_internal || mem.cells.cell(*j).internal != Some(true))
            .chain(
                range
                    .indices()
                    .map(|j| j as u32)
                    .filter(move |j| hide_internal && mem.cells.cell(*j).internal == Some(true)),
            )
            .map(move |j| {
                pos += 1;
                (pos - 1, j)
            })
            .collect::<Vec<_>>()
    };
    for (pos, j) in named(mem.globals, false) {
        let label = mem.cells.get(mem.cells.cell(j).name);
        walk(mem, j, format!("globals/{}", segment(label, pos)), &mut out)
    }
    for (k, f) in mem.frames.iter().enumerate() {
        let frame = format!("frame[{k}:{}]", mem.cells.get(f.name));
        for (pos, j) in named(f.cells, true) {
            let label = mem.cells.get(mem.cells.cell(j).name);
            walk(mem, j, format!("{frame}/{}", segment(label, pos)), &mut out)
        }
    }
    let mut k = 0;
    for (_, j) in named(mem.heap, false) {
        if hidden(j) {
            walk(mem, j, format!("heap[hidden {j}]"), &mut out);
            continue;
        }
        walk(mem, j, format!("heap[{k}]"), &mut out);
        k += 1;
    }
    out
}

fn path_of(ids: &Option<Vec<String>>, i: u32) -> &str {
    ids.as_ref().map_or("", |ids| ids[i as usize].as_str())
}
