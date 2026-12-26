//! cpp-tutor engine: turns a tracelog recording into per-step memory views.

pub mod analysis;
mod blocks;
mod builder;
mod checkpoints;
pub mod decode;
pub mod diff;
pub mod dwarf;
pub mod frames;
pub mod fxhash;
pub mod json;
mod live;
pub mod memory;
pub mod model;
pub mod names;
mod output;
pub mod program;
mod reads;
mod segments;
pub mod session;
pub mod steps;
pub mod store;
pub mod stream;
pub mod ub;

pub use builder::{FeedStats, TraceBuilder};
pub use live::{Advance, LiveSession};
pub use memory::{Access, Allocation, Init, MemoryView, PAGE_SIZE};
pub use segments::LogRange;
pub use session::{Session, SessionError, SessionRow};
pub use store::{
    Event, ForwardReplay, IndexError, Segment, StepInfo, StoreStats, Trace, CHECKPOINT_EVERY,
};
