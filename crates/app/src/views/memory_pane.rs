//! The Memory tab: the site's `MemoryView` (stack | heap panes, frames,
//! cells, chips and pointer arrows), painted from `layout::layout_memory`.
use crate::{
    scene::{segment, FontSpec, Line, NodeStyle, SceneRecorder},
    theme::{css_text, dots, Theme},
};
use eframe::egui::{self, Color32, CursorIcon, Id, Pos2, Rect as ERect, Sense, Stroke, Vec2};
use engine::model::{Kind, VisualMemory};
use layout::{
    Border, Chip, MemoryLayout, Rect, BADGE_PX, CAPTION_PX, CHIP_PX, DATA_PX, TITLE_PX,
    TITLE_SPACING, TYPE_PX,
};

/// What a click in the memory pane asks the app to do.
#[derive(Debug, Clone, PartialEq)]
pub enum MemoryAction {
    /// A head chip on the cell at this arena index.
    Chip(u32, Chip),
    /// "… N more" / "show N chars" on this cell id.
    Expand(String),
    /// "▸ N internals" on this frame id.
    Internals(String),
    /// The stack/heap divider: a new share, or `None` (double click) for
    /// half and half.
    Split(Option<f32>),
    /// A click in a shape panel.
    Shape(super::shape_panel::ShapeAction),
    /// A click in a DP panel.
    Dp(super::dp_panel::DpAction),
    /// "▸ DP view off for … — restore".
    DpRestore,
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
    /// The DP restore row's text.
    pub dp_off: String,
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
            dots(
                &painter,
                stack.right_top() - Vec2::new(1., 0.),
                stack.right_bottom() - Vec2::new(1., 0.),
            );
            let none = Line::NONE;
            rec.node(
                || "stack".into(),
                stack,
                NodeStyle::new().sides(none, Line::dotted(Theme::INK), none, none),
            );
            rec.node(|| "heap".into(), at(layout.heap.rect), NodeStyle::new());
            let title = FontSpec::new(TITLE_PX * k, 700);
            for (id, text, r) in [
                ("stack.title", "STACK", layout.stack.title_rect),
                ("heap.title", "HEAP", layout.heap.title_rect),
            ] {
                let r = at(r);
                css_text(
                    &painter,
                    r.min,
                    text,
                    title,
                    TITLE_SPACING * k,
                    r.height(),
                    Theme::INK_SOFT,
                    None,
                );
                rec.node(
                    || id.into(),
                    r,
                    NodeStyle::new().text(text, title, Theme::INK_SOFT),
                );
            }
            let divider = at(layout.divider);
            rec.node(|| "divider.memory".into(), divider, NodeStyle::new());
            let grip = ui
                .interact(divider, Id::new("memory-divider"), Sense::click_and_drag())
                .on_hover_cursor(CursorIcon::ResizeHorizontal);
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

