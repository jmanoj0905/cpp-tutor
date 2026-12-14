use crate::{
    parse_timings, recording_at, CancelToken, Limits, Phase, RecordError, RecordRequest, Recording, StageTimes, LOG_BUDGET,
    WALL_TIMEOUT,
};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    thread,
    time::{Duration, Instant},
};

static SEQ: AtomicU64 = AtomicU64::new(0);

/// A persistent recorder container. Its only mount is a private scratch
/// directory, serialized and cleared between runs; cached user recordings
/// are never mounted into it.
pub struct WarmContainer {
    // Only clients of this particular container share a scratch directory.
    // A second worker must be able to cancel independently of a long run.
    run_lock: Mutex<()>,
    name: String,
    scratch: PathBuf,
    runs: PathBuf,
    image_id: String,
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
        let name = format!(
            "cpp-tutor-recorder-warm-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        );
        let mount = format!("{}:/work", scratch.display());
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
            let out = started?;
            return Err(RecordError::Recorder {
                status: out.status.code(),
                stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
            });
        }
        Ok(Self {
            run_lock: Mutex::new(()),
            name,
            scratch,
            runs,
            image_id,
        })
    }

    pub fn record(
        &self,
        req: &RecordRequest,
        cancel: &CancelToken,
        progress: &dyn Fn(Phase),
    ) -> Result<Recording, RecordError> {
        self.record_inner(req, cancel, progress, true)
    }

    /// Records into a fresh run directory, bypassing any result cache.
    pub fn record_uncached(
        &self,
        req: &RecordRequest,
        cancel: &CancelToken,
        progress: &dyn Fn(Phase),
    ) -> Result<Recording, RecordError> {
        self.record_inner(req, cancel, progress, false)
    }

    fn record_inner(
        &self,
        req: &RecordRequest,
        cancel: &CancelToken,
        progress: &dyn Fn(Phase),
        use_cache: bool,
    ) -> Result<Recording, RecordError> {
        let asked = Instant::now();
        let _guard = self.run_lock.lock().unwrap_or_else(|e| e.into_inner());
        if cancel.is_cancelled() {
            return Err(RecordError::Cancelled);
        }
        let limits = Limits::default();
        let key = super::run_key(&req.src, req.lang, &req.stdin, &self.image_id, &limits);
        let final_dir = self.runs.join(&key);
        if use_cache {
            match fs::read_to_string(final_dir.join(super::STATUS_FILE)) {
                Ok(status) if status.trim() == super::WALL_TIMEOUT_STATUS => {
                    let _ = fs::remove_dir_all(&final_dir);
                }
                Ok(_) => {
                    let _ = fs::write(final_dir.join(".accessed"), "");
                    progress(Phase::Done);
                    return recording_at(final_dir, req.lang);
                }
                Err(_) => {}
            }
        }
        self.clear_scratch()?;
        fs::write(self.scratch.join(req.lang.file_name()), &req.src)?;
        let suffix = SEQ.fetch_add(1, Ordering::Relaxed);
        let target = self
            .runs
            .join(format!("{key}.tmp-warm-{}-{suffix}", std::process::id()));
        fs::create_dir(&target)?;
        fs::write(target.join(req.lang.file_name()), &req.src)?;
        progress(Phase::Compiling);
        let exec_start = asked.elapsed();
        let mut child = match Command::new("docker")
            .args([
                "exec",
                "-i",
                &self.name,
                "/recorder/record.sh",
                req.lang.arg(),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::from(fs::File::create(target.join("docker.stdout"))?))
            .stderr(Stdio::from(fs::File::create(target.join("docker.stderr"))?))
            .spawn()
        {
            Ok(child) => child,
            Err(e) => {
                let _ = fs::write(target.join("status"), "failed");
                let _ = self.clear_scratch();
                let _ = super::enforce_cap(&self.runs, super::DEFAULT_CACHE_CAP);
                return Err(e.into());
            }
        };
        let input = req.stdin.as_bytes().to_vec();
        let mut pipe = child.stdin.take().expect("piped docker exec stdin");
        let mut feeder = Some(thread::spawn(move || {
            use std::io::Write;
            let _ = pipe.write_all(&input);
        }));
        let deadline = Instant::now() + WALL_TIMEOUT;
        let mut recording = false;
        let mut wall_timeout = false;
        let mut log_budget = false;
        let status = loop {
            if cancel.is_cancelled() {
                let _ = child.kill();
                kill_guest_processes(&self.name);
                let _ = child.wait();
                if let Some(feeder) = feeder.take() {
                    let _ = feeder.join();
                }
                break None;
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
                kill_guest_processes(&self.name);
            }
            if let Some(st) = child.try_wait()? {
                break Some(st);
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                kill_guest_processes(&self.name);
                let _ = child.wait();
                let _ = fs::write(target.join("watchdog"), "wall timeout\n");
                wall_timeout = true;
                break None;
            }
            thread::sleep(Duration::from_millis(25));
        };
        let exec_end = asked.elapsed();
        if let Some(feeder) = feeder.take() {
            let _ = feeder.join();
        }
        if status.is_some() {
            // A guest may have spawned children that outlive record.sh. Keep
            // every run isolated by clearing all container processes except
            // its long-lived PID 1 before accepting another request.
            kill_guest_processes(&self.name);
        }
        // The guest can leave a large log or stdout file behind. Never
        // copy those to the cache for a run the user just cancelled.
        if cancel.is_cancelled() {
            self.clear_scratch()?;
            let _ = fs::remove_dir_all(&target);
            return Err(RecordError::Cancelled);
        }
        for fname in [
            "usercode.exe",
            "run.tlog",
            "valgrind.log",
            "program.stdout",
            "program.stderr",
            "gcc.stderr",
            "timings",
        ] {
            let from = self.scratch.join(fname);
            if fs::symlink_metadata(&from)
                .map(|m| m.file_type().is_file())
                .unwrap_or(false)
            {
                fs::copy(from, target.join(fname))?;
            }
        }
        let stages = StageTimes::from_host_and_guest(
            exec_start,
            exec_end,
            asked.elapsed(),
            &parse_timings(&fs::read_to_string(target.join("timings")).unwrap_or_default()),
        );
        self.clear_scratch()?;
        if cancel.is_cancelled() {
            let _ = fs::remove_dir_all(&target);
            return Err(RecordError::Cancelled);
        }
        let code = status.and_then(|s| s.code());
        let word = match code {
            _ if log_budget => "ok",
            Some(0) => "ok",
            Some(2) => "compile_error",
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

    fn clear_scratch(&self) -> std::io::Result<()> {
        for entry in fs::read_dir(&self.scratch)? {
            let path = entry?.path();
            if fs::symlink_metadata(&path)?.is_dir() {
                fs::remove_dir_all(path)?;
            } else {
                fs::remove_file(path)?;
            }
        }
        Ok(())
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

fn kill_guest_processes(name: &str) {
    // PID 1 is the container's sleep process. `kill -1` terminates all other
    // signalable processes, including guest-spawned descendants.
    let _ = super::preflight::control(&["exec", name, "/bin/sh", "-c", "kill -KILL -1"]);
}

impl Drop for WarmContainer {
    fn drop(&mut self) {
        let _ = super::preflight::control(&["rm", "-f", &self.name]);
        let _ = fs::remove_dir_all(&self.scratch);
    }
}
