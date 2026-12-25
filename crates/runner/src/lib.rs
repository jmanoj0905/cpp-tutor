//! `record`: compile and record a program in the recorder image.
//!
//! A run lives in `$HOME/.cache/cpp-tutor/runs/<hash>/`, keyed by the source,
//! language, stdin and the recorder image id, and is reused on a hit. A miss
//! records into a temp dir next to it and renames it into place, so a run
//! dir is always complete.

use std::collections::hash_map::DefaultHasher;
use std::fmt;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

mod cache;
mod docker;
mod preflight;
pub use cache::{enforce_cap, DEFAULT_CACHE_CAP};
pub use docker::WarmContainer;
pub use preflight::{preflight, EnvStatus};

/// Per-call suffix for temp dirs and container names: the pid alone would
/// collide when two threads of one process record the same input.
static CALL_SEQ: AtomicU64 = AtomicU64::new(0);

fn call_suffix() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        CALL_SEQ.fetch_add(1, Ordering::Relaxed)
    )
}

pub const IMAGE: &str = "cpp-tutor-recorder:dev";
/// Wall budget for compile + record, as the old tracer's VALGRIND_WALL_SECONDS.
pub const WALL_TIMEOUT: Duration = Duration::from_secs(180);
/// Log size past which the run is killed and the partial log kept, as the
/// old tracer's VGTRACE_BYTE_BUDGET.
pub const LOG_BUDGET: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lang {
    C,
    Cpp,
}

impl Lang {
    /// The `record.sh` argument.
    pub fn arg(self) -> &'static str {
        match self {
            Lang::C => "c",
            Lang::Cpp => "cpp",
        }
    }
    /// The source file name, which is also `--source-filename`.
    pub fn file_name(self) -> &'static str {
        match self {
            Lang::C => "usercode.c",
            Lang::Cpp => "usercode.cpp",
        }
    }
    /// `.c` is C; anything else is C++.
    pub fn from_path(p: &Path) -> Lang {
        match p.extension().and_then(|e| e.to_str()) {
            Some("c") => Lang::C,
            _ => Lang::Cpp,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileError {
    pub message: String,
    pub line: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct Recording {
    pub dir: PathBuf,
    pub exe: PathBuf,
    pub log: PathBuf,
    pub compile_error: Option<CompileError>,
    /// Valgrind's "Process terminating" text from `valgrind.log`, for a run
    /// that died of a fatal signal (uncaught exception, `abort()`, failed
    /// `assert`, segfault): see [`end_of_trace_error`].
    pub end_error: Option<String>,
    /// Per-stage timeline of the run that produced this recording; `None`
    /// for a cache hit or a path that doesn't time its stages.
    pub stages: Option<StageTimes>,
}

/// When each stage of one run finished, relative to the instant the
/// runner was asked to record. Guest stages (`compile_end`,
/// `valgrind_start`, `record_end`) come from `record.sh`'s `timings` file,
/// placed on the host clock by centring the guest's `start..record_end`
/// span inside the host's `exec_start..exec_end`; `None` when the guest
/// didn't reach that stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StageTimes {
    pub exec_start: Duration,
    pub compile_end: Option<Duration>,
    pub valgrind_start: Option<Duration>,
    pub record_end: Option<Duration>,
    pub exec_end: Duration,
    pub copied: Duration,
}

impl StageTimes {
    /// Aligns the guest's `timings` lines with the host stamps.
    pub fn from_host_and_guest(
        exec_start: Duration,
        exec_end: Duration,
        copied: Duration,
        guest: &[(String, u128)],
    ) -> StageTimes {
        let at = |name: &str| guest.iter().find(|(n, _)| n == name).map(|&(_, ns)| ns);
        let mut st = StageTimes {
            exec_start,
            exec_end,
            copied,
            ..StageTimes::default()
        };
        let Some(start) = at("start") else {
            return st;
        };
        let last = ["record_end", "valgrind_start", "compile_end"]
            .iter()
            .find_map(|n| at(n))
            .unwrap_or(start);
        let guest_total = Duration::from_nanos(last.saturating_sub(start) as u64);
        let span = exec_end.saturating_sub(exec_start);
        let origin = exec_start + span.saturating_sub(guest_total) / 2;
        let place = |name: &str| {
            at(name).map(|ns| {
                (origin + Duration::from_nanos(ns.saturating_sub(start) as u64))
                    .clamp(exec_start, exec_end)
            })
        };
        st.compile_end = place("compile_end");
        st.valgrind_start = place("valgrind_start");
        st.record_end = place("record_end");
        st
    }
}

/// Parses `record.sh`'s `timings` file: one `<stage> <ns>` per line.
/// Lines of any other shape are skipped.
pub fn parse_timings(text: &str) -> Vec<(String, u128)> {
    text.lines()
        .filter_map(|line| {
            let mut it = line.split_whitespace();
            let (name, ns) = (it.next()?, it.next()?);
            if it.next().is_some() {
                return None;
            }
            Some((name.to_string(), ns.parse().ok()?))
        })
        .collect()
}

impl Recording {
    /// Remove this run's directory after its log and executable are no longer needed.
    pub fn remove_dir(self) -> std::io::Result<()> {
        fs::remove_dir_all(self.dir)
    }
}

#[derive(Debug)]
pub enum RecordError {
    /// `$HOME` is unset.
    NoHome,
    /// `docker image inspect` failed: the recorder image is not built.
    ImageMissing(String),
    Io(std::io::Error),
    /// The caller cancelled an active Docker recording.
    Cancelled,
    /// A speculative run hit its (lowered) wall limit before anyone
    /// adopted it. Nothing is cached for it.
    SpeculativeTimeout,
    /// `record.sh` exited with an unexpected status.
    Recorder {
        status: Option<i32>,
        stderr: String,
    },
}

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecordError::NoHome => write!(f, "HOME is not set"),
            RecordError::ImageMissing(e) => write!(
                f,
                "recorder image {IMAGE} not found (docker build -t {IMAGE} recorder/): {e}"
            ),
            RecordError::Io(e) => write!(f, "{e}"),
            RecordError::Cancelled => write!(f, "recording cancelled"),
            RecordError::SpeculativeTimeout => {
                write!(f, "speculative recording hit its time limit")
            }
            RecordError::Recorder { status, stderr } => {
                write!(f, "recorder failed (status {status:?}): {stderr}")
            }
        }
    }
}

