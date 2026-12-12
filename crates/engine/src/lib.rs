//! cpp-tutor engine: turns a tracelog recording into per-step memory views.

pub mod decode;
pub mod dwarf;
pub mod frames;
pub mod fxhash;
pub mod json;
pub mod memory;
pub mod model;
pub mod program;
pub mod steps;
pub mod store;

pub use memory::{Access, Allocation, Init, MemoryView, PAGE_SIZE};
pub use store::{Event, IndexError, Segment, StepInfo, Trace, CHECKPOINT_EVERY};
