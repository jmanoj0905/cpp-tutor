//! Whole-trace results belong to one recording and are shared by its views.

use crate::Session;
use boundaries::CallSteps;
use std::sync::{Arc, Mutex, OnceLock};

/// Each result is initialized just once per recording.
#[derive(Default)]
pub struct Analyses {
    graph: OnceLock<graph::History>,
    calls: OnceLock<calls::CallTree>,
    indices: OnceLock<indices::Indices>,
    subject: OnceLock<graph::Subject>,
    /// Shared by the growing versions of one live recording.
    pub(crate) steps: OnceLock<Arc<Mutex<CallSteps>>>,
    shapes: OnceLock<shapes::ShapeInfo>,
    pub(crate) dp: OnceLock<dp::DpAnalysis>,
}
impl Session {
    pub fn graph_history(&self) -> &graph::History {
        self.analyses()
            .graph
            .get_or_init(|| graph::History::build(self))
    }
    /// What the Graph tab is about. It looks at some steps of the run, and
    /// asks for the shapes.
    pub fn graph_subject(&self) -> &graph::Subject {
        self.analyses()
            .subject
            .get_or_init(|| graph::Subject::of(self))
    }
    pub fn shape_info(&self) -> &shapes::ShapeInfo {
        self.analyses().shapes.get_or_init(|| {
            self.find_shapes_until(&Stop::default())
                .expect("nothing stops it")
        })
    }
    /// The program's text is read once, which takes no time to speak of.
    pub fn indices(&self) -> &indices::Indices {
        self.analyses()
            .indices
            .get_or_init(|| indices::Indices::read(self.source()))
    }
    pub fn call_tree(&self) -> &calls::CallTree {
        self.analyses()
            .calls
            .get_or_init(|| calls::build_call_tree(self))
    }
    fn call_steps(&self) -> &Mutex<CallSteps> {
        self.analyses().steps.get_or_init(|| {
            let mut steps = CallSteps::default();
            steps.extend(self);
            Arc::new(Mutex::new(steps))
        })
    }
    /// Readies [`step_over`](Self::step_over) and [`step_out`](Self::step_out),
    /// which reads every row once.
    pub fn index_calls(&self) {
        self.call_steps();
    }
    /// The first step after `step` in the same invocation or an outer one.
    /// `None`: there is none (yet, in a live recording).
    pub fn step_over(&self, step: usize) -> Option<usize> {
        let to = self.call_steps().lock().unwrap().over(step)?;
        (to < self.rows()).then_some(to)
    }
    /// The first step after the invocation on top at `step` has returned.
    pub fn step_out(&self, step: usize) -> Option<usize> {
        let to = self.call_steps().lock().unwrap().out(step)?;
        (to < self.rows()).then_some(to)
    }
}
pub mod boundaries;
pub mod calls;
pub mod dp;
pub mod graph;
pub mod heap_tree;
pub mod indices;
pub mod lists;
mod run;
pub mod shapes;
mod stop;
pub use stop::Stop;