impl std::error::Error for RecordError {}

impl From<std::io::Error> for RecordError {
    fn from(e: std::io::Error) -> Self {
        RecordError::Io(e)
    }
}

/// Watchdog limits for one run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Limits {
    pub wall: Duration,
    pub log_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            wall: WALL_TIMEOUT,
            log_bytes: LOG_BUDGET,
        }
    }
}

/// Marker written last into a finished run dir: `ok`, `compile_error`, or
/// [`WALL_TIMEOUT_STATUS`].
const STATUS_FILE: &str = "status";

/// The status of a run the watchdog killed on the wall clock. Its partial
/// log is used once but never served from the cache: a busy machine can
/// time out a run that finishes on a retry. (A log-budget kill is a
/// property of the program, so it stays cached as `ok`.)
const WALL_TIMEOUT_STATUS: &str = "wall_timeout";

/// A run's wall-clock limit that another thread can raise while it runs:
/// a speculative run starts with a short limit, and adopting it lifts the
/// limit to [`WALL_TIMEOUT`].
#[derive(Debug, Clone)]
pub struct WallLimit(std::sync::Arc<AtomicU64>);

impl WallLimit {
    pub fn new(limit: Duration) -> Self {
        WallLimit(std::sync::Arc::new(
            AtomicU64::new(limit.as_millis() as u64),
        ))
    }
    pub fn get(&self) -> Duration {
        Duration::from_millis(self.0.load(Ordering::Acquire))
    }
    /// Raises the limit to the normal [`WALL_TIMEOUT`].
    pub fn lift(&self) {
        self.0
            .fetch_max(WALL_TIMEOUT.as_millis() as u64, Ordering::AcqRel);
    }
    pub fn is_lifted(&self) -> bool {
        self.get() >= WALL_TIMEOUT
    }
}

impl Default for WallLimit {
    fn default() -> Self {
        WallLimit::new(WALL_TIMEOUT)
    }
}

/// The cache key of `req` under the recorder image `image_id` with the
/// default limits: the key a real run and a speculative run share.
pub fn run_key_for(req: &RecordRequest, image_id: &str) -> String {
    run_key(&req.src, req.lang, &req.stdin, image_id, &Limits::default())
}

