//! At most one expensive decode in flight. Each repaint supplies the latest
//! target, so dragging a slider never builds a queue of obsolete steps.
use crate::{charview, player::StepScheduler};
use engine::analysis::indices::marks_at;
use engine::analysis::shapes::{shapes_in, Role, ShapeKind, ShapeModel};
use engine::{
    diff::{changed, ChangedSet},
    model::{CellArena, CellRange, Kind, PointerState, VisualMemory},
    Session,
};
use layout::{
    layout_memory, most_room,
    shape::{layout_shape, shape_node_width, ShapeLayoutResult, SNODE_H},
    shape_room, shape_zoom, split_for, DpChip, MemoryLayout, MemoryOptions, Rect, ShapeDetailSpec,
    ShapeSpec,
};

/// A shape's title, nodes (cell, canvas box), canvas size, detail and zoom.
type Placed = (
    String,
    Vec<(u32, Rect)>,
    (f32, f32),
    Option<(u32, String)>,
    f32,
);

/// `layoutShape` over the engine's model, nodes sized by their label.
pub fn shape_geometry(shape: &ShapeModel, room: f32) -> ShapeLayoutResult {
    use layout::shape::{Role as R, ShapeEdge, ShapeKind as K, ShapeModel as M};
    let model = M {
        kind: match shape.kind {
            ShapeKind::List => K::List,
            ShapeKind::Tree => K::Tree,
            ShapeKind::Trie => K::Trie,
        },
        groups: shape.groups.clone(),
        edges: shape
            .edges
            .iter()
            .map(|e| ShapeEdge {
                from_id: e.from_id.clone(),
                to_id: e.to_id.clone(),
                slot: e.slot,
                cycle_back: e.cycle_back,
                role: match e.role {
                    Role::Next => R::Next,
                    Role::Prev => R::Prev,
                    Role::Down => R::Down,
                },
            })
            .collect(),
    };
    layout_shape(&model, room, |id| {
        shape.nodes.iter().find(|n| n.id == id).map_or(44., |n| {
            shape_node_width(&n.label).max(n.address.len() as f32 * 6. + 12.)
        })
    })
}
use std::{
    collections::{HashMap, HashSet},
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};
#[derive(Clone, Copy, PartialEq)]
struct Key {
    step: usize,
    width: f32,
    height: f32,
    font: f32,
    revision: u64,
}
pub struct Frame {
    key: Key,
    pub model: VisualMemory,
    pub toggles: HashMap<u32, CellRange>,
    pub geometry: MemoryLayout,
    pub changes: ChangedSet,
    /// The confirmed shapes drawn at the top of the heap pane, in the order
    /// of `geometry.shapes`.
    pub shapes: Vec<ShapeModel>,
    /// The promoted tables drawn as DP panels.
    pub dp: Vec<crate::views::dp_panel::DpPaint>,
    elapsed: Duration,
    spare: CellArena,
}
/// What the memory view remembers between steps, as the site's
/// `MemoryView` state does: opened "… N more" chips and internals rows (by
/// cell / frame id), the stack/heap split, and each table's dp chip.
#[derive(Clone, Default)]
pub struct ViewState {
    /// Strings whose letters were opened or closed by hand.
    pub chars: HashMap<String, bool>,
    /// Priority queues drawn as a tree.
    pub trees: HashSet<String>,
    pub expanded: HashSet<String>,
    /// Callers closed by hand: every other one shows its variables.
    pub closed: HashSet<String>,
    pub caller_page: usize,
    pub addresses: HashSet<String>,
    pub internals: HashSet<String>,
    /// Whether frames say that they hold variables the compiler made.
    pub show_internals: bool,
    pub split: Option<f32>,
    pub dp: HashMap<String, DpChip>,
    /// Tables the learner asked to see as one. The rest are plain arrays.
    pub dp_on: HashSet<String>,
    /// Whether arrays show which variables point into them.
    pub marks: bool,
    /// Whether the whole-trace shape confirmation is in (shapes draw).
    pub shapes: bool,
    /// Types whose shape view was turned off with its `raw` chip.
    pub shapes_off: HashSet<String>,
    /// The selected shape node's cell id (`ShapePanel`'s `selected`).
    pub shape_selected: Option<String>,
    /// Each promoted table's chips and detail.
    pub dp_ui: crate::views::dp_panel::DpUi,
}

