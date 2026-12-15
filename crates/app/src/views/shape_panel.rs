use crate::theme::{dotted, Theme as T};
use eframe::egui::{self, Align2, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use engine::{
    analysis::shapes::{shapes_at, ShapeKind, ShapeModel},
    Session,
};
use layout::shape::{
    layout_shape, shape_node_width, ShapeEdge as LayoutEdge, ShapeKind as LayoutKind,
    ShapeModel as LayoutModel,
};

#[derive(Default)]
pub struct State {
    pub selected: Option<String>,
    pub zoom: f32,
    pub pan: egui::Vec2,
}

/// A terminal shape node's outline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerminalBorder {
    /// Drawn inside the node, in place of the dotted ink border.
    pub border: Stroke,
    /// Drawn outside the node.
    pub ring: Stroke,
}
/// The outline of a shape node, when it is not the dotted ink border.
/// `.shape-node-terminal` is `border-style: double` in `--blue` plus
/// `box-shadow: 0 0 0 2px var(--blue)`. At the 1px width the site gives the
/// border, a browser draws a double border as a single solid line, so it is
/// drawn solid here; the box-shadow is a 2px blue ring outside the node.
pub fn node_border(terminal: bool) -> Option<TerminalBorder> {
    terminal.then_some(TerminalBorder {
        border: Stroke::new(1., T::BLUE),
        ring: Stroke::new(2., T::BLUE),
    })
}
pub fn show(ui: &mut egui::Ui, s: &Session, step: usize, state: &mut State) {
    let shapes = shapes_at(s, step);
    if shapes.is_empty() {
        ui.label("No confirmed list, tree, or trie shapes at this step.");
        return;
    }
    if state.zoom <= 0. {
        state.zoom = 1.;
    }
    ui.horizontal(|ui| {
        if ui.button("−").clicked() {
            state.zoom = (state.zoom / 1.2).max(0.25);
        }
        if ui.button("+").clicked() {
            state.zoom = (state.zoom * 1.2).min(4.);
        }
        if ui.button("Reset").clicked() {
            state.zoom = 1.;
            state.pan = Vec2::ZERO;
        }
        if state.selected.is_some() && ui.button("Close  Esc").clicked() {
            state.selected = None;
        }
    });
    egui::ScrollArea::both()
        .id_salt("shape-panel")
        .show(ui, |ui| {
            for shape in &shapes {
                paint_shape(ui, shape, state);
            }
        });
}

fn paint_shape(ui: &mut egui::Ui, shape: &ShapeModel, state: &mut State) {
    let kind = match shape.kind {
        ShapeKind::List => LayoutKind::List,
        ShapeKind::Tree => LayoutKind::Tree,
        ShapeKind::Trie => LayoutKind::Trie,
    };
    let model = LayoutModel {
        kind,
        groups: shape.groups.clone(),
        edges: shape
            .edges
            .iter()
            .map(|e| LayoutEdge {
                from_id: e.from_id.clone(),
                to_id: e.to_id.clone(),
                slot: e.slot,
                cycle_back: e.cycle_back,
            })
            .collect(),
    };
    let geometry = layout_shape(&model, |id| {
        shape
            .nodes
            .iter()
            .find(|n| n.id == id)
            .map(|n| shape_node_width(&n.label))
            .unwrap_or(44.0)
    });
    let width = geometry.width.max(100.0) + 32.0;
    let height = geometry.height.max(30.0) + 54.0;
    ui.label(format!(
        "{} · {}",
        shape.type_name,
        match shape.kind {
            ShapeKind::List => "list",
            ShapeKind::Tree => "tree",
            ShapeKind::Trie => "trie",
        }
    ));
    let (canvas, response) = ui.allocate_exact_size(
        Vec2::new(
            (width * state.zoom).max(ui.available_width()),
            (height * state.zoom).max(150.),
        ),
        Sense::drag(),
    );
    state.pan += response.drag_delta();
    let painter = ui.painter_at(canvas);
    let origin = canvas.min + Vec2::new(16.0, 34.0) + state.pan;
    let zoom = if state.zoom <= 0.0 { 1.0 } else { state.zoom };
    for e in &shape.edges {
        if let (Some(a), Some(b)) = (geometry.pos.get(&e.from_id), geometry.pos.get(&e.to_id)) {
            let mut from = Pos2::new(
                origin.x + (a.x + a.w / 2.0) * zoom,
                origin.y + (a.y + 30.0) * zoom,
            );
            let mut to = Pos2::new(origin.x + (b.x + b.w / 2.0) * zoom, origin.y + b.y * zoom);
            if shape.kind == ShapeKind::List && !e.cycle_back {
                from = origin + Vec2::new((a.x + a.w) * zoom, (a.y + 15.) * zoom);
                to = origin + Vec2::new(b.x * zoom, (b.y + 15.) * zoom);
            }
            let col = T::BLUE;
            if e.cycle_back {
                painter.add(egui::Shape::line(
                    vec![
                        from,
                        Pos2::new(from.x, from.y + 13.0),
                        Pos2::new(to.x, to.y + 13.0),
                        to,
                    ],
                    Stroke::new(1.2, col),
                ));
            } else {
                painter.line_segment([from, to], Stroke::new(1.2, col));
                let delta = (to - from).normalized() * 9.;
                painter.arrow(to - delta, delta, Stroke::new(1.2, col));
            }
            if let Some(label) = &e.label {
                painter.text(
                    from.lerp(to, 0.5),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::monospace(11.0),
                    col,
                );
            }
        }
    }
    for n in &shape.nodes {
        if let Some(p) = geometry.pos.get(&n.id) {
            let r = Rect::from_min_size(
                Pos2::new(origin.x + p.x * zoom, origin.y + p.y * zoom),
                Vec2::new(p.w * zoom, 30.0 * zoom),
            );
            painter.rect_filled(r, 0.0, T::PANEL);
            match node_border(n.terminal) {
                Some(t) => {
                    painter.rect_stroke(r, 0.0, t.border, egui::StrokeKind::Inside);
                    painter.rect_stroke(r, 0.0, t.ring, egui::StrokeKind::Outside);
                }
                None => dotted(&painter, r),
            }
            painter.text(
                r.center(),
                Align2::CENTER_CENTER,
                &n.label,
                FontId::monospace(12.0 * zoom),
                T::INK,
            );
            let response = ui.interact(r, ui.id().with(&n.id), Sense::click());
            if response.clicked() {
                state.selected = Some(n.id.clone())
            }
            if state.selected.as_deref() == Some(&n.id) {
                painter.rect_stroke(
                    r.expand(2.0),
                    0.0,
                    Stroke::new(2.0, T::BLUE),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }
    if let Some(id) = &state.selected {
        if let Some(n) = shape.nodes.iter().find(|n| &n.id == id) {
            painter.text(
                Pos2::new(canvas.left() + 7.0, canvas.bottom() - 9.0),
                Align2::LEFT_BOTTOM,
                format!("{}  {}", n.label, n.address),
                FontId::monospace(11.0),
                T::INK_SOFT,
            );
        }
    }
}