/// Whether `dir` holds a finished run the cache will serve.
fn servable(dir: &Path) -> bool {
    fs::read_to_string(dir.join(STATUS_FILE)).is_ok_and(|s| match s.trim() {
        WALL_TIMEOUT_STATUS => false,
        "compile_error" => has_diagnostics(dir),
        _ => true,
    })
}

/// Whether the compiler left a message. An exit status of 2 without one is
/// not a compile error: the container's shell also exits 2 when it cannot
/// open a shared file, before `record.sh` runs at all.
fn has_diagnostics(dir: &Path) -> bool {
    fs::metadata(dir.join("gcc.stderr")).is_ok_and(|m| m.len() > 0)
}

/// The finished run in `dir`, if the cache may serve it. A finished run it
/// may not serve is removed, so the program is recorded again.
fn take_cached(dir: &Path, lang: Lang) -> Option<Result<Recording, RecordError>> {
    if servable(dir) {
        let _ = fs::write(dir.join(".accessed"), "");
        return Some(recording_at(dir.to_owned(), lang));
    }
    if dir.join(STATUS_FILE).is_file() {
        let _ = fs::remove_dir_all(dir);
    }
    None
}

/// Whether the run cache holds a finished, servable run for `key` (from
/// [`run_key_for`]).
pub fn is_cached(key: &str) -> bool {
    runs_dir().is_ok_and(|runs| servable(&runs.join(key)))
}

pub fn runs_dir() -> Result<PathBuf, RecordError> {
    let home = std::env::var_os("HOME").ok_or(RecordError::NoHome)?;
    Ok(PathBuf::from(home).join(".cache/cpp-tutor/runs"))
}

