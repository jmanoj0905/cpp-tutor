use std::{
    collections::{BTreeSet, HashMap},
    time::{Duration, Instant},
};
#[derive(Default)]
pub struct Player {
    pub index: usize,
    pub len: usize,
    pub breakpoints: BTreeSet<i32>,
    by_line: HashMap<i32, Vec<usize>>,
    hits: Vec<usize>,
}
impl Player {
    pub fn new(lines: impl IntoIterator<Item = i32>) -> Self {
        let mut p = Self::default();
        for line in lines {
            p.by_line.entry(line).or_default().push(p.len);
            p.len += 1;
        }
        p
    }
    /// Breakpoints belong to the source. Hit positions belong to one recording.
    pub fn set_trace(&mut self, lines: impl IntoIterator<Item = i32>) {
        let breakpoints = std::mem::take(&mut self.breakpoints);
        *self = Self::new(lines);
        self.breakpoints = breakpoints;
        self.rebuild_hits();
    }
    pub fn goto(&mut self, i: usize) {
        self.index = i.min(self.len.saturating_sub(1))
    }
    pub fn next(&mut self) {
        self.goto(self.index + 1)
    }
    pub fn prev(&mut self) {
        self.goto(self.index.saturating_sub(1))
    }
    pub fn first(&mut self) {
        self.goto(0)
    }
    pub fn last(&mut self) {
        self.goto(self.len)
    }
    pub fn next_breakpoint(&mut self) {
        let j = self.hits.partition_point(|&i| i <= self.index);
        self.goto(self.hits.get(j).copied().unwrap_or(self.index + 1))
    }
    pub fn prev_breakpoint(&mut self) {
        let j = self.hits.partition_point(|&i| i < self.index);
        self.goto(if j > 0 {
            self.hits[j - 1]
        } else {
            self.index.saturating_sub(1)
        })
    }
    pub fn hits(&self) -> &[usize] {
        &self.hits
    }
    pub fn clear(&mut self) {
        self.breakpoints.clear();
        self.hits.clear()
    }
    pub fn visited(&self, line: i32) -> bool {
        self.by_line.contains_key(&line)
    }
    pub fn toggle_breakpoint(&mut self, line: i32) {
        if !self.breakpoints.remove(&line) {
            self.breakpoints.insert(line);
        }
        self.rebuild_hits();
    }
    fn rebuild_hits(&mut self) {
        self.hits.clear();
        for line in &self.breakpoints {
            if let Some(h) = self.by_line.get(line) {
                self.hits.extend_from_slice(h)
            }
        }
        self.hits.sort_unstable()
    }
    pub fn dead_breakpoint_lines(&self) -> Vec<i32> {
        self.breakpoints
            .iter()
            .filter(|&&i| !self.visited(i))
            .copied()
            .collect()
    }
}
#[derive(Default)]
pub struct StepScheduler(Option<usize>);
impl StepScheduler {
    pub fn request(&mut self, i: usize) {
        self.0 = Some(i)
    }
    pub fn take(&mut self) -> Option<usize> {
        self.0.take()
    }
}
#[derive(Default)]
pub struct Elapsed {
    started: Option<Instant>,
    frozen: Duration,
}
impl Elapsed {
    pub fn start(&mut self, now: Instant) {
        self.started = Some(now);
        self.frozen = Duration::ZERO
    }
    pub fn stop(&mut self, now: Instant) {
        self.frozen = self.at(now);
        self.started = None
    }
    pub fn at(&self, now: Instant) -> Duration {
        self.started
            .map(|t| now.saturating_duration_since(t))
            .unwrap_or(self.frozen)
    }
}
