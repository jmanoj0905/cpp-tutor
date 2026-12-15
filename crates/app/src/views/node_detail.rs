//! Invocation inspector popup shared by call tree and call log.

use crate::theme::Theme;
use eframe::egui::{self, RichText};
use engine::{
    analysis::calls::{
        final_label, inspect_variable, settled_entry_step, CallTreeNode, InspectedCell,
    },
    Session,
};

pub(super) fn show(
    ctx: &egui::Context,
    s: &Session,
    _step: usize,
    state: &mut super::call_tree::State,
) {
    let Some(id) = state.selected else { return };
    let Some(node) = s.call_tree().nodes.iter().find(|n| n.id == id) else {
        state.selected = None;
        return;
    };
    let mut open = true;
    egui::Window::new(final_label(node))
        .id(egui::Id::new(("call-detail", id)))
        .open(&mut open)
        .collapsible(false)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("called at step {}", node.enter_step + 1)).monospace(),
                );
                if let Some(exit) = node.exit_step {
                    ui.label(RichText::new(format!("returned at step {}", exit + 1)).monospace());
                }
            });
            ui.separator();
            for arg in &node.args {
                ui.horizontal(|ui| {
                    let expanded = state.expanded.contains(&arg.name);
                    if ui.selectable_label(expanded, &arg.name).clicked() {
                        if expanded {
                            state.expanded.remove(&arg.name);
                        } else {
                            state.expanded.insert(arg.name.clone());
                        }
                    }
                    ui.monospace(&arg.value);
                });
                if state.expanded.contains(&arg.name) {
                    let step = settled_entry_step(s, node);
                    if let Some(inspected) = inspect_variable(s, node, &arg.name, step) {
                        ui.label(
                            RichText::new(format!(
                                "at step {}{}",
                                inspected.step + 1,
                                if inspected.deref {
                                    " · dereferenced"
                                } else {
                                    ""
                                }
                            ))
                            .color(Theme::INK_SOFT)
                            .monospace(),
                        );
                        inspected_cell(ui, &inspected.cell, 0);
                    } else {
                        ui.label(
                            RichText::new("not recoverable")
                                .color(Theme::INK_SOFT)
                                .monospace(),
                        );
                    }
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("returns");
                ui.monospace(if node.exit_step.is_none() {
                    "not returned yet"
                } else {
                    node.return_value.as_deref().unwrap_or("?")
                });
            });
            ui.horizontal(|ui| {
                ui.label("frame");
                ui.monospace(&node.address);
            });
        });
    if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.selected = None;
    }
}

fn inspected_cell(ui: &mut egui::Ui, cell: &InspectedCell, depth: usize) {
    ui.horizontal(|ui| {
        ui.add_space((depth * 14) as f32);
        ui.label(RichText::new(&cell.name).color(Theme::BLUE).monospace());
        if let Some(ty) = &cell.ty {
            ui.label(RichText::new(ty).color(Theme::INK_SOFT).monospace());
        }
        ui.monospace(&cell.value);
    });
    for child in &cell.children {
        inspected_cell(ui, child, depth + 1);
    }
}

#[allow(dead_code)]
fn _assert_node_type(_: &CallTreeNode) {}
