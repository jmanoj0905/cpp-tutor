//! Binary trace log written by the Valgrind recorder and read by the engine.
//! See FORMAT.md for the normative layout.
pub mod format;
pub mod reader;
pub mod writer;

pub use format::{Arch, DirtyLine, Header, StepRec, LINE_SIZE};
pub use reader::{
    LineIter, LogError, LogReader, ParseError, Parsed, PrefixCursor, Record, RecordIter,
};
pub use writer::LogWriter;
