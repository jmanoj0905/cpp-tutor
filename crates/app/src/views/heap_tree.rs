//! The queue's logical children are the array backing the heap. Never sort them.
use crate::theme::{dotted, Theme as T};
use eframe::egui::*;
use engine::{analysis::heap_tree::heap_trees, diff::ChangedSet, model::VisualMemory};
use layout::heap_tree::layout_heap_tree;

fn label(m: &VisualMemory, i: usize) -> String {
    let cell = m.cells.cell(i as u32);
    if let Some(range) = cell.children.filter(|r| r.len > 0) {
        return format!(
            "({})",
            range
                .indices()
                .map(|j| label(m, j))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    m.cells.get(cell.display_value).to_owned()
}
pub fn show(ui: &mut Ui, m: &VisualMemory, changes: &ChangedSet, filter: Option<&str>) {
    let mut found = false;
    ScrollArea::both().id_salt("heap-scroll").show(ui, |ui| {
        for (id, heap) in heap_trees(m) {
            let c = m.cells.cell(id as u32);
            if filter.is_some_and(|f| f != m.cells.get(c.id)) {
                continue;
            }
            found = true;
            ui.monospace(format!(
                "{}   priority_queue   ·   {} elements",
                m.cells.get(c.name),
                heap.nodes.len()
            ));
            let labels: Vec<_> = heap
                .nodes
                .iter()
                .map(|n| format!("[{}]  {}", n.index, label(m, n.cell)))
                .collect();
            let font = FontId::monospace(12.);
            let sizes: Vec<_> = labels
                .iter()
                .map(|t| {
                    (
                        ui.painter()
                            .layout_no_wrap(t.clone(), font.clone(), T::INK)
                            .size()
                            .x
                            + 18.,
                        30.,
                    )
                })
                .collect();
            let g = layout_heap_tree(&sizes, 16., 32., 16.);
            let (rect, _) = ui.allocate_exact_size(
                vec2(g.width.max(ui.available_width()), g.height),
                Sense::hover(),
            );
            let origin = rect.min + vec2((rect.width() - g.width) * 0.5, 0.);
            let project = |(x, y)| origin + vec2(x, y);
            for edge in g.edges {
                ui.painter()
                    .line_segment(edge.map(project), Stroke::new(1., T::BLUE));
            }
            for (i, (x, y)) in g.positions.iter().enumerate() {
                let r = Rect::from_center_size(project((*x, *y + 15.)), vec2(sizes[i].0, 30.));
                let cell = heap.nodes[i].cell as u32;
                let changed = changes.cells.contains(&cell)
                    || changes.headers.contains(&cell)
                    || m.cells.cell(cell).children.is_some_and(|range| {
                        range.indices().any(|j| changes.cells.contains(&(j as u32)))
                    });
                ui.painter().rect_filled(r, 0., T::PANEL);
                if changed {
                    ui.painter().rect_filled(r, 0., T::CHANGED);
                }
                dotted(ui.painter(), r);
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    &labels[i],
                    font.clone(),
                    T::INK,
                );
                if i > 0 {
                    ui.interact(r, ui.id().with((id, i)), Sense::hover())
                        .on_hover_text(format!("Parent [{}]", (i - 1) / 2));
                }
            }
        }
        if !found {
            ui.monospace("No priority queue at this step.");
        }
    });
}

pub fn popup(ctx: &Context, m: &VisualMemory, changes: &ChangedSet, id: &str) -> bool {
    let modal = Modal::new(Id::new("heap-tree")).show(ctx, |ui| {
        ui.set_width(ctx.content_rect().width() * 0.72);
        ui.set_height(ctx.content_rect().height() * 0.64);
        let close = ui.button("Close  Esc").clicked();
        show(ui, m, changes, Some(id));
        close
    });
    modal.inner || modal.should_close()
}
