//! Charge shared pages and allocation maps once. An unchanged version can
//! only occur in consecutive checkpoints: mutations use Arc::make_mut.
use crate::memory::{AllocMap, Mem, Page, PageVec};
use crate::store::CHECKPOINT_EVERY;
use std::sync::Arc;

pub(crate) struct Checkpoint {
    pub pages: PageVec,
    pub allocs: Arc<AllocMap>,
    pub next: usize,
}

impl Checkpoint {
    fn cost_after(&self, prev: Option<&Self>) -> usize {
        let mut old = prev.into_iter().flat_map(|c| &c.pages).peekable();
        let mut changed = 0;
        for (pn, page) in &self.pages {
            while old.peek().is_some_and(|(n, _)| n < pn) {
                old.next();
            }
            if !old
                .peek()
                .is_some_and(|(n, p)| n == pn && Arc::ptr_eq(p, page))
            {
                changed += 1;
            }
        }
        let map = if prev.is_some_and(|c| Arc::ptr_eq(&c.allocs, &self.allocs)) {
            0
        } else {
            // BTreeMap doesn't expose capacity. Allow for half-full nodes,
            // internal edges, and one sparsely occupied root.
            512 + 80 * self.allocs.len()
        };
        size_of::<Self>()
            + 2 * size_of::<usize>()
            + self.pages.capacity() * size_of::<(u64, Arc<Page>)>()
            + changed * (size_of::<Page>() + 2 * size_of::<usize>())
            + map
    }
}

#[derive(Clone)]
pub(crate) struct CheckpointSet {
    entries: Vec<Arc<Checkpoint>>,
    retained: usize,
    pub spacing: usize,
    pub budget: usize,
}

impl CheckpointSet {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            retained: 0,
            spacing: CHECKPOINT_EVERY,
            budget: 128 << 20,
        }
    }
    pub fn bytes(&self) -> usize {
        self.retained + self.entries.capacity() * size_of::<Arc<Checkpoint>>()
    }
    pub fn before(&self, raw: usize) -> &Checkpoint {
        let end = self.entries.partition_point(|c| c.next <= raw);
        &self.entries[end.saturating_sub(1)]
    }
    pub fn save(&mut self, mem: &Mem<'_>, next: usize) {
        if next == 1 {
            self.entries.clear();
            self.retained = 0;
        }
        let (pages, allocs) = mem.snapshot();
        let cp = Checkpoint {
            pages,
            allocs,
            next,
        };
        self.retained += cp.cost_after(self.entries.last().map(Arc::as_ref));
        self.entries.push(Arc::new(cp));
        self.thin(self.budget);
    }

    // The seed (or STEP zero) is indispensable even for tiny test budgets.
    fn thin(&mut self, max_bytes: usize) {
        while self.entries.len() > 1 && (self.entries.len() > 4096 || self.bytes() > max_bytes) {
            self.spacing *= 2;
            self.entries
                .retain(|c| c.next <= 1 || c.next.is_multiple_of(self.spacing));
            self.retained = 0;
            let mut prev = None;
            for cp in &self.entries {
                self.retained += cp.cost_after(prev);
                prev = Some(cp.as_ref());
            }
        }
    }
}
