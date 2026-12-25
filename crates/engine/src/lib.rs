//! cpp-tutor engine: turns a tracelog recording into per-step memory views.

pub mod analysis;
mod builder;
mod segments;
pub use builder::{FeedStats, TraceBuilder};
pub use segments::LogRange;
pub mod decode;
pub mod diff;
pub mod dwarf;
pub mod frames;
pub mod fxhash;
pub mod json;
pub mod memory;
pub mod model;
pub mod program;
pub mod session;
pub mod steps;
pub mod store;
pub mod ub;

pub use memory::{Access, Allocation, Init, MemoryView, PAGE_SIZE};
pub use session::{Session, SessionError, SessionRow};
pub use store::{Event, IndexError, Segment, StepInfo, Trace, CHECKPOINT_EVERY};