fn compute(session: &Session, key: Key, view: &ViewState, old: Option<Frame>) -> Frame {
    let t = Instant::now();
    let (mut arena, mut spare) = old
        .map(|f| (f.model.into_arena(), f.spare))
        .unwrap_or_default();
    const PAGE: usize = 16;
    let top = session.row(key.step).frames.len() - 1;
    let page = view.caller_page.min(top.saturating_sub(2) / PAGE);
    let end = top - page * PAGE;
    let callers = end.saturating_sub(PAGE).max(1)..end;
    let mut model = session.memory_page(key.step, callers.clone(), &[], &mut arena);
    let prev = key
        .step
        .checked_sub(1)
        // The same frames as now: one that is only missing from the page
        // before would read as new.
        .map(|i| session.memory_page(i, callers.clone(), &model.depths, &mut spare));
    // Callers outside the page that a pointer brought in are not skipped.
    let depths = std::mem::take(&mut model.depths);
    let drawn = |r: std::ops::Range<usize>| {
        depths
            .iter()
            .filter(|&&d| r.contains(&(d as usize)))
            .count()
    };
    let changes = changed(prev.as_ref(), &model);
    if let Some(m) = prev {
        spare = m.into_arena()
    }
    let marks = if view.marks {
        marks_at(session, key.step, &model)
    } else {
        Vec::new()
    };
    let toggles: HashMap<u32, CellRange> = (0..model.cells.len() as u32)
        .filter_map(|i| Some((i, charview::toggle_range(&model, i)?)))
        .collect();
    let id = |i: u32| model.cells.get(model.cells.cell(i).id);
    let dp = |i: u32| view.dp.get(id(i)).copied();
    let expanded = |i: u32| view.expanded.contains(id(i));
    let internals = |f: usize| {
        model
            .frames
            .get(f)
            .is_some_and(|f| view.internals.contains(model.cells.get(f.id)))
    };
    let changed_leaf = |i: u32| changes.cells.contains(&i) || changes.headers.contains(&i);
    let mut shapes: Vec<ShapeModel> = if view.shapes {
        shapes_in(&model, session.shape_info(), key.step)
            .into_iter()
            .filter(|s| !view.shapes_off.contains(&s.type_name))
            .collect()
    } else {
        Vec::new()
    };
    let index: HashMap<&str, u32> = if shapes.is_empty() {
        HashMap::new()
    } else {
        (0..model.cells.len() as u32).map(|i| (id(i), i)).collect()
    };
    // A diagram represents the whole object. Keep raw cells available
    // when the exact target is a field or an element inside that object.
    fn targeted(m: &VisualMemory, targets: &HashSet<u32>, i: u32) -> bool {
        targets.contains(&i)
            || m.cells
                .cell(i)
                .children
                .is_some_and(|r| r.indices().any(|j| targeted(m, targets, j as u32)))
    }
    let targets: HashSet<u32> = model
        .cells
        .all_cells()
        .iter()
        .filter_map(|c| match c.pointer {
            PointerState::Target(j) => Some(j),
            _ => None,
        })
        .collect();
    if !targets.is_empty() {
        shapes.retain(|s| {
            !s.nodes.iter().any(|n| {
                let Some(&i) = index.get(n.id.as_str()) else {
                    return false;
                };
                let mut c = model.cells.cell(i);
                if let Some(r) = c.children.filter(|r| c.kind == Kind::Array && r.len == 1) {
                    c = model.cells.cell(r.start)
                }
                c.children
                    .is_some_and(|r| r.indices().any(|j| targeted(&model, &targets, j as u32)))
            })
        });
    }
    let room = shape_room(key.width, key.font, view.split.unwrap_or(0.5));
    let most = most_room(key.width, key.font, view.split);
    let placed: Vec<Placed> = shapes
        .iter()
        .map(|shape| {
            // A list goes on in the next line; a tree needs the width.
            let room = if shape.kind == ShapeKind::List {
                room
            } else {
                most
            };
            let g = shape_geometry(shape, room);
            let z = match shape.kind {
                ShapeKind::List => 1.,
                _ => shape_zoom(g.width, room),
            };
            let nodes: Vec<(u32, Rect)> = shape
                .nodes
                .iter()
                .filter_map(|n| {
                    let p = g.pos.get(&n.id)?;
                    Some((
                        *index.get(n.id.as_str())?,
                        Rect {
                            left: p.x * z,
                            top: p.y * z,
                            right: (p.x + p.w) * z,
                            bottom: (p.y + SNODE_H) * z,
                        },
                    ))
                })
                .collect();
            let detail = view.shape_selected.as_ref().and_then(|sel| {
                let n = shape.nodes.iter().find(|n| &n.id == sel)?;
                // `new T()` sits in a one-element array; the detail shows T.
                let i = *index.get(n.id.as_str())?;
                let c = model.cells.cell(i);
                let i = match c.children {
                    Some(r) if c.kind == engine::model::Kind::Array && r.len == 1 => r.start,
                    _ => i,
                };
                Some((
                    i,
                    format!("{} @ {}", shape.type_name, n.address.to_ascii_lowercase()),
                ))
            });
            (
                format!("{} ×{}", shape.type_name, shape.nodes.len()),
                nodes,
                (g.width * z, g.height * z),
                detail,
                z,
            )
        })
        .collect();
    let widest = placed.iter().map(|p| p.2 .0).fold(0., f32::max);
    let split = view
        .split
        .unwrap_or_else(|| split_for(key.width, key.font, widest));
    let specs: Vec<ShapeSpec> = placed
        .iter()
        .map(|(title, nodes, canvas, detail, zoom)| ShapeSpec {
            title,
            zoom: *zoom,
            canvas: *canvas,
            nodes,
            detail: detail
                .as_ref()
                .map(|(cell, title)| ShapeDetailSpec { cell: *cell, title }),
        })
        .collect();
    let consumed: std::collections::HashSet<u32> = placed
        .iter()
        .flat_map(|p| p.1.iter().map(|n| n.0))
        .collect();
    let consumed = |i: u32| consumed.contains(&i);
    let off = if view.shapes && !view.shapes_off.is_empty() {
        let mut names: Vec<_> = view.shapes_off.iter().map(String::as_str).collect();
        names.sort();
        format!("▸ shape view off for {} — restore", names.join(", "))
    } else {
        String::new()
    };
    // Tables whose chip offers `raw` are drawn as DP panels.
    let promoted: Vec<&String> = view
        .dp
        .iter()
        .filter(|(_, c)| **c == DpChip::Demote)
        .map(|(id, _)| id)
        .collect();
    let mut dp_specs: HashMap<u32, layout::DpSpec> = HashMap::new();
    let mut dp_paint = Vec::new();
    if !promoted.is_empty() {
        let index: HashMap<&str, u32> = (0..model.cells.len() as u32).map(|i| (id(i), i)).collect();
        // A keyed memo's table cells are named by key, not by map child, so
        // none of them match: the site tints none either.
        let dp_changed = |cell: &str| {
            index
                .get(cell)
                .is_some_and(|i| changes.cells.contains(i) || changes.headers.contains(i))
        };
        for tid in promoted {
            let (Some(&cell), Some(c)) = (index.get(tid.as_str()), session.dp().promote(tid))
            else {
                continue;
            };
            let (mut spec, paint) = crate::views::dp_panel::prepare(
                session,
                &c,
                cell,
                key.step,
                &view.dp_ui,
                &dp_changed,
            );
            if let Some(m) = marks.iter().find(|m| m.array == cell) {
                spec.marks = [m.first.clone(), m.second.clone()]
            }
            dp_specs.insert(cell, spec);
            dp_paint.push(paint);
        }
    }
    let dp_table = |i: u32| dp_specs.get(&i).cloned();
    let geometry = layout_memory(
        &model,
        key.font,
        key.width,
        &MemoryOptions {
            split,
            page,
            skipped: (
                top - end - drawn(end..top),
                callers.start - 1 - drawn(1..callers.start),
            ),
            caller_open: &|i| !view.closed.contains(model.cells.get(model.frames[i].id)),
            address: &|i| view.addresses.contains(id(i)),
            event_step: &|raw| session.event_step(raw),
            char_chip: &|i| toggles.contains_key(&i),
            chars: &|i| view.chars.get(id(i)).copied(),
            tree: &|i| view.trees.contains(id(i)),
            dp: &dp,
            expanded: &expanded,
            internals: &internals,
            show_internals: view.show_internals,
            ended: crate::player::ended(session, key.step),
            changed: &changed_leaf,
            shapes: &specs,
            consumed: &consumed,
            shapes_off: &off,
            dp_table: &dp_table,
            window_h: key.height,
            marks: &marks,
        },
    );
    drop(specs);
    drop(index);
    Frame {
        key,
        model,
        toggles,
        changes,
        geometry,
        shapes,
        dp: dp_paint,
        elapsed: t.elapsed(),
        spare,
    }
}
#[derive(Default)]
pub struct Frames {
    current: Option<Frame>,
    /// The frame before, whose buffers the next slow one is built in.
    old: Option<Frame>,
    pending: Option<mpsc::Receiver<Frame>>,
    view: ViewState,
    revision: u64,
    scheduler: StepScheduler,
}
impl Frames {
    pub fn set_caller_page(&mut self, page: usize) {
        self.view.caller_page = page;
        self.revision += 1;
    }
    pub fn toggle_caller(&mut self, id: String) {
        if !self.view.closed.remove(&id) {
            self.view.closed.insert(id);
        }
        self.revision += 1;
    }
    pub fn toggle_address(&mut self, id: String) {
        if !self.view.addresses.remove(&id) {
            self.view.addresses.insert(id);
        }
        self.revision += 1;
    }
    /// Opens or closes the letters of the string at `index`, or of every
    /// string in the list there.
    pub fn show_chars(&mut self, index: u32, open: bool) {
        let Some(f) = &self.current else { return };
        let Some(ids) = f.toggles.get(&index) else {
            return;
        };
        let a = &f.model.cells;
        let ids = a.cells(*ids).iter().map(|c| (a.get(c.id).to_owned(), open));
        self.view.chars.extend(ids);
        self.revision += 1
    }
    pub fn toggle_tree(&mut self, id: String) {
        if !self.view.trees.remove(&id) {
            self.view.trees.insert(id);
        }
        self.revision += 1;
    }
    /// Draws a table as one, or as the array it is.
    pub fn toggle_dp(&mut self, id: String) {
        self.view.dp_ui.detail.remove(&id);
        if !self.view.dp_on.remove(&id) {
            self.view.dp_on.insert(id);
        }
        self.revision += 1;
    }
    /// Opens a "… N more" chip for good (the site has no
    /// way to fold it again).
    pub fn expand(&mut self, cell_id: &str) {
        if self.view.expanded.insert(cell_id.to_owned()) {
            self.revision += 1
        }
    }
    /// Flips a frame's "▸ N internals" row.
    pub fn toggle_internals(&mut self, frame_id: &str) {
        if !self.view.internals.remove(frame_id) {
            self.view.internals.insert(frame_id.to_owned());
        }
        self.revision += 1
    }
    /// The stack pane's share of the panes; `None` resets it to half.
    pub fn set_split(&mut self, split: Option<f32>) {
        let split = split.map(|s| s.clamp(0.2, 0.8));
        if self.view.split != split {
            self.view.split = split;
            self.revision += 1
        }
    }
    pub fn split(&self) -> f32 {
        self.view.split.unwrap_or(0.5)
    }
    /// The dp chip each tracked table offers (empty until the analysis is
    /// ready).
    pub fn set_dp(&mut self, dp: HashMap<String, DpChip>) {
        if self.view.dp != dp {
            self.view.dp = dp;
            self.revision += 1
        }
    }
    pub fn set_marks(&mut self, on: bool) {
        if self.view.marks != on {
            self.view.marks = on;
            self.revision += 1
        }
    }
    pub fn set_internals(&mut self, on: bool) {
        if self.view.show_internals != on {
            self.view.show_internals = on;
            self.revision += 1
        }
    }
    /// Shapes draw once the whole-trace confirmation is in.
    pub fn set_shapes(&mut self, on: bool) {
        if self.view.shapes != on {
            self.view.shapes = on;
            self.revision += 1
        }
    }
    /// The `raw` chip and the "shape view off — restore" row.
    pub fn toggle_shape(&mut self, type_name: &str) {
        if !self.view.shapes_off.remove(type_name) {
            self.view.shapes_off.insert(type_name.to_owned());
        }
        self.view.shape_selected = None;
        self.revision += 1
    }
    pub fn restore_shapes(&mut self) {
        self.view.shapes_off.clear();
        self.revision += 1
    }
    /// Selects a shape node (`None` closes the detail). Returns whether
    /// anything changed.
    pub fn select_shape(&mut self, node: Option<String>) -> bool {
        if self.view.shape_selected == node {
            return false;
        }
        self.view.shape_selected = node;
        self.revision += 1;
        true
    }
    /// Applies a click in a DP panel to the view (not `Raw`: that is the
    /// chip store's). Returns whether anything changed.
    pub fn dp_ui(&mut self, f: impl FnOnce(&mut crate::views::dp_panel::DpUi)) {
        let before = self.view.dp_ui.clone();
        f(&mut self.view.dp_ui);
        if self.view.dp_ui != before {
            self.revision += 1
        }
    }
    pub fn view_state(&self) -> &ViewState {
        &self.view
    }
    /// Whether a slow frame is being computed in the background.
    #[doc(hidden)]
    pub fn computing(&self) -> bool {
        self.pending.is_some()
    }

