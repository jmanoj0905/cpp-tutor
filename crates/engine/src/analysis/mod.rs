//! Whole-trace results belong to one recording and are shared by its views.

use crate::Session;
use std::sync::OnceLock;

/// Each result is initialized just once per recording.
#[derive(Default)]
pub struct Analyses {
    calls: OnceLock<calls::CallTree>,
    shapes: OnceLock<shapes::ShapeInfo>,
}
impl Session {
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
pub mod heap_tree;
pub mod shapes;
