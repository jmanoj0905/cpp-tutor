use std::{
    collections::{BTreeSet, HashMap},
    time::{Duration, Instant},
};
/// A move that goes on until something happens, which in a live recording
/// may not have been recorded yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Until {
    /// The next breakpoint.
    Breakpoint,
    /// The next step in the same or an outer invocation.
    Over,
    /// The first step after this invocation returned.
    Out,
}
/// Whether nothing runs after `step`: the program ends there.
pub fn ended(s: &engine::Session, step: usize) -> bool {
    s.is_final()
        && step + 1 == s.rows()
        && s.label().is_none()
        && s.row(step).event == engine::steps::Event::Return
}
#[derive(Default)]
pub struct Player {
    pub index: usize,
    pub len: usize,
    pub breakpoints: BTreeSet<i32>,
    by_line: HashMap<i32, Vec<usize>>,
    hits: Vec<usize>,
    /// The recording is still running, so `len` can grow.
    live: bool,
    /// Last was chosen: stay on the newest step.
    follow: bool,
    waiting: Option<Until>,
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
    /// [`set_trace`](Self::set_trace) for a recording that still grows.
    pub fn begin_live(&mut self, lines: impl IntoIterator<Item = i32>) {
        self.set_trace(lines);
        self.live = true;
    }
    /// The live recording gained steps. Moves only to follow the end or to
    /// reach the breakpoint being waited for.
    pub fn extend(&mut self, lines: impl IntoIterator<Item = i32>) {
        self.extend_to(lines, None)
    }
    /// [`extend`](Self::extend) when `landed` is where the call being
    /// stepped over or out of turned out to lead.
    pub fn extend_to(&mut self, lines: impl IntoIterator<Item = i32>, landed: Option<usize>) {
        if !self.live {
            return;
        }
        for line in lines {
            self.by_line.entry(line).or_default().push(self.len);
            if self.breakpoints.contains(&line) {
                self.hits.push(self.len)
            }
            self.len += 1;
        }
        if self.waiting.is_some() {
            if let Some(to) = landed.into_iter().chain(self.next_hit()).min() {
                self.goto(to)
            }
        } else if self.follow {
            self.index = self.len.saturating_sub(1)
        }
    }
    /// The recording ended with `len` steps, which can be fewer than were
    /// shown (a detected infinite loop is cut at its second round).
    pub fn finish(&mut self, len: usize) {
        if len < self.len {
            self.len = len;
            self.by_line.retain(|_, at| {
                at.truncate(at.partition_point(|&i| i < len));
                !at.is_empty()
            });
            self.hits.truncate(self.hits.partition_point(|&i| i < len));
        }
        // A call that was still running at the end has nothing after it.
        let unreturned = matches!(self.waiting, Some(Until::Over | Until::Out));
        let to = if self.follow || unreturned {
            self.len
        } else {
            self.index
        };
        self.goto(to);
        self.live = false;
    }
    /// What the player is waiting for, not recorded yet.
    pub fn waiting(&self) -> Option<Until> {
        self.waiting
    }
    pub fn live(&self) -> bool {
        self.live
    }
    fn next_hit(&self) -> Option<usize> {
        let j = self.hits.partition_point(|&i| i <= self.index);
        self.hits.get(j).copied()
    }
    pub fn goto(&mut self, i: usize) {
        self.follow = false;
        self.waiting = None;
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
        self.goto(self.len);
        self.follow = self.live
    }
    /// Moves to `target`, where stepping over or out of a call lands, or to a
    /// breakpoint hit before it. Without a target the call does not return:
    /// that is the last step, once the recording is complete.
    pub fn run(&mut self, until: Until, target: Option<usize>) {
        match target.into_iter().chain(self.next_hit()).min() {
            Some(to) => self.goto(to),
            None if self.live => {
                self.follow = false;
                self.waiting = Some(until)
            }
            None => self.goto(self.len),
        }
    }
    /// Stays put when no breakpoint is hit after this step; in a live
    /// recording, waits for one.
    pub fn next_breakpoint(&mut self) {
        match self.next_hit() {
            Some(hit) => self.goto(hit),
            None if self.live && !self.breakpoints.is_empty() => {
                self.follow = false;
                self.waiting = Some(Until::Breakpoint)
            }
            None => {}
        }
    }
    pub fn prev_breakpoint(&mut self) {
        let j = self.hits.partition_point(|&i| i < self.index);
        if j > 0 {
            self.goto(self.hits[j - 1])
        }
    }
    /// Whether a breakpoint is hit before and after this step.
    pub fn hits_around(&self) -> (bool, bool) {
        let before = self.hits.first().is_some_and(|&i| i < self.index);
        (before, self.next_hit().is_some())
    }
    pub fn hits(&self) -> &[usize] {
        &self.hits
    }
    pub fn clear(&mut self) {
        self.breakpoints.clear();
        self.hits.clear();
        self.waiting = None
    }
    pub fn visited(&self, line: i32) -> bool {
        self.by_line.contains_key(&line)
    }
    pub fn toggle_breakpoint(&mut self, line: i32) {
        if !self.breakpoints.remove(&line) {
            self.breakpoints.insert(line);
        }
        self.waiting = None;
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
    /// None while recording: the line can still run.
    pub fn dead_breakpoint_lines(&self) -> Vec<i32> {
        if self.live {
            return Vec::new();
        }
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
