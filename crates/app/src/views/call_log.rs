//! Virtualized call log with per-invocation folding.

use crate::{
    theme::Theme,
    views::{call_tree::State, node_detail},
};
use eframe::egui::{self, Color32, FontId, RichText};
use engine::{
    analysis::calls::{
        count_descendants, final_label, is_collapsed, node_state, CallTreeNode, NodeState,
    },
    Session,
};

pub(super) fn show(ui: &mut egui::Ui, s: &Session, step: usize, state: &mut State) {
    let tree = s.call_tree();
    let mut rows = Vec::new();
    for root in &tree.roots {
        collect(root, step, &state.collapsed, &mut rows);
    }
    egui::ScrollArea::vertical()
        .id_salt("call-log-list")
        .show_rows(ui, 24.0, rows.len(), |ui, range| {
            for i in range {
                let (node, depth) = rows[i];
                ui.horizontal(|ui| {
                    ui.add_space((depth * 16) as f32);
                    if !node.children.is_empty() {
                        let collapsed = is_collapsed(node, step, &state.collapsed);
                        if ui.small_button(if collapsed { "+" } else { "-" }).clicked() {
                            state.collapsed.insert(node.id, !collapsed);
                        }
                        if collapsed {
                            ui.label(
                                RichText::new(format!("({} calls)", count_descendants(node)))
                                    .color(Theme::INK_SOFT)
                                    .monospace(),
                            );
                        }
                    } else {
                        ui.add_space(20.0);
                    }
                    let status = node_state(node, step);
                    let (fill, color) = match status {
                        NodeState::Current => (Some(Theme::YELLOW), Theme::INK),
                        // `.cl-future { opacity: 0.35 }`
                        NodeState::Future => (None, Theme::INK.gamma_multiply(0.35)),
                        NodeState::Returned => (None, Theme::INK_SOFT),
                        NodeState::OnStack => (None, Theme::INK),
                    };
                    let text = if status == NodeState::Returned {
                        final_label(node)
                    } else {
                        node.label.clone()
                    };
                    let response = ui.add(
                        egui::Button::new(
                            RichText::new(text)
                                .font(FontId::monospace(12.0))
                                .color(color),
                        )
                        .fill(fill.unwrap_or(Color32::TRANSPARENT))
                        .stroke(egui::Stroke::NONE),
                    );
                    if response.clicked() {
                        state.selected = Some(node.id);
                    }
                    if state.selected == Some(node.id) {
                        ui.painter().rect_stroke(
                            response.rect,
                            0.0,
                            egui::Stroke::new(1.0, Theme::BLUE),
                            egui::StrokeKind::Inside,
                        );
                    }
                });
            }
        });
    node_detail::show(ui.ctx(), s, step, state);
}

fn collect<'a>(
    n: &'a CallTreeNode,
    step: usize,
    collapsed: &std::collections::HashMap<usize, bool>,
    out: &mut Vec<(&'a CallTreeNode, usize)>,
) {
    out.push((n, n.depth));
    if !is_collapsed(n, step, collapsed) {
        for child in &n.children {
            collect(child, step, collapsed, out);
        }
    }
}
