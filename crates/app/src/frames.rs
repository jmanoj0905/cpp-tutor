//! At most one expensive decode in flight. Each repaint supplies the latest
//! target, so dragging a slider never builds a queue of obsolete steps.
use crate::{charview, player::StepScheduler};
use engine::{
    diff::{changed, ChangedSet},
    model::{CellArena, VisualMemory},
    Session,
};
use layout::{layout_memory, DpChip, MemoryLayout, MemoryOptions};
use std::{
    collections::{HashMap, HashSet},
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};
#[derive(Clone, Copy, PartialEq)]
struct Key {
    step: usize,
    width: f32,
    font: f32,
    revision: u64,
}
pub struct Frame {
    key: Key,
    pub model: VisualMemory,
    pub toggles: HashMap<u32, Vec<String>>,
    pub geometry: MemoryLayout,
    pub changes: ChangedSet,
    elapsed: Duration,
    spare: CellArena,
}
/// What the memory view remembers between steps, as the site's
/// `MemoryView` state does: opened "… N more" chips and internals rows (by
/// cell / frame id), the stack/heap split, and each table's dp chip.
#[derive(Clone, Default)]
pub struct ViewState {
    pub on: HashSet<String>,
    pub expanded: HashSet<String>,
    pub internals: HashSet<String>,
    pub split: Option<f32>,
    pub dp: HashMap<String, DpChip>,
}

fn compute(session: &Session, key: Key, view: &ViewState, old: Option<Frame>) -> Frame {
    let on = &view.on;
    let t = Instant::now();
    let (mut arena, mut spare) = old
        .map(|f| (f.model.into_arena(), f.spare))
        .unwrap_or_default();
    let mut model = session.model_at(key.step, &mut arena);
    let prev = key
        .step
        .checked_sub(1)
        .map(|i| session.model_at(i, &mut spare));
    let changes = changed(prev.as_ref(), &model);
    if let Some(m) = prev {
        spare = m.into_arena()
    }
    let toggles: HashMap<u32, Vec<String>> = (0..model.cells.len() as u32)
        .filter_map(|i| {
            let ids = charview::toggle_ids(&model, i);
            (!ids.is_empty()).then_some((i, ids))
        })
        .collect();
    charview::apply(&mut model, on);
    let char_view = |i: u32| {
        toggles
            .get(&i)
            .map(|ids: &Vec<String>| ids.iter().all(|id| on.contains(id)))
    };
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
    let geometry = layout_memory(
        &model,
        key.font,
        key.width,
        &MemoryOptions {
            split: view.split.unwrap_or(0.5),
            char_view: &char_view,
            dp: &dp,
            expanded: &expanded,
            internals: &internals,
            changed: &changed_leaf,
        },
    );
    Frame {
        key,
        model,
        toggles,
        changes,
        geometry,
        elapsed: t.elapsed(),
        spare,
    }
}
#[derive(Default)]
pub struct Frames {
    current: Option<Frame>,
    pending: Option<mpsc::Receiver<Frame>>,
    view: ViewState,
    revision: u64,
    scheduler: StepScheduler,
}
impl Frames {
    pub fn toggle(&mut self, index: u32) {
        if let Some(f) = &self.current {
            let Some(ids) = f.toggles.get(&index) else {
                return;
            };
            if ids.iter().all(|id| self.view.on.contains(id)) {
                for id in ids {
                    self.view.on.remove(id);
                }
            } else {
                self.view.on.extend(ids.iter().cloned())
            }
            self.revision += 1
        }
    }
    /// Opens a "… N more" / "show N chars" chip for good (the site has no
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
    pub fn view_state(&self) -> &ViewState {
        &self.view
    }
    pub fn show(
        &mut self,
        ctx: &eframe::egui::Context,
        session: &Arc<Session>,
        step: usize,
        width: f32,
        font: f32,
    ) -> Option<&Frame> {
        self.scheduler.request(step);
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(frame) => self.current = Some(frame),
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => self.current = None,
            }
            self.pending = None;
        }
        let key = Key {
            step: self.scheduler.take().unwrap(),
            width: width.floor(),
            font,
            revision: self.revision,
        };
        if self.current.as_ref().is_none_or(|f| f.key != key) {
            let old = self.current.take();
            if old
                .as_ref()
                .is_some_and(|f| f.elapsed >= Duration::from_millis(4))
            {
                let (tx, rx) = mpsc::channel();
                self.pending = Some(rx);
                let ctx = ctx.clone();
                let s = session.clone();
                let view = self.view.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(compute(&s, key, &view, old));
                    ctx.request_repaint();
                });
                return None;
            }
            self.current = Some(compute(session, key, &self.view, old));
        }
        self.current.as_ref()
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