fn image_id() -> Result<String, RecordError> {
    let out = preflight::control(&["image", "inspect", "-f", "{{.Id}}", IMAGE])?;
    if !out.status.success() {
        return Err(RecordError::ImageMissing(
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Cache key. DefaultHasher is stable within a build, which is all a cache
/// needs: a different toolchain at worst re-records.
/// Non-default limits are part of the key, so a run cut short by a test's
/// tight limit never stands in for a full one.
fn run_key(src: &str, lang: Lang, stdin: &str, image: &str, limits: &Limits) -> String {
    let mut h = DefaultHasher::new();
    "cpp-tutor-record-v1".hash(&mut h);
    src.hash(&mut h);
    lang.hash(&mut h);
    stdin.hash(&mut h);
    image.hash(&mut h);
    if *limits != Limits::default() {
        limits.hash(&mut h);
    }
    format!("{:016x}", h.finish())
}

fn recording_at(dir: PathBuf, lang: Lang) -> Result<Recording, RecordError> {
    let status = fs::read_to_string(dir.join(STATUS_FILE))?;
    let compile_error = if status.trim() == "compile_error" {
        let stderr = fs::read(dir.join("gcc.stderr")).unwrap_or_default();
        Some(parse_compile_error(&String::from_utf8_lossy(&stderr), lang))
    } else {
        None
    };
    let end_error = if compile_error.is_none() {
        fs::read(dir.join("valgrind.log"))
            .ok()
            .and_then(|b| end_of_trace_error(&String::from_utf8_lossy(&b)))
    } else {
        None
    };
    Ok(Recording {
        exe: dir.join("usercode.exe"),
        log: dir.join("run.tlog"),
        dir,
        compile_error,
        end_error,
        stages: None,
    })
}

pub fn record_compat(src: &str, lang: Lang, stdin: &str) -> Result<Recording, RecordError> {
    record_with(src, lang, stdin, &Limits::default())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Compiling,
    Recording,
    Done,
}

#[derive(Debug, Clone)]
pub struct RecordRequest {
    pub src: String,
    pub lang: Lang,
    pub stdin: String,
}

#[derive(Debug, Clone, Default)]
pub struct CancelToken(std::sync::Arc<std::sync::atomic::AtomicBool>);
impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// Cancellable recording entry point used by the desktop app.
pub fn record(
    req: &RecordRequest,
    cancel: &CancelToken,
    progress: &dyn Fn(Phase),
) -> Result<Recording, RecordError> {
    if cancel.is_cancelled() {
        return Err(RecordError::Cancelled);
    }
    progress(Phase::Compiling);
    let rec = record_cancellable(
        &req.src,
        req.lang,
        &req.stdin,
        &Limits::default(),
        cancel,
        progress,
    )?;
    progress(Phase::Done);
    Ok(rec)
}

/// [`record`] with explicit watchdog limits.
pub fn record_with(
    src: &str,
    lang: Lang,
    stdin: &str,
    limits: &Limits,
) -> Result<Recording, RecordError> {
    record_internal(src, lang, stdin, limits, None, &|_| {})
}

fn record_cancellable(
    src: &str,
    lang: Lang,
    stdin: &str,
    limits: &Limits,
    cancel: &CancelToken,
    progress: &dyn Fn(Phase),
) -> Result<Recording, RecordError> {
    record_internal(src, lang, stdin, limits, Some(cancel), progress)
}

fn record_internal(
    src: &str,
    lang: Lang,
    stdin: &str,
    limits: &Limits,
    cancel: Option<&CancelToken>,
    progress: &dyn Fn(Phase),
) -> Result<Recording, RecordError> {
    if cancel.is_some_and(CancelToken::is_cancelled) {
        return Err(RecordError::Cancelled);
    }
    let image = image_id()?;
    let runs = runs_dir()?;
    let key = run_key(src, lang, stdin, &image, limits);
    let dir = runs.join(&key);
    if let Some(hit) = take_cached(&dir, lang) {
        return hit;
    }

    fs::create_dir_all(&runs)?;
    let suffix = call_suffix();
    let tmp = runs.join(format!("{key}.tmp-{suffix}"));
    fs::create_dir(&tmp)?;
    fs::write(tmp.join(lang.file_name()), src)?;

    let result = run_container(
        &tmp,
        &format!("{key}-{suffix}"),
        lang,
        stdin,
        limits,
        cancel,
        progress,
    );
    let status = match result {
        Ok(s) => s,
        Err(e) => {
            if !matches!(e, RecordError::Cancelled) {
                let _ = fs::write(tmp.join(STATUS_FILE), "failed");
            }
            let _ = enforce_cap(&runs, DEFAULT_CACHE_CAP);
            return Err(e);
        }
    };
    fs::write(tmp.join(STATUS_FILE), status)?;

    if dir.exists() {
        // Another process finished the same run first; use theirs.
        let _ = fs::remove_dir_all(&tmp);
    } else if let Err(e) = fs::rename(&tmp, &dir) {
        if !dir.join(STATUS_FILE).is_file() {
            return Err(e.into());
        }
        let _ = fs::remove_dir_all(&tmp);
    }
    let rec = recording_at(dir, lang)?;
    enforce_cap(&runs, DEFAULT_CACHE_CAP)?;
    if cancel.is_some_and(CancelToken::is_cancelled) {
        return Err(RecordError::Cancelled);
    }
    Ok(rec)
}

/// Records `src` without the cache, into a fresh run dir the caller owns
/// and removes (for timing a cold recording: `cpp-tutor bench`).
pub fn record_uncached(src: &str, lang: Lang, stdin: &str) -> Result<Recording, RecordError> {
    image_id()?;
    let runs = runs_dir()?;
    fs::create_dir_all(&runs)?;
    let suffix = call_suffix();
    let dir = runs.join(format!("uncached-{suffix}"));
    fs::create_dir(&dir)?;
    fs::write(dir.join(lang.file_name()), src)?;
    match run_container(
        &dir,
        &format!("uncached-{suffix}"),
        lang,
        stdin,
        &Limits::default(),
        None,
        &|_| {},
    ) {
        Ok(status) => {
            fs::write(dir.join(STATUS_FILE), status)?;
            let rec = recording_at(dir, lang)?;
            enforce_cap(&runs, DEFAULT_CACHE_CAP)?;
            Ok(rec)
        }
        Err(e) => {
            let _ = fs::write(dir.join(STATUS_FILE), "failed");
            let _ = enforce_cap(&runs, DEFAULT_CACHE_CAP);
            Err(e)
        }
    }
}

/// Runs `record.sh` in a fresh container on `dir`. Returns the status-file
/// word (`ok` or `compile_error`).
fn run_container(
    dir: &Path,
    run_id: &str,
    lang: Lang,
    stdin: &str,
    limits: &Limits,
    cancel: Option<&CancelToken>,
    progress: &dyn Fn(Phase),
) -> Result<&'static str, RecordError> {
    let name = format!("cpp-tutor-rec-{run_id}");
    let mount = format!("{}:/work", dir.display());
    let out = fs::File::create(dir.join("docker.stdout"))?;
    let err = fs::File::create(dir.join("docker.stderr"))?;
    let mut child = Command::new("docker")
        .args(["run", "--rm", "-i", "--name", &name])
        .args(["--net=none", "--cap-drop", "all", "--memory=4g", "--cpus=1"])
        .args(["--pids-limit=128", "-v", &mount, IMAGE])
        .args(["/recorder/record.sh", lang.arg()])
        .stdin(Stdio::piped())
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err))
        .spawn()?;

    // Feed stdin from a thread and close it, as run_cpp_backend.py does; a
    // program that never reads it just makes the write fail at exit.
    let input = stdin.as_bytes().to_vec();
    let mut pipe = child.stdin.take().expect("piped stdin");
    let feeder = thread::spawn(move || {
        let _ = pipe.write_all(&input);
    });

    // Watchdog: wall clock and log size. A kill keeps the partial log,
    // which the reader delivers up to its last complete record.
    let log = dir.join("run.tlog");
    let deadline = Instant::now() + limits.wall;
    let mut wall_timeout = false;
    let mut recording_phase = false;
    let status = loop {
        if cancel.is_some_and(CancelToken::is_cancelled) {
            let _ = preflight::control(&["kill", &name]);
            let _ = child.kill();
            let _ = child.wait();
            let _ = feeder.join();
            let _ = fs::write(dir.join("status"), "cancelled\n");
            return Err(RecordError::Cancelled);
        }
        if !recording_phase && dir.join("usercode.exe").is_file() {
            recording_phase = true;
            progress(Phase::Recording);
        }
        if let Some(s) = child.try_wait()? {
            break Some(s);
        }
        let too_big = fs::metadata(&log)
            .map(|m| m.len() > limits.log_bytes)
            .unwrap_or(false);
        if too_big || Instant::now() > deadline {
            wall_timeout = !too_big;
            // Killing the docker client does not stop the container.
            let _ = preflight::control(&["kill", &name]);
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::write(
                dir.join("watchdog"),
                if too_big {
                    "log budget\n"
                } else {
                    "wall timeout\n"
                },
            );
            break None;
        }
        thread::sleep(Duration::from_millis(50));
    };
    let _ = feeder.join();

    let word = status_word(status.map(|s| s.code()), wall_timeout)
        .filter(|w| *w != "compile_error" || has_diagnostics(dir));
    word.ok_or_else(|| RecordError::Recorder {
        status: status.and_then(|s| s.code()),
        stderr: fs::read_to_string(dir.join("docker.stderr")).unwrap_or_default(),
    })
}

/// Maps `record.sh`'s exit status to the status-file word of a recorded
/// run, or None for a failure. `None` (outer) means the watchdog killed the
/// run, which keeps its partial log: `ok` for the log budget, or
/// [`WALL_TIMEOUT_STATUS`] (never a cache hit) for the wall clock.
/// record.sh: 0 recorded, 2 compile error, 3 Valgrind itself failed (no
/// usable log, or an internal error in valgrind.log), 64 usage.
fn status_word(code: Option<Option<i32>>, wall_timeout: bool) -> Option<&'static str> {
    match code {
        None if wall_timeout => Some(WALL_TIMEOUT_STATUS),
        None => Some("ok"),
        Some(Some(0)) => Some("ok"),
        Some(Some(2)) => Some("compile_error"),
        Some(_) => None,
    }
}

