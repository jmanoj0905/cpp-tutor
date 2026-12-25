//! The `cpp-tutor` command line: records programs in the recorder image,
//! runs the equivalence gates, shows a step and benchmarks the pipeline.
pub mod bench;
pub mod gate;
pub use jsonv;
pub mod record;
pub mod scale;
pub mod show;
pub mod uidiff;
pub mod uireport;
