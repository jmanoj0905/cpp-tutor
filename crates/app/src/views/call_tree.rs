//! Call-tree canvas. Selection is invocation-based and remains stable while stepping.

use crate::{
    theme::Theme,
    views::{call_log, node_detail},
};
use eframe::egui::{self, FontId, Id, Pos2, Rect, Sense, Stroke, Vec2};
use engine::{
    analysis::calls::{final_label, node_state, CallTreeNode, NodeState},
    Session,
};
use layout::tree::{layout_tree, node_width, Camera, Node, NODE_H};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct State {
    pub camera: Camera,
    pub selected: Option<usize>,
    pub collapsed: HashMap<usize, bool>,
    pub expanded: HashSet<String>,
}

impl State {
    /// Close an invocation detail popup if one is open. Returns whether Esc
    /// should be consumed by the caller.
    pub fn close_detail(&mut self) -> bool {
        self.selected.take().is_some()
    }
}

pub fn show(ui: &mut egui::Ui, s: &Session, step: usize, state: &mut State, log: bool) {
    if log {
        call_log::show(ui, s, step, state);
        return;
    }
    let tree = s.call_tree();
    if tree.nodes.is_empty() {
        ui.centered_and_justified(|ui| {
            ui.label("No calls in this trace");
        });
        return;
    }
    let roots: Vec<_> = tree.roots.iter().map(|n| layout_node(n)).collect();
    let pos = layout_tree(&roots);
    ui.horizontal(|ui| {
        let center = ui.available_width() / 2.;
        for (name, factor) in [("−", 0.8), ("+", 1.25)] {
            if ui.button(name).clicked() {
                state.camera = state.camera.zoom_at(factor, center, 0.);
            }
        }
        if ui.button("Fit").clicked() {
            let w = pos.values().map(|p| p.x + p.w / 2.).fold(1., f32::max);
            let h = pos.values().map(|p| p.y + NODE_H).fold(1., f32::max);
            state.camera = Camera::fit(
                layout::tree::Rect { x: 0., y: 0., w, h },
                layout::tree::Size {
                    w: ui.max_rect().width(),
                    h: ui.max_rect().height(),
                },
                16.,
            );
        }
    });
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::drag());
    if response.dragged() {
        let delta = ui.input(|i| i.pointer.delta());
        state.camera = state.camera.pan(delta.x, delta.y);
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            let at = ui.input(|i| i.pointer.hover_pos()).unwrap_or(rect.center()) - rect.min;
            state.camera =
                state
                    .camera
                    .zoom_at(if scroll > 0.0 { 1.15 } else { 1.0 / 1.15 }, at.x, at.y);
        }
    }
    let painter = ui.painter_at(rect);
    let mut current = None;
    for node in &tree.nodes {
        if node_state(node, step) == NodeState::Current {
            current = Some(node.id);
            break;
        }
    }
    if let Some(id) = current {
        if let Some(p) = pos.get(&id) {
            let viewport = rect.size();
            state.camera = state.camera.follow_if_offscreen(
                layout::tree::Rect {
                    x: p.x - p.w / 2.0,
                    y: p.y,
                    w: p.w,
                    h: NODE_H,
                },
                layout::tree::Size {
                    w: viewport.x,
                    h: viewport.y,
                },
                24.0,
            );
        }
    }
    for parent in &tree.nodes {
        let Some(a) = pos.get(&parent.id) else {
            continue;
        };
        for n in &parent.children {
            let Some(b) = pos.get(&n.id) else { continue };
            painter.line_segment(
                [
                    screen(rect, state.camera, Pos2::new(a.x, a.y + NODE_H)),
                    screen(rect, state.camera, Pos2::new(b.x, b.y)),
                ],
                Stroke::new(
                    1.,
                    // `.ct-edge-future { opacity: 0.25 }`
                    if step < n.enter_step {
                        Theme::INK_SOFT.gamma_multiply(0.25)
                    } else {
                        Theme::INK_SOFT
                    },
                ),
            );
        }
    }
    // `.ct-future { opacity: 0.25 }`
    let future_ink = Theme::INK.gamma_multiply(0.25);
    for n in &tree.nodes {
        let Some(p) = pos.get(&n.id) else { continue };
        let world = Rect::from_min_size(Pos2::new(p.x - p.w / 2.0, p.y), Vec2::new(p.w, NODE_H));
        let r = world_to_screen(rect, state.camera, world);
        if !rect.intersects(r) {
            continue;
        }
        let status = node_state(n, step);
        let selected = state.selected == Some(n.id);
        let current = status == NodeState::Current;
        let future = status == NodeState::Future;
        let fill = if current {
            Theme::YELLOW
        } else if selected {
            Theme::BLUE_PALE
        } else {
            Theme::PANEL
        };
        painter.rect_filled(r, 0.0, fill);
        if !selected && !future {
            crate::theme::dotted(&painter, r);
        } else {
            painter.rect_stroke(
                r,
                0.0,
                Stroke::new(
                    if selected { 2.0 } else { 1.0 },
                    if future { future_ink } else { Theme::INK },
                ),
                egui::StrokeKind::Inside,
            );
        }
        let text = if status == NodeState::Returned {
            final_label(n)
        } else {
            n.label.clone()
        };
        painter.text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            trim(&text),
            FontId::monospace(12.0 * state.camera.zoom),
            if future { future_ink } else { Theme::INK },
        );
        let response = ui.interact(r, Id::new(("call-tree-node", n.id)), Sense::click());
        if response.clicked() {
            state.selected = Some(n.id);
        }
    }
    node_detail::show(ui.ctx(), s, step, state);
}

fn layout_node(n: &CallTreeNode) -> Node {
    let label = trim(&final_label(n));
    Node {
        id: n.id,
        width: node_width(&label),
        children: n.children.iter().map(|child| layout_node(child)).collect(),
    }
}

fn screen(canvas: Rect, c: Camera, p: Pos2) -> Pos2 {
    Pos2::new(
        canvas.left() + (p.x - c.x) * c.zoom,
        canvas.top() + (p.y - c.y) * c.zoom,
    )
}
fn world_to_screen(canvas: Rect, c: Camera, r: Rect) -> Rect {
    Rect::from_min_max(screen(canvas, c, r.min), screen(canvas, c, r.max))
}
fn trim(s: &str) -> String {
    if s.chars().count() > 32 {
        format!("{}…", s.chars().take(31).collect::<String>())
    } else {
        s.to_owned()
    }
}