/// The old pipeline's `--end-of-trace-error-msg`, read from Valgrind's
/// messages exactly as `run_cpp_backend.py` read its stderr: every line
/// matching `==\d+== (.*)$` gives a message (right-stripped); from the
/// first message containing `Process terminating` up to the next empty
/// one, the messages are joined with `\n`. `None` when there is no such
/// block (a normal exit). The old pipeline only looked when Valgrind
/// exited non-zero; the engine applies that half (it ignores the text for
/// a run whose `END` is 0).
pub fn end_of_trace_error(valgrind_log: &str) -> Option<String> {
    let mut lines: Vec<&str> = Vec::new();
    let mut in_block = false;
    for line in valgrind_log.lines() {
        let Some(msg) = valgrind_msg(line) else {
            continue;
        };
        let msg = msg.trim_end();
        if msg.contains("Process terminating") {
            in_block = true;
        }
        if in_block && msg.is_empty() {
            in_block = false;
        }
        if in_block {
            lines.push(msg);
        }
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// `re.match(r'==\d+== (.*)$', line)`: the text after `==<pid>== `.
fn valgrind_msg(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("==")?;
    let (pid, rest) = split_digits(rest);
    if pid.is_empty() {
        return None;
    }
    rest.strip_prefix("== ")
}

/// Parses GCC's stderr the way `run_cpp_backend.py` does: the first line
/// matching `usercode.<ext>:(\d+):(\d+):.+?(error:.*$)` wins; failing that,
/// the first line containing `undefined ` (a linker error) gives its last
/// `:`-separated field, and its line number when the first field names the
/// source file.
pub fn parse_compile_error(stderr: &str, lang: Lang) -> CompileError {
    let fname = lang.file_name();
    for line in stderr.lines() {
        if let Some((lineno, msg)) = match_error_line(line, fname) {
            return CompileError {
                message: msg,
                line: Some(lineno),
            };
        }
        if line.contains("undefined ") {
            let parts: Vec<&str> = line.split(':').collect();
            let message = parts.last().map(|s| s.trim()).unwrap_or("").to_string();
            let mut lineno = None;
            if parts[0].contains(fname) && parts.len() > 1 {
                lineno = parts[1].trim().parse::<u32>().ok();
            }
            return CompileError {
                message,
                line: lineno,
            };
        }
    }
    CompileError {
        message: "unknown compiler error".to_string(),
        line: None,
    }
}

/// `fname:(\d+):(\d+):.+?(error:.*$)`, searched anywhere in `line`.
fn match_error_line(line: &str, fname: &str) -> Option<(u32, String)> {
    let mut from = 0;
    while let Some(off) = line[from..].find(fname) {
        let start = from + off;
        from = start + 1;
        let rest = &line[start + fname.len()..];
        let Some(rest) = rest.strip_prefix(':') else {
            continue;
        };
        let (lineno, rest) = split_digits(rest);
        let Some(rest) = rest.strip_prefix(':') else {
            continue;
        };
        let (col, rest) = split_digits(rest);
        let Some(rest) = rest.strip_prefix(':') else {
            continue;
        };
        if lineno.is_empty() || col.is_empty() {
            continue;
        }
        // `.+?` needs at least one character before `error:`.
        let Some(first) = rest.chars().next() else {
            continue;
        };
        let skip = first.len_utf8();
        let Some(at) = rest[skip..].find("error:") else {
            continue;
        };
        let Ok(n) = lineno.parse::<u32>() else {
            continue;
        };
        return Some((n, rest[skip + at..].trim().to_string()));
    }
    None
}

fn split_digits(s: &str) -> (&str, &str) {
    let n = s.bytes().take_while(u8::is_ascii_digit).count();
    s.split_at(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_first_error_line() {
        let s = "usercode.cpp: In function 'int solve(int)':\n\
                 usercode.cpp:10:25: error: 'INT_MAX' was not declared in this scope\n\
                 usercode.cpp:12:3: error: later\n";
        let ce = parse_compile_error(s, Lang::Cpp);
        assert_eq!(ce.line, Some(10));
        assert_eq!(
            ce.message,
            "error: 'INT_MAX' was not declared in this scope"
        );
    }

    #[test]
    fn fatal_error_and_c_file_name() {
        let s = "usercode.c:1:10: fatal error: nope.h: No such file or directory\n";
        let ce = parse_compile_error(s, Lang::C);
        assert_eq!(ce.line, Some(1));
        assert_eq!(ce.message, "error: nope.h: No such file or directory");
        // The C++ name does not match a C diagnostic.
        assert_eq!(parse_compile_error(s, Lang::Cpp).line, None);
    }

    #[test]
    fn linker_error() {
        let s = "/usr/bin/ld: /tmp/ccX.o: in function `main':\n\
                 usercode.cpp:2: undefined reference to `f()'\n";
        let ce = parse_compile_error(s, Lang::Cpp);
        assert_eq!(ce.message, "undefined reference to `f()'");
        assert_eq!(ce.line, Some(2));
    }

    #[test]
    fn unknown_error() {
        let ce = parse_compile_error("collect2: something odd\n", Lang::Cpp);
        assert_eq!(
            ce,
            CompileError {
                message: "unknown compiler error".into(),
                line: None
            }
        );
    }

    #[test]
    fn compile_error_without_a_message_is_never_served() {
        let dir = std::env::temp_dir().join(format!("runner-silent-error-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(STATUS_FILE), "compile_error").unwrap();
        assert!(!servable(&dir), "no gcc.stderr");
        fs::write(dir.join("gcc.stderr"), "").unwrap();
        assert!(!servable(&dir), "empty gcc.stderr");
        assert!(take_cached(&dir, Lang::Cpp).is_none());
        assert!(!dir.exists(), "the bad entry is dropped");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(STATUS_FILE), "compile_error").unwrap();
        fs::write(dir.join("gcc.stderr"), "usercode.cpp:3:5: error: no").unwrap();
        let hit = take_cached(&dir, Lang::Cpp).unwrap().unwrap();
        assert_eq!(hit.compile_error.unwrap().line, Some(3));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_recorded_runs_are_cached() {
        assert_eq!(status_word(None, false), Some("ok")); // log-budget kill
                                                          // a wall-timeout kill is recorded but never a cache hit
        assert_eq!(status_word(None, true), Some(WALL_TIMEOUT_STATUS));
        assert_eq!(status_word(Some(Some(0)), false), Some("ok"));
        assert_eq!(status_word(Some(Some(2)), false), Some("compile_error"));
        assert_eq!(status_word(Some(Some(3)), false), None); // valgrind failed
        assert_eq!(status_word(Some(Some(64)), false), None);
        assert_eq!(status_word(Some(Some(125)), false), None); // docker run error
        assert_eq!(status_word(Some(None), false), None); // docker client killed
    }

    #[test]
    fn end_of_trace_error_is_the_process_terminating_block() {
        let log = "==12== Memcheck, a memory error detector\n\
                   ==12== Command: ./usercode.exe\n\
                   ==12== \n\
                   ==12== Process terminating with default action of signal 6 (SIGABRT)\n\
                   ==12==    at 0x4C67468: __pthread_kill_implementation (pthread_kill.c:44)\n\
                   ==12==    by 0x4000B7B: main (usercode.cpp:22)\n\
                   ==12== \n\
                   ==12== HEAP SUMMARY:\n\
                   ==12==     in use at exit: 0 bytes in 0 blocks\n";
        assert_eq!(
            end_of_trace_error(log).as_deref(),
            Some(
                "Process terminating with default action of signal 6 (SIGABRT)\n   \
                 at 0x4C67468: __pthread_kill_implementation (pthread_kill.c:44)\n   \
                 by 0x4000B7B: main (usercode.cpp:22)"
            )
        );
        // A normal exit has no block; non-Valgrind lines are ignored.
        assert_eq!(
            end_of_trace_error("==3== HEAP SUMMARY:\nProcess terminating\n==3== \n"),
            None
        );
        // The block runs to the end of the log when no empty message ends it.
        assert_eq!(
            end_of_trace_error("==7== Process terminating x  \n==7==    at f\n").as_deref(),
            Some("Process terminating x\n   at f")
        );
    }

    #[test]
    fn call_suffixes_are_unique_within_a_process() {
        assert_ne!(call_suffix(), call_suffix());
    }

    #[test]
    fn key_depends_on_every_input() {
        let d = Limits::default();
        let k = run_key("a", Lang::Cpp, "", "img", &d);
        assert_eq!(k, run_key("a", Lang::Cpp, "", "img", &d));
        assert_ne!(k, run_key("b", Lang::Cpp, "", "img", &d));
        assert_ne!(k, run_key("a", Lang::C, "", "img", &d));
        assert_ne!(k, run_key("a", Lang::Cpp, "x", "img", &d));
        assert_ne!(k, run_key("a", Lang::Cpp, "", "img2", &d));
        let tight = Limits {
            wall: Duration::from_secs(1),
            ..d
        };
        assert_ne!(k, run_key("a", Lang::Cpp, "", "img", &tight));
    }
}
