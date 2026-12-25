use crate::{
    parse_timings, recording_at, servable, CancelToken, Limits, Phase, RecordError, RecordRequest,
    Recording, StageTimes, WallLimit, LOG_BUDGET, WALL_TIMEOUT,
};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError},
        Mutex,
    },
    thread,
    time::{Duration, Instant},
};

static SEQ: AtomicU64 = AtomicU64::new(0);

/// A persistent recorder container. It mounts a private scratch directory,
/// serialized and emptied by the agent between runs, and a read-only control
/// directory holding the next run's source and stdin; cached user recordings are never mounted
/// into it. Runs go to a resident agent (`recorder/agent.sh`) over one
/// long-lived `docker exec`, so a run costs no exec of its own.
pub struct WarmContainer {
    // Only clients of this particular container share a scratch directory.
    // A second worker must be able to cancel independently of a long run.
    // The lock also owns the agent: `None` until (re)started.
    run_lock: Mutex<Option<Agent>>,
    name: String,
    scratch: PathBuf,
    ctl: PathBuf,
    runs: PathBuf,
    image_id: String,
}

/// The resident job agent: a `docker exec -i … agent.sh` client whose
/// stdin takes job lines and whose stdout lines arrive on `lines`.
struct Agent {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    /// The agent's pid inside the container, spared by guest kills.
    pid: String,
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// How long a killed run's agent gets to report `done` before it is
/// presumed dead and restarted.
const AGENT_SETTLE: Duration = Duration::from_secs(2);

/// `agent.sh`'s status for a job whose shared files it could not open.
const SHARE_LOST: i32 = 65;

/// How the agent's side of a job ended.
enum JobEnd {
    /// `done <status>` from the agent.
    Done(i32),
    /// The agent's exec ended (or never answered) mid-job.
    AgentLost,
}

impl WarmContainer {
    pub fn start() -> Result<Self, RecordError> {
        let image_id = super::image_id()?;
        let runs = super::runs_dir()?;
        fs::create_dir_all(&runs)?;
        let scratch = runs.join(format!(
            "warm-scratch-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&scratch)?;
        let ctl = scratch.with_file_name(format!(
            "{}-ctl",
            scratch.file_name().unwrap().to_string_lossy()
        ));
        fs::create_dir(&ctl)?;
        fs::write(ctl.join("stdin"), "")?;
        let name = format!(
            "cpp-tutor-recorder-warm-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        );
        let mount = format!("{}:/work", scratch.display());
        let ctl_mount = format!("{}:/ctl:ro", ctl.display());
        let started = super::preflight::control(&[
            "run",
            "-d",
            "--name",
            &name,
            "--net=none",
            "--cap-drop",
            "all",
            "--memory=4g",
            "--cpus=1",
            "--pids-limit=128",
            "-v",
            &mount,
            "-v",
            &ctl_mount,
            &image_id,
            // PID 1 adopts orphaned guest processes. Explicitly ignore
            // SIGCHLD so the kernel reaps them when a run is cancelled.
            // docker exec launches record.sh with its own signal state.
            "env",
            "--ignore-signal=CHLD",
            "sleep",
            "infinity",
        ]);
        if !started.as_ref().is_ok_and(|out| out.status.success()) {
            // A timed-out client may have created the container already.
            if started.is_err() {
                let _ = super::preflight::control(&["rm", "-f", &name]);
            }
            let _ = fs::remove_dir_all(&scratch);
            let _ = fs::remove_dir_all(&ctl);
            let out = started?;
            return Err(RecordError::Recorder {
                status: out.status.code(),
                stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
            });
        }
        let warm = Self {
            run_lock: Mutex::new(None),
            name,
            scratch,
            ctl,
            runs,
            image_id,
        };
        // Start the agent now, so the first run doesn't pay for it.
        let agent = warm.start_agent()?;
        *warm.run_lock.lock().unwrap_or_else(|e| e.into_inner()) = Some(agent);
        Ok(warm)
    }

    /// Kills every process but PID 1 (a previous agent included) and
    /// starts a fresh agent.
    fn start_agent(&self) -> Result<Agent, RecordError> {
        kill_guest_processes(&self.name, None);
        let mut child = Command::new("docker")
            .args(["exec", "-i", &self.name, "/recorder/agent.sh"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdin = child.stdin.take().expect("piped agent stdin");
        let stdout = child.stdout.take().expect("piped agent stdout");
        let (tx, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut agent = Agent {
            child,
            stdin,
            lines,
            pid: String::new(),
        };
        match agent.lines.recv_timeout(Duration::from_secs(10)) {
            Ok(line)
                if line
                    .strip_prefix("ready ")
                    .is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())) =>
            {
                agent.pid = line["ready ".len()..].to_string();
                Ok(agent)
            }
            other => Err(RecordError::Recorder {
                status: None,
                stderr: format!("recorder agent did not start: {other:?}"),
            }),
        }
    }

    pub fn record(
        &self,
        req: &RecordRequest,
        cancel: &CancelToken,
        progress: &dyn Fn(Phase),
    ) -> Result<Recording, RecordError> {
        self.record_inner(req, cancel, progress, true, &WallLimit::default())
    }

    /// A speculative run: cached under the normal key (default limits), but
    /// killed at `wall`, which may be lifted while it runs. Hitting a
    /// limit that is still below [`WALL_TIMEOUT`] returns
    /// [`RecordError::SpeculativeTimeout`] and caches nothing.
    pub fn record_with_wall(
        &self,
        req: &RecordRequest,
        cancel: &CancelToken,
        progress: &dyn Fn(Phase),
        wall: &WallLimit,
    ) -> Result<Recording, RecordError> {
        self.record_inner(req, cancel, progress, true, wall)
    }

    /// The recorder image this container runs (part of every run key).
    pub fn image_id(&self) -> &str {
        &self.image_id
    }

    /// Whether the cache holds a finished, servable run for `key`.
    pub fn has_cached(&self, key: &str) -> bool {
        servable(&self.runs.join(key))
    }

    /// Records into a fresh run directory, bypassing any result cache.
    pub fn record_uncached(
        &self,
        req: &RecordRequest,
        cancel: &CancelToken,
        progress: &dyn Fn(Phase),
    ) -> Result<Recording, RecordError> {
        self.record_inner(req, cancel, progress, false, &WallLimit::default())
    }

    fn record_inner(
        &self,
        req: &RecordRequest,
        cancel: &CancelToken,
        progress: &dyn Fn(Phase),
        use_cache: bool,
        wall: &WallLimit,
    ) -> Result<Recording, RecordError> {
        let asked = Instant::now();
        let mut slot = self.run_lock.lock().unwrap_or_else(|e| e.into_inner());
        if cancel.is_cancelled() {
            return Err(RecordError::Cancelled);
        }
        let limits = Limits::default();
        let key = super::run_key(&req.src, req.lang, &req.stdin, &self.image_id, &limits);
        let final_dir = self.runs.join(&key);
        if use_cache {
            if let Some(hit) = super::take_cached(&final_dir, req.lang) {
                progress(Phase::Done);
                return hit;
            }
        }
        let suffix = SEQ.fetch_add(1, Ordering::Relaxed);
        let target = self
            .runs
            .join(format!("{key}.tmp-warm-{}-{suffix}", std::process::id()));
        fs::create_dir(&target)?;
        fs::write(target.join(req.lang.file_name()), &req.src)?;
        fs::write(self.ctl.join("stdin"), &req.stdin)?;
        fs::write(self.ctl.join(req.lang.file_name()), &req.src)?;
        progress(Phase::Compiling);
        // An agent that died between runs (or mid-run, before reporting)
        // is restarted and the job sent again, once.
        let mut retried = false;
        let (exec_start, ended) = loop {
            let fail = |e: RecordError| {
                let _ = fs::write(target.join("status"), "failed");
                let _ = super::enforce_cap(&self.runs, super::DEFAULT_CACHE_CAP);
                e
            };
            if slot.is_none() {
                *slot = Some(self.start_agent().map_err(fail)?);
            }
            let agent = slot.as_mut().unwrap();
            let exec_start = asked.elapsed();
            let sent =
                writeln!(agent.stdin, "{}", req.lang.arg()).and_then(|_| agent.stdin.flush());
            let run = match sent {
                Ok(()) => self.watch(agent, cancel, progress, &target, wall),
                Err(_) => Watched::Ended(JobEnd::AgentLost),
            };
            match run {
                Watched::Ended(JobEnd::AgentLost) if !retried && !cancel.is_cancelled() => {
                    *slot = None;
                    retried = true;
                }
                // The guest could not open its shared files; the compiler
                // never ran. The agent is fine, so just send the job again.
                Watched::Ended(JobEnd::Done(code))
                    if !retried
                        && !cancel.is_cancelled()
                        && (code == SHARE_LOST
                            || code == 2 && !super::has_diagnostics(&self.scratch)) =>
                {
                    clean(&mut slot);
                    retried = true;
                }
                Watched::Ended(JobEnd::AgentLost) => {
                    *slot = None;
                    if cancel.is_cancelled() {
                        break (exec_start, Watched::Cancelled);
                    }
                    return Err(fail(RecordError::Recorder {
                        status: None,
                        stderr: "the recorder agent stopped".into(),
                    }));
                }
                w => {
                    if matches!(w, Watched::WallTimeout(_) | Watched::Cancelled) {
                        // Give the agent a moment to report the killed job;
                        // one that doesn't is restarted on the next run.
                        if !matches!(settle(agent), Some(JobEnd::Done(_))) {
                            *slot = None;
                        }
                    }
                    break (exec_start, w);
                }
            }
        };
        let exec_end = asked.elapsed();
        let (status, wall_timeout, log_budget) = match ended {
            Watched::Ended(JobEnd::Done(code)) => (Some(code), false, false),
            Watched::Ended(JobEnd::AgentLost) => unreachable!("handled above"),
            Watched::LogBudget(code) => (code, false, true),
            Watched::WallTimeout(true) => {
                clean(&mut slot);
                let _ = fs::remove_dir_all(&target);
                return Err(RecordError::SpeculativeTimeout);
            }
            Watched::WallTimeout(false) => (None, true, false),
            Watched::Cancelled => (None, false, false),
        };
        // The guest can leave a large log or stdout file behind. Never
        // copy those to the cache for a run the user just cancelled.
        if cancel.is_cancelled() || matches!(ended, Watched::Cancelled) {
            clean(&mut slot);
            let _ = fs::remove_dir_all(&target);
            return Err(RecordError::Cancelled);
        }
        for (fname, to) in [
            ("usercode.exe", "usercode.exe"),
            ("run.tlog", "run.tlog"),
            ("valgrind.log", "valgrind.log"),
            ("program.stdout", "program.stdout"),
            ("program.stderr", "program.stderr"),
            ("gcc.stderr", "gcc.stderr"),
            ("timings", "timings"),
            ("record.stdout", "docker.stdout"),
            ("record.stderr", "docker.stderr"),
        ] {
            let from = self.scratch.join(fname);
            if fs::symlink_metadata(&from)
                .map(|m| m.file_type().is_file())
                .unwrap_or(false)
            {
                fs::copy(from, target.join(to))?;
            }
        }
        let stages = StageTimes::from_host_and_guest(
            exec_start,
            exec_end,
            asked.elapsed(),
            &parse_timings(&fs::read_to_string(target.join("timings")).unwrap_or_default()),
        );
        clean(&mut slot);
        if cancel.is_cancelled() {
            let _ = fs::remove_dir_all(&target);
            return Err(RecordError::Cancelled);
        }
        let code = status;
        let word = match code {
            _ if log_budget => "ok",
            Some(0)
                if ["run.tlog", "valgrind.log"]
                    .iter()
                    .all(|f| target.join(f).is_file()) =>
            {
                "ok"
            }
            Some(2) if super::has_diagnostics(&target) => "compile_error",
            None if wall_timeout => super::WALL_TIMEOUT_STATUS,
            _ => {
                let stderr = fs::read_to_string(target.join("docker.stderr")).unwrap_or_default();
                let _ = fs::write(target.join("status"), "failed");
                let _ = super::enforce_cap(&self.runs, super::DEFAULT_CACHE_CAP);
                return Err(RecordError::Recorder {
                    status: code,
                    stderr,
                });
            }
        };
        fs::write(target.join("status"), word)?;
        if use_cache {
            if final_dir.exists() {
                let _ = fs::remove_dir_all(&target);
            } else if let Err(e) = fs::rename(&target, &final_dir) {
                if !final_dir.join(super::STATUS_FILE).is_file() {
                    return Err(e.into());
                }
                let _ = fs::remove_dir_all(&target);
            }
            super::enforce_cap(&self.runs, super::DEFAULT_CACHE_CAP)?;
            progress(Phase::Done);
            return with_stages(recording_at(final_dir, req.lang), stages);
        }
        super::enforce_cap(&self.runs, super::DEFAULT_CACHE_CAP)?;
        progress(Phase::Done);
        with_stages(recording_at(target, req.lang), stages)
    }

    /// Waits for the agent's `done` line for the job just sent, checking
    /// cancel and the watchdogs every 25 ms. Returns how the job ended and
    /// whether it reached the recording phase.
    fn watch(
        &self,
        agent: &mut Agent,
        cancel: &CancelToken,
        progress: &dyn Fn(Phase),
        target: &std::path::Path,
        wall: &WallLimit,
    ) -> Watched {
        let started = Instant::now();
        let mut recording = false;
        let mut log_budget = false;
        loop {
            if cancel.is_cancelled() {
                kill_guest_processes(&self.name, Some(&agent.pid));
                return Watched::Cancelled;
            }
            if !recording && self.scratch.join("usercode.exe").is_file() {
                recording = true;
                progress(Phase::Recording);
            }
            if !log_budget
                && fs::metadata(self.scratch.join("run.tlog"))
                    .map(|m| m.len() > LOG_BUDGET)
                    .unwrap_or(false)
            {
                log_budget = true;
                let _ = fs::write(target.join("watchdog"), "log budget\n");
                kill_guest_processes(&self.name, Some(&agent.pid));
            }
            match next_end(agent, Duration::from_millis(25)) {
                Some(JobEnd::Done(code)) if log_budget => return Watched::LogBudget(Some(code)),
                Some(end) => return Watched::Ended(end),
                None => {}
            }
            let limit = wall.get();
            if started.elapsed() >= limit {
                kill_guest_processes(&self.name, Some(&agent.pid));
                let _ = fs::write(target.join("watchdog"), "wall timeout\n");
                return Watched::WallTimeout(limit < WALL_TIMEOUT);
            }
        }
    }
}

fn with_stages(
    rec: Result<Recording, RecordError>,
    stages: StageTimes,
) -> Result<Recording, RecordError> {
    rec.map(|r| Recording {
        stages: Some(stages),
        ..r
    })
}

/// How a watched job finished.
enum Watched {
    Ended(JobEnd),
    /// The log-budget watchdog killed it; the agent's status if it reported.
    LogBudget(Option<i32>),
    /// The wall-clock watchdog killed it; `true` when the limit was a
    /// speculative one below [`WALL_TIMEOUT`].
    WallTimeout(bool),
    Cancelled,
}

/// The next `done` line within `wait`, skipping any other output. `None`
/// on timeout.
fn next_end(agent: &Agent, wait: Duration) -> Option<JobEnd> {
    let until = Instant::now() + wait;
    loop {
        match agent
            .lines
            .recv_timeout(until.saturating_duration_since(Instant::now()))
        {
            Ok(line) => {
                if let Some(code) = line.strip_prefix("done ") {
                    return Some(JobEnd::Done(code.trim().parse().unwrap_or(-1)));
                }
            }
            Err(RecvTimeoutError::Timeout) => return None,
            Err(RecvTimeoutError::Disconnected) => return Some(JobEnd::AgentLost),
        }
    }
}

/// Has the agent empty the scratch directory. One that doesn't confirm is
/// dropped; the next one empties it on start. The host never deletes there
/// itself (see `agent.sh`).
fn clean(slot: &mut Option<Agent>) {
    let Some(agent) = slot else { return };
    let sent = writeln!(agent.stdin, "clean").and_then(|_| agent.stdin.flush());
    let until = Instant::now() + AGENT_SETTLE;
    while sent.is_ok() {
        match agent
            .lines
            .recv_timeout(until.saturating_duration_since(Instant::now()))
        {
            Ok(line) if line == "cleaned" => return,
            Ok(_) => {}
            Err(_) => break,
        }
    }
    *slot = None;
}

/// After a kill: the agent's report of the killed job, if it comes within
/// [`AGENT_SETTLE`].
fn settle(agent: &Agent) -> Option<JobEnd> {
    next_end(agent, AGENT_SETTLE)
}

/// Kills every process in the container except PID 1 (the container's
/// sleep) and `spare` (the agent), guest-spawned descendants included.
/// Two passes catch a child forked during the first.
fn kill_guest_processes(name: &str, spare: Option<&str>) {
    let spare = spare.unwrap_or("1");
    let script = format!(
        "for pass in 1 2; do for p in /proc/[0-9]*; do p=${{p#/proc/}}; \
         case $p in 1|$$|{spare}) ;; *) kill -KILL $p 2>/dev/null ;; esac; done; done; true"
    );
    let _ = super::preflight::control(&["exec", name, "/bin/sh", "-c", &script]);
}

impl Drop for WarmContainer {
    fn drop(&mut self) {
        let _ = super::preflight::control(&["rm", "-f", &self.name]);
        let _ = fs::remove_dir_all(&self.scratch);
        let _ = fs::remove_dir_all(&self.ctl);
    }
}
