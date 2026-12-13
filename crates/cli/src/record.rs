//! Compatibility facade for the phase 2 CLI recording API.
pub use runner::{
    end_of_trace_error, parse_compile_error, CompileError, Lang, Limits, RecordError, Recording,
    IMAGE, LOG_BUDGET, WALL_TIMEOUT,
};
use std::path::{Path, PathBuf};

pub fn record(src: &str, lang: Lang, stdin: &str) -> Result<Recording, RecordError> {
    runner::record_compat(src, lang, stdin)
}
pub fn record_with(
    src: &str,
    lang: Lang,
    stdin: &str,
    limits: &Limits,
) -> Result<Recording, RecordError> {
    runner::record_with(src, lang, stdin, limits)
}
pub fn record_uncached(src: &str, lang: Lang, stdin: &str) -> Result<Recording, RecordError> {
    runner::record_uncached(src, lang, stdin)
}
pub fn runs_dir() -> Result<PathBuf, RecordError> {
    runner::runs_dir()
}
pub fn from_path(p: &Path) -> Lang {
    Lang::from_path(p)
}
