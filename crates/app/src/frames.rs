//! At most one expensive decode in flight. Each repaint supplies the latest
//! target, so dragging a slider never builds a queue of obsolete steps.
use crate::{charview, player::StepScheduler};
use engine::{
    diff::{changed, ChangedSet},
    model::{CellArena, VisualMemory},
    Session,
};
use layout::{layout_memory, MemoryLayout, Metrics};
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
fn compute(session: &Session, key: Key, on: &HashSet<String>, old: Option<Frame>) -> Frame {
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
    let toggles = (0..model.cells.len() as u32)
        .filter_map(|i| {
            let ids = charview::toggle_ids(&model, i);
            (!ids.is_empty()).then_some((i, ids))
        })
        .collect();
    charview::apply(&mut model, on);
    let geometry = layout_memory(
        &model,
        &Metrics::for_font_px(key.font),
        key.width,
        (key.width * 0.6).max(110.),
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
    on: HashSet<String>,
    revision: u64,
    scheduler: StepScheduler,
}
impl Frames {
    pub fn toggle(&mut self, index: u32) {
        if let Some(f) = &self.current {
            let Some(ids) = f.toggles.get(&index) else {
                return;
            };
            if ids.iter().all(|id| self.on.contains(id)) {
                for id in ids {
                    self.on.remove(id);
                }
            } else {
                self.on.extend(ids.iter().cloned())
            }
            self.revision += 1
        }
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
                let on = self.on.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(compute(&s, key, &on, old));
                    ctx.request_repaint();
                });
                return None;
            }
            self.current = Some(compute(session, key, &self.on, old));
        }
        self.current.as_ref()
    }
}
