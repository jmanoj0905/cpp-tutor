//! Whole-trace results belong to one recording and are shared by its views.

use crate::Session;
use std::sync::OnceLock;

/// Each result is initialized just once per recording.
#[derive(Default)]
pub struct Analyses {
    graph: OnceLock<graph::History>,
    calls: OnceLock<calls::CallTree>,
    shapes: OnceLock<shapes::ShapeInfo>,
    pub(crate) dp: OnceLock<dp::DpAnalysis>,
}
impl Session {
    pub fn graph_history(&self) -> &graph::History {
        self.analyses()
            .graph
            .get_or_init(|| graph::History::build(self))
    }
    pub fn shape_info(&self) -> &shapes::ShapeInfo {
        self.analyses()
            .shapes
            .get_or_init(|| shapes::confirm_shape_types(self))
    }
    pub fn call_tree(&self) -> &calls::CallTree {
        self.analyses()
            .calls
            .get_or_init(|| calls::build_call_tree(self))
    }
}
pub mod calls;
pub mod dp;
pub mod graph;
pub mod heap_tree;
pub mod shapes;
