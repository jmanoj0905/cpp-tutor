//! The site's `ShapePanel`, at the top of the heap pane: a confirmed list,
//! tree or trie drawn as a node-link diagram in place of its raw heap
//! cells. The head names the type and its node count and has a `raw` chip
//! (show the cells instead); a click on a node opens `.shape-detail` under
//! the canvas with the node's cell (no ports) and its allocation step.
//! Layout is `layout::memory`'s; this paints and records it.
use super::node_detail::close_button;
use crate::{
    scene::{FontSpec, Line, NodeStyle, SceneRecorder},
    theme::{css_text, dots, dotted, dotted_in, on_yellow, Theme as T},
};
use eframe::egui::{
    self, epaint::CubicBezierShape, pos2, vec2, Color32, CursorIcon, Id, Painter, Pos2,
    Rect as ERect, Sense, Shape, Stroke, Vec2,
};
use engine::{
    analysis::shapes::{Role, ShapeKind, ShapeModel},
    diff::ChangedSet,
    model::VisualMemory,
};
use layout::{shape::CYCLE_ARC_H, ShapeLayout};
use std::collections::HashMap;

/// What a click in a shape panel asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum ShapeAction {
    /// `raw`: show this type's heap cells instead.
    Raw(String),
    /// A node (by cell id) was clicked.
    Select(String),
    /// The detail's ×.
    Close,
    /// "▸ shape view off for … — restore".
    Restore,
}

/// Where a word ends: two ink lines round the node, 2px apart. Blue would
/// read as selected.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerminalBorder {
    pub border: Stroke,
    pub ring: Stroke,
}
pub fn node_border(terminal: bool) -> Option<TerminalBorder> {
    terminal.then_some(TerminalBorder {
        border: Stroke::new(1., T::ink()),
        ring: Stroke::new(1., T::ink()),
    })
}

/// `.shape-node-detached`.
pub const DETACHED: f32 = 0.55;

/// The arrow marker: `markerWidth=6` in stroke units, `refX=9` of a 10-unit
/// triangle, so the tip sits 0.6 past the line's end.
fn arrow(p: &Painter, from: Pos2, to: Pos2, w: f32, color: Color32) {
    let d = (to - from).normalized();
    if !d.is_finite() {
        return;
    }
    let s = 6. * w;
    let n = vec2(-d.y, d.x);
    let tip = to;
    let base = tip - d * s;
    p.add(Shape::convex_polygon(
        vec![tip, base + n * (s / 2.), base - n * (s / 2.)],
        color,
        Stroke::NONE,
    ));
}