            // Frames: the globals box first, then main upwards.
            let header_font = FontSpec::new(TITLE_PX * k, 700);
            for f in &layout.frames {
                let r = at(f.rect);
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
                        Stroke::new(1., Theme::BLUE),
                        egui::StrokeKind::Inside,
                    );
                    Line::solid(1., Theme::BLUE)
                } else {
                    crate::theme::dotted(&painter, r);
                    Line::dotted(Theme::INK)
                };
                rec.node(|| fid.clone(), r, NodeStyle::new().border(border));
                let head = at(f.title_rect);
                dots(
                    &painter,
                    head.left_bottom() - Vec2::new(0., 1.),
                    head.right_bottom() - Vec2::new(0., 1.),
                );
                let label = name.to_uppercase();
                css_text(
                    &painter,
                    head.min + Vec2::new(8. * k, 4. * k),
                    &label,
                    header_font,
                    0.,
                    TITLE_PX * 1.5 * k,
                    Theme::BLUE,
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
                    NodeStyle::new()
                        .sides(none, none, Line::dotted(Theme::INK), none)
                        .text(&label, header_font, Theme::BLUE),
                );
                if let Some(row) = f.internals {
                    let rr = at(row.rect);
                    let text = row.text();
                    let font = FontSpec::mono(TITLE_PX * k);
                    let hovered = ui
                        .interact(rr, Id::new(("internals", &fid)), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    let color = if hovered.hovered() {
                        Theme::INK
                    } else {
                        Theme::INK_SOFT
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
                        NodeStyle::new().text(&text, font, Theme::INK_SOFT),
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
            let mut shape_scroll: std::collections::HashMap<u32, Vec2> = Default::default();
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
                if offset != Vec2::ZERO {
                    shape_scroll.extend(l.nodes.iter().map(|n| (n.0, offset)));
                }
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
                    Theme::INK
                } else {
                    Theme::INK_SOFT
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
                    NodeStyle::new().text(text, font, Theme::INK_SOFT),
                );
                if hit.clicked() {
                    action = Some(MemoryAction::Shape(
                        super::shape_panel::ShapeAction::Restore,
                    ));
                }
            }
            if let Some(row) = layout.dp_off {
                let rr = at(row);
                let font = FontSpec::mono(TITLE_PX * k);
                let hit = ui
                    .interact(rr, Id::new("dp-restore"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                let color = if hit.hovered() {
                    Theme::INK
                } else {
                    Theme::INK_SOFT
                };
                let text = &sv.dp_off;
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
                    || "stack.dp-off".into(),
                    rr,
                    NodeStyle::new().text(text, font, Theme::INK_SOFT),
                );
                if hit.clicked() {
                    action = Some(MemoryAction::DpRestore);
                }
            }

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
                    painter.rect_filled(r, 0., Theme::CHANGED);
                    painter.rect_filled(
                        ERect::from_min_size(r.min, Vec2::new(2., r.height())),
                        0.,
                        Theme::YELLOW,
                    );
                    node = node.fill(Theme::CHANGED);
                    rec.node(
                        || format!("{}.inset", path(b.cell)),
                        ERect::from_min_size(r.min, Vec2::new(2., r.height())),
                        style(NodeStyle::new().fill(Theme::YELLOW)),
                    );
                }
                match b.border {
                    Border::All => {
                        crate::theme::dotted(&painter, r);
                        node = node.border(Line::dotted(Theme::INK));
                    }
                    Border::Bottom => {
                        dots(
                            &painter,
                            r.left_bottom() - Vec2::new(0., 1.),
                            r.right_bottom() - Vec2::new(0., 1.),
                        );
                        node = node.sides(none, none, Line::dotted(Theme::INK), none);
                    }
                    Border::None => {}
                }
                if picked(b.cell) {
                    let ring = r.expand(3.);
                    painter.rect_stroke(
                        r.expand(1.),
                        0.,
                        Stroke::new(2., Theme::BLUE),
                        egui::StrokeKind::Outside,
                    );
                    rec.node(
                        || format!("{}.outline", path(b.cell)),
                        ring,
                        style(NodeStyle::new().border(Line::solid(2., Theme::BLUE))),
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
                        Theme::INK,
                        None,
                    );
                    rec.node(
                        || path(b.cell).to_owned(),
                        r,
                        style(node.text(value, font, Theme::INK)),
                    );
                    continue;
                }
                rec.node(|| path(b.cell).to_owned(), r, style(node));
                let name = mem.cells.get(cell.name);
                if !name.is_empty() {
                    let (font, color, lh) = if b.caption {
                        (FontSpec::new(CAPTION_PX * k, 700), Theme::INK_SOFT, 15. * k)
                    } else {
                        (data, Theme::INK, line_h)
                    };
                    let nr = at(b.name_rect);
                    css_text(&painter, nr.min, name, font, 0., lh, color, None);
                    rec.node(
                        || format!("{}/label", path(b.cell)),
                        nr,
                        style(NodeStyle::new().text(name, font, color)),
                    );
                }
                if let (Some(tr), Some(ty)) = (b.type_rect, cell.ty) {
                    let ty = mem.cells.get(ty);
                    let tr = at(tr);
                    crate::theme::dotted(&painter, tr);
                    let font = FontSpec::mono(TYPE_PX * k);
                    let lines = layout::wrap_lines(ty, tr.width() - 10. * k, TYPE_PX * k);
                    let chars: Vec<char> = ty.chars().collect();
                    for (n, l) in lines.iter().enumerate() {
                        let s: String = chars[l.clone()].iter().collect();
                        css_text(
                            &painter,
                            tr.min + Vec2::new(5. * k, k + n as f32 * 15. * k),
                            &s,
                            font,
                            0.,
                            15. * k,
                            Theme::INK_SOFT,
                            None,
                        );
                    }
                    rec.node(
                        || format!("{}/type", path(b.cell)),
                        tr,
                        style(NodeStyle::new().border(Line::dotted(Theme::INK)).text(
                            ty,
                            font,
                            Theme::INK_SOFT,
                        )),
                    );
                }
                // The value: display value, then the dimmed note.
                let (full, shown) = layout::value_text(mem, cell);
                let vr = at(b.value_rect);
                let reference = cell.kind == Kind::Reference;
                let color = if reference && cell.unresolved == Some(true) {
                    Theme::RED
                } else if reference {
                    Theme::BLUE
                } else {
                    Theme::INK
                };
                let port_w = if b.port.is_some() { 15. * k } else { 0. };
                let chars: Vec<char> = full.chars().collect();
                let lines: Vec<std::ops::Range<usize>> = if b.clamped || chars.is_empty() {
                    std::iter::once(0..chars.len()).collect()
                } else {
                    layout::wrap_lines(&full, vr.width() - port_w, DATA_PX * k)
                };
                let note_font = FontSpec::mono(DATA_PX * k);
                for (n, l) in lines.iter().enumerate() {
                    let y = vr.top() + n as f32 * line_h;
                    let main_end = l.end.min(shown).max(l.start);
                    let a: String = chars[l.start..main_end].iter().collect();
                    let x = vr.left();
                    if !a.is_empty() {
                        css_text(&painter, Pos2::new(x, y), &a, data, 0., line_h, color, None);
                    }
                    if l.end > main_end {
                        let b2: String = chars[main_end..l.end].iter().collect();
                        let dx = layout::advance(&a) * DATA_PX * k;
                        css_text(
                            &painter,
                            Pos2::new(x + dx, y),
                            &b2,
                            note_font,
                            0.,
                            line_h,
                            Theme::INK_SOFT,
                            None,
                        );
                    }
                }
                rec.node(
                    || format!("{}/value", path(b.cell)),
                    vr,
                    style(NodeStyle::new().text(&full, data, color)),
                );
                if let Some(p) = b.port {
                    let pr = at(p);
                    let mut node = NodeStyle::new();
                    if cell.unresolved == Some(true) {
                        painter.extend(egui::Shape::dashed_line(
                            &ring_points(pr.center(), pr.width() / 2. - 1.),
                            Stroke::new(2., Theme::RED),
                            2.,
                            2.,
                        ));
                        node = node.border(Line::dashed(2., Theme::RED));
                    } else {
                        painter.circle_filled(pr.center(), pr.width() / 2., Theme::BLUE);
                        node = node.fill(Theme::BLUE);
                    }
                    rec.node(|| format!("{}/port", path(b.cell)), pr, style(node));
                }
                if let Some(br) = b.badge {
                    let br = at(br);
                    crate::theme::dotted(&painter, br);
                    let text = match cell.heap_kind {
                        Some(engine::model::HeapKind::Min) => "min-heap",
                        Some(engine::model::HeapKind::Max) => "max-heap",
                        _ => "heap",
                    };
                    let font = FontSpec::mono(BADGE_PX * k);
                    css_text(
                        &painter,
                        br.min + Vec2::new(5. * k, k),
                        text,
                        font,
                        0.,
                        br.height() - 2. * k,
                        Theme::INK_SOFT,
                        None,
                    );
                    rec.node(
                        || format!("{}/badge", path(b.cell)),
                        br,
                        style(NodeStyle::new().border(Line::dotted(Theme::INK)).text(
                            text,
                            font,
                            Theme::INK_SOFT,
                        )),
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
            // Chips off screen are neither painted nor hit-tested, as boxes.
            let visible = |r: ERect| painter.clip_rect().intersects(r.expand(4.));
            // Head chips and "more" chips.
            let chip_font = FontSpec::mono(CHIP_PX * k);
            let chip =
                |r: ERect, id: Id, label: &str, color: Color32, border: Color32, opacity: f32| {
                    let mut painter = painter.clone();
                    painter.multiply_opacity(opacity);
                    let response = ui
                        .interact(r, id, Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    let color = if response.hovered() && color == Theme::INK_SOFT {
                        Theme::INK
                    } else {
                        color
                    };
                    painter.rect_filled(r, 0., Theme::PANEL);
                    if border == Theme::INK {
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
                        r.height() - 2. * k,
                        color,
                        None,
                    );
                    response.clicked()
                };
            for c in &layout.chips {
                let r = at(c.rect);
                if !visible(r) {
                    continue;
                }
                let color = if c.chip.on() || c.chip == Chip::Dp {
                    Theme::BLUE
                } else {
                    Theme::INK_SOFT
                };
                let border = if c.chip.on() { Theme::BLUE } else { Theme::INK };
                let op = c.opacity;
                if chip(
                    r,
                    Id::new(("memory-chip", c.cell, c.chip.text())),
                    c.chip.text(),
                    color,
                    border,
                    op,
                ) {
                    action = Some(MemoryAction::Chip(c.cell, c.chip));
                }
                rec.node(
                    || format!("{}/chip", path(c.cell)),
                    r,
                    NodeStyle {
                        opacity: op,
                        ..NodeStyle::new()
                            .fill(Theme::PANEL)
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
                if chip(
                    r,
                    Id::new(("memory-more", m.cell)),
                    &text,
                    Theme::INK_SOFT,
                    Theme::INK,
                    op,
                ) {
                    action = Some(MemoryAction::Expand(id_of(m.cell)));
                }
                rec.node(
                    || format!("{}/more", path(m.cell)),
                    r,
                    NodeStyle {
                        opacity: op,
                        ..NodeStyle::new()
                            .fill(Theme::PANEL)
                            .border(Line::dotted(Theme::INK))
                            .text(&text, chip_font, Theme::INK_SOFT)
                    },
                );
            }

            // Pointer arrows, over everything.
            let scroll = layout::Point { x: -o.x, y: -o.y };
            let mut edges = layout::edges(layout, &mem.links, scroll);
            // An arrow into a scrolled shape follows its node.
            for e in &mut edges {
                if let Some(d) = e.to_cell.and_then(|t| shape_scroll.get(&t)) {
                    e.to = layout::Point {
                        x: e.to.x - d.x,
                        y: e.to.y - d.y,
                    };
                    let c = layout::bezier(e.from, e.to);
                    e.ctrl = [c[1], c[2]];
                }
            }
            let is_selected = |e: &layout::Edge| {
                selected.as_ref().is_some_and(|s| {
                    e.to_cell
                        .is_some_and(|t| s.from == id_of(e.from_cell) && s.to == id_of(t))
                })
            };
            super::connectors::paint(&painter, &edges, k, &is_selected);
            if rec.recording() {
                super::connectors::record(rec, &edges, k, &is_selected, |i| {
                    node_ids
                        .get(&i)
                        .cloned()
                        .unwrap_or_else(|| path(i).to_owned())
                });
            }
            // A click on an arrow selects it; anywhere else clears it.
            if response.clicked() && action.is_none() {
                let at = response
                    .interact_pointer_pos()
                    .map(|p| layout::Point { x: p.x, y: p.y });
                let hit = at.and_then(|p| {
                    edges
                        .iter()
                        .filter(|e| e.resolved)
                        .map(|e| (layout::distance_to(e, p), e))
                        .filter(|(d, _)| *d <= 7.)
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|(_, e)| e)
                });
                let next = hit.map(|e| Selected {
                    step,
                    from: id_of(e.from_cell),
                    to: e.to_cell.map(id_of).unwrap_or_default(),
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