    /// The frame for `step` and whether it is that step's: while a slow one
    /// is computed, the last one shown stays.
    pub fn show(
        &mut self,
        ctx: &eframe::egui::Context,
        session: &Arc<Session>,
        step: usize,
        width: f32,
        font: f32,
    ) -> Option<(&Frame, bool)> {
        self.scheduler.request(step);
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(frame) => self.old = self.current.replace(frame),
                Err(mpsc::TryRecvError::Empty) => return self.current.as_ref().map(|f| (f, false)),
                Err(mpsc::TryRecvError::Disconnected) => self.current = None,
            }
            self.pending = None;
        }
        let key = Key {
            step: self.scheduler.take().unwrap(),
            width: width.floor(),
            height: ctx.content_rect().height().floor(),
            font,
            revision: self.revision,
        };
        if self.current.as_ref().is_none_or(|f| f.key != key) {
            let slow = |f: &Frame| f.elapsed >= Duration::from_millis(4);
            if self.current.as_ref().is_some_and(slow) {
                let old = self.old.take();
                let (tx, rx) = mpsc::channel();
                self.pending = Some(rx);
                let ctx = ctx.clone();
                let s = session.clone();
                let view = self.view.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(compute(&s, key, &view, old));
                    ctx.request_repaint();
                });
                return self.current.as_ref().map(|f| (f, false));
            }
            let old = self.current.take();
            self.current = Some(compute(session, key, &self.view, old));
        }
        self.current.as_ref().map(|f| (f, true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn memory_view_state_changes_force_a_relayout() {
        let mut f = Frames::default();
        f.expand("v");
        let r = f.revision;
        f.expand("v");
        assert_eq!(f.revision, r, "a second click on an opened chip is a no-op");
        assert!(f.view_state().expanded.contains("v"));
        f.toggle_internals("main#0");
        assert!(f.view_state().internals.contains("main#0"));
        f.toggle_internals("main#0");
        assert!(f.view_state().internals.is_empty());
        // `Divider` clamps to 20..80 %; a double click resets to half.
        f.set_split(Some(0.05));
        assert_eq!(f.split(), 0.2);
        f.set_split(None);
        assert_eq!(f.split(), 0.5);
        let r = f.revision;
        f.set_dp(HashMap::from([("a".to_owned(), DpChip::Promote)]));
        assert!(f.revision > r);
    }
}