#[allow(clippy::too_many_arguments)]
pub fn paint(
    ui: &mut egui::Ui,
    painter: &Painter,
    at: &dyn Fn(layout::Rect) -> ERect,
    shape: &ShapeModel,
    l: &ShapeLayout,
    mem: &VisualMemory,
    changes: &ChangedSet,
    selected: Option<&str>,
    steps: &str,
    step: usize,
    rec: &mut SceneRecorder,
) -> (Option<ShapeAction>, Vec2) {
    let mut action = None;
    let sid = format!("shapes[{}]", shape.type_name);
    let none = Line::NONE;
    let r = at(l.rect);
    painter.rect_filled(r, 0., T::panel());
    dotted(painter, r);
    rec.node(
        || sid.clone(),
        r,
        NodeStyle::new()
            .fill(T::panel())
            .border(Line::dotted(T::ink())),
    );
    let head = at(l.head);
    dots(
        painter,
        head.left_bottom() - vec2(0., 1.),
        head.right_bottom() - vec2(0., 1.),
    );
    rec.node(
        || format!("{sid}.head"),
        head,
        NodeStyle::new().sides(none, none, Line::dotted(T::ink()), none),
    );
    let z = l.zoom;
    let font = FontSpec::mono(12.);
    let title = format!("{} ×{}", shape.type_name, shape.nodes.len());
    let tr = at(l.title);
    css_text(painter, tr.min, &title, font, 0., 16., T::ink(), None);
    rec.node(
        || format!("{sid}.title"),
        tr,
        NodeStyle::new().text(&title, font, T::ink()),
    );
    // `raw` (`.cell-chip.shape-generic-toggle`).
    let raw = at(l.raw);
    let hit = ui
        .interact(
            raw,
            Id::new(("shape-raw", &shape.type_name)),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    let chip_font = FontSpec::mono(11.);
    let color = if hit.hovered() {
        T::ink()
    } else {
        T::ink_soft()
    };
    painter.rect_filled(raw, 0., T::panel());
    dotted(painter, raw);
    css_text(
        painter,
        raw.min + vec2(7., 1.),
        "raw",
        chip_font,
        0.,
        raw.height() - 2.,
        color,
        None,
    );
    rec.node(
        || format!("{sid}.raw"),
        raw,
        NodeStyle::new()
            .fill(T::panel())
            .border(Line::dotted(T::ink()))
            .text("raw", chip_font, T::ink_soft()),
    );
    if hit.clicked() {
        action = Some(ShapeAction::Raw(shape.type_name.clone()));
    }

    // The canvas, clipped to `.shape-scroll`.
    // `.shape-scroll { overflow: auto }`: the canvas scrolls inside it.
    let scroll = at(l.scroll);
    let content = vec2(l.content.0, l.content.1);
    // Keep the action visible: on a new step (or a change of the shape or
    // of what changed) scroll the just-changed node, else the first, into
    // view at the nearest edge (`scrollIntoView({block, inline: "nearest"})`).
    let index: HashMap<&str, u32> = (0..mem.cells.len() as u32)
        .map(|i| (mem.cells.get(mem.cells.cell(i).id), i))
        .collect();
    let changed = |id: &str| {
        index
            .get(id)
            .is_some_and(|i| changes.cells.contains(i) || changes.headers.contains(i))
    };
    let target = shape
        .nodes
        .iter()
        .position(|n| n.payload_ids.iter().any(|id| changed(id)))
        .or((!shape.nodes.is_empty()).then_some(0));
    let trigger = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        step.hash(&mut h);
        target.hash(&mut h);
        for n in &shape.nodes {
            n.id.hash(&mut h);
        }
        h.finish()
    };
    let memo = Id::new(("shape-follow", &shape.type_name));
    let (last, prev) = ui
        .data(|d| d.get_temp::<(u64, Vec2)>(memo))
        .unwrap_or((0, Vec2::ZERO));
    let to = (last != trigger)
        .then(|| {
            let i = target?;
            let (_, nr) = l.nodes.get(i)?;
            let n = at(*nr);
            let view = scroll.size();
            let (lo, hi) = (n.min - scroll.min, n.max - scroll.min);
            let near = |off: f32, lo: f32, hi: f32, view: f32, max: f32| {
                let off = if lo < off {
                    lo
                } else if hi > off + view {
                    hi - view
                } else {
                    off
                };
                off.clamp(0., max.max(0.))
            };
            let to = vec2(
                near(prev.x, lo.x, hi.x, view.x, content.x - view.x),
                near(prev.y, lo.y, hi.y, view.y, content.y - view.y),
            );
            (to != prev).then_some(to)
        })
        .flatten();
    let offset = super::panels::scroll_offset_to(
        ui,
        scroll,
        content,
        ("shape-scroll", &shape.type_name),
        to,
    );
    ui.data_mut(|d| d.insert_temp(memo, (trigger, offset)));
    let canvas = painter.with_clip_rect(scroll.intersect(painter.clip_rect()));
    let node_rect: HashMap<&str, ERect> = shape
        .nodes
        .iter()
        .zip(&l.nodes)
        .map(|(n, (_, r))| (n.id.as_str(), at(*r).translate(-offset)))
        .collect();
    // Each node's row and place in it, in a list.
    let place: HashMap<&str, (usize, usize)> = shape
        .groups
        .iter()
        .enumerate()
        .filter(|_| shape.kind == ShapeKind::List)
        .flat_map(|(r, row)| {
            row.iter()
                .enumerate()
                .map(move |(k, id)| (id.as_str(), (r, k)))
        })
        .collect();
    let small = FontSpec::mono(12. * z);
    let two_ways = shape.edges.iter().any(|e| e.role != Role::Next);
    for (i, e) in shape.edges.iter().enumerate() {
        let (Some(a), Some(b)) = (
            node_rect.get(e.from_id.as_str()),
            node_rect.get(e.to_id.as_str()),
        ) else {
            continue;
        };
        let hot = changed(&e.member_cell_id);
        let (w, color) = match e.role {
            _ if hot => (2., T::blue()),
            // The way back is fainter than the way on.
            Role::Prev => (1., T::ink_soft()),
            _ => (1., T::ink()),
        };
        let stroke = Stroke::new(w, color);
        let line = |rec: &mut SceneRecorder, p1: Pos2, p2: Pos2| {
            canvas.line_segment([p1, p2], stroke);
            arrow(&canvas, p1, p2, w, color);
            if (p2.x - p1.x).abs() > 0.01 && (p2.y - p1.y).abs() > 0.01 {
                rec.node(
                    || format!("{sid}.edge[{i}]"),
                    ERect::from_two_pos(p1, p2),
                    NodeStyle::new().border(Line::solid(w, color)),
                );
            }
        };
        let beside = match (place.get(e.from_id.as_str()), place.get(e.to_id.as_str())) {
            (Some(a), Some(b)) if a.0 == b.0 => Some(!layout::shape::passes(a.1, b.1)),
            _ => None,
        };
        // Into another row it goes straight there.
        let apart = a.top() != b.top() && beside.is_none() && !place.is_empty();
        if e.cycle_back && !apart || beside == Some(false) {
            let (x1, x2, y) = (a.center().x, b.center().x, a.bottom());
            let pts = [
                pos2(x1, y),
                pos2(x1, y + CYCLE_ARC_H),
                pos2(x2, y + CYCLE_ARC_H),
                pos2(x2, y),
            ];
            canvas.add(CubicBezierShape::from_points_stroke(
                pts,
                false,
                Color32::TRANSPARENT,
                stroke,
            ));
            arrow(&canvas, pts[2], pts[3], w, color);
            rec.node(
                || format!("{sid}.edge[{i}]"),
                ERect::from_min_max(
                    pos2(x1.min(x2), y),
                    pos2(x1.max(x2), y + 0.75 * CYCLE_ARC_H),
                ),
                NodeStyle::new().border(Line::solid(w, color)),
            );
        } else if beside == Some(true) {
            // Two between the same nodes run side by side.
            let y = a.center().y
                + match e.role {
                    _ if !two_ways => 0.,
                    Role::Next => -5.,
                    _ => 5.,
                };
            let onward = place[e.from_id.as_str()].1 < place[e.to_id.as_str()].1;
            let (from, to) = if onward {
                (pos2(a.right(), y), pos2(b.left(), y - a.top() + b.top()))
            } else {
                (pos2(a.left(), y), pos2(b.right(), y - a.top() + b.top()))
            };
            if a.top() == b.top() {
                canvas.line_segment([from, to], stroke);
                arrow(&canvas, from, to, w, color);
            } else {
                // The list goes on in the next line: around the end of one
                // and the start of the other.
                let side = if onward { 9. } else { -9. };
                let between = a.top().max(b.top()) - 9. - (y - a.center().y);
                let corners = [
                    from,
                    pos2(from.x + side, from.y),
                    pos2(from.x + side, between),
                    pos2(to.x - side, between),
                    pos2(to.x - side, to.y),
                    to,
                ];
                canvas.add(Shape::line(corners.to_vec(), stroke));
                arrow(&canvas, corners[4], to, w, color);
            }
        } else {
            // Two between the same nodes run side by side.
            let off = match e.role {
                _ if !two_ways || e.role == Role::Down => 0.,
                Role::Next => -8.,
                _ => 8.,
            };
            let (y1, y2) = if apart && b.top() < a.top() {
                (a.top(), b.bottom())
            } else {
                (a.bottom(), b.top())
            };
            let (p1, p2) = (pos2(a.center().x + off, y1), pos2(b.center().x + off, y2));
            line(rec, p1, p2);
            if let Some(label) = &e.label {
                // `<text x=mid y=mid dx=4 dy=-2>`: the baseline sits 2 above
                // the midpoint, the text 4 right of it.
                let mid = pos2((p1.x + p2.x) / 2. + 4., (p1.y + p2.y) / 2. - 2.);
                let lr = ERect::from_min_size(
                    pos2(mid.x, mid.y - 12. * z),
                    vec2(layout::advance(label) * 12. * z, 16. * z),
                );
                // `paint-order: stroke` with a 3px panel stroke: a halo.
                canvas.rect_filled(lr.shrink2(vec2(0., 2.)), 0., T::panel());
                css_text(
                    &canvas,
                    lr.min,
                    label,
                    small,
                    0.,
                    16. * z,
                    T::ink_soft(),
                    None,
                );
                rec.node(
                    || format!("{sid}.edge[{i}].label"),
                    lr,
                    NodeStyle::new().text(label, small, T::ink_soft()),
                );
            }
        }
    }
    for (i, n) in shape.nodes.iter().enumerate() {
        let Some(&nr) = node_rect.get(n.id.as_str()) else {
            continue;
        };
        let mut p = canvas.clone();
        let opacity = if shape.detached.contains(&n.id) {
            DETACHED
        } else {
            1.
        };
        p.multiply_opacity(opacity);
        let hot = n.payload_ids.iter().any(|id| changed(id));
        let (fill, ink, link) = if hot {
            (T::yellow(), on_yellow(T::ink()), on_yellow(T::blue()))
        } else {
            (T::panel(), T::ink(), T::blue())
        };
        p.rect_filled(nr, 0., fill);
        let border = match node_border(n.terminal) {
            Some(t) => {
                p.rect_stroke(nr, 0., t.border, egui::StrokeKind::Inside);
                p.rect_stroke(nr.expand(2.), 0., t.ring, egui::StrokeKind::Outside);
                Line::solid(1., T::ink())
            }
            None => {
                dotted_in(&p, nr, T::ink());
                Line::dotted(T::ink())
            }
        };
        let w = layout::advance(&n.label) * 12. * z;
        css_text(
            &p,
            pos2(nr.center().x - w / 2., nr.top() + 5. * z),
            &n.label,
            small,
            0.,
            16. * z,
            ink,
            None,
        );
        let id = format!("{sid}.node[{i}]");
        rec.node(
            || id.clone(),
            nr,
            NodeStyle::new()
                .fill(fill)
                .border(border)
                .text(&n.label, small, ink)
                .opacity(opacity),
        );
        let address = n.address.to_ascii_lowercase();
        let addr = ERect::from_min_size(
            pos2(
                nr.center().x - 3. * z * address.len() as f32,
                nr.top() + 22. * z,
            ),
            vec2(6. * z * address.len() as f32, 15. * z),
        );
        let mono = FontSpec::mono(10. * z);
        css_text(&p, addr.min, &address, mono, 0., 15. * z, link, None);
        rec.node(
            || format!("{id}.address"),
            addr,
            NodeStyle::new().text(&address, mono, link).opacity(opacity),
        );
        if selected == Some(n.id.as_str()) {
            // `outline: 2px solid; outline-offset: -1px`.
            let o = nr.expand(1.);
            p.rect_stroke(o, 0., Stroke::new(2., T::blue()), egui::StrokeKind::Inside);
            rec.node(
                || format!("{id}.outline"),
                o,
                NodeStyle::new()
                    .border(Line::solid(2., T::blue()))
                    .opacity(opacity),
            );
        }
        if !nr.intersects(scroll) {
            continue;
        }
        let hit = ui
            .interact(
                nr.intersect(scroll),
                Id::new(("shape-node", &n.id)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(if n.terminal {
                "A word ends here. Click to inspect this object"
            } else {
                "Inspect this object"
            });
        if hit.clicked() {
            action = Some(ShapeAction::Select(n.id.clone()));
        }
    }

    if let Some(d) = &l.detail {
        let dr = at(d.rect);
        dots(painter, dr.left_top(), dr.right_top());
        rec.node(
            || format!("{sid}.detail"),
            dr,
            NodeStyle::new().sides(Line::dotted(T::ink()), none, none, none),
        );
        let title = selected
            .and_then(|s| shape.nodes.iter().find(|n| n.id == s))
            .map(|n| format!("{} @ {}", shape.type_name, n.address.to_lowercase()))
            .unwrap_or_default();
        let tr = at(d.title);
        css_text(
            painter,
            tr.min + vec2(0., 1.4),
            &title,
            font,
            0.,
            16.,
            T::ink(),
            None,
        );
        rec.node(
            || format!("{sid}.detail.title"),
            tr,
            NodeStyle::new().text(&title, font, T::ink()),
        );
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(dr));
        if close_button(&mut ui, rec, format!("{sid}.detail.close"), at(d.close), 0) {
            action = Some(ShapeAction::Close);
        }
        let sr = at(d.steps);
        css_text(painter, sr.min, steps, font, 0., 16., T::ink_soft(), None);
        rec.node(
            || format!("{sid}.detail.steps"),
            sr,
            NodeStyle::new().text(steps, font, T::ink_soft()),
        );
    }
    (action, offset)
}
