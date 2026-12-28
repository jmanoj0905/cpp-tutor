use runner::{CancelToken, Lang, RecordError, RecordRequest, WallLimit, WarmContainer};

// These tests share a Docker daemon. Measure the cancellation deadline
// without concurrently starting and destroying two benchmark containers.
static DOCKER_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Debug, PartialEq, Eq)]
enum Observable {
    Step(i32, u8),
    Alloc(u64, u8),
    Free(u8),
    Error(u8, u64, Vec<u8>),
    Stdout(u8, Vec<u8>),
    MaxSteps,
    End(i32),
}

fn observable_log(path: &std::path::Path) -> Vec<Observable> {
    let bytes = std::fs::read(path).unwrap();
    let reader = tracelog::LogReader::new(&bytes).expect("log header");
    reader
        .records()
        .map(|record| match record {
            tracelog::Record::Step { line, flags, .. } => Observable::Step(line, flags),
            tracelog::Record::Alloc { size, kind, .. } => Observable::Alloc(size, kind),
            tracelog::Record::Free { kind, .. } => Observable::Free(kind),
            tracelog::Record::Error {
                kind,
                size,
                message,
                ..
            } => Observable::Error(kind, size, message.to_vec()),
            tracelog::Record::Stdout { fd, bytes } => Observable::Stdout(fd, bytes.to_vec()),
            tracelog::Record::MaxSteps => Observable::MaxSteps,
            tracelog::Record::End { exit_code } => Observable::End(exit_code),
        })
        .collect()
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn cancel_kills_exec_and_returns_cancelled() {
    let _guard = DOCKER_TEST.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let warm = WarmContainer::start().expect("warm container");
    let cancel = CancelToken::new();
    let req = RecordRequest {
        src: "#include <unistd.h>\nint main() { sleep(10); }".into(),
        lang: Lang::Cpp,
        stdin: String::new(),
        limits: runner::Limits::legacy(),
    };
    // Start the clock at the cancellation request. Waiting for a running
    // program ensures even a cold compiler cannot turn this into a test
    // of cancelling an empty docker client.
    let (tx, rx) = std::sync::mpsc::channel();
    let result = warm.record_uncached(&req, &cancel, &|phase| {
        if matches!(phase, runner::Phase::Recording) {
            let token = cancel.clone();
            let tx = tx.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(300));
                let start = std::time::Instant::now();
                token.cancel();
                tx.send(start).unwrap();
            });
        }
    });
    let returned = std::time::Instant::now();
    assert!(matches!(result, Err(RecordError::Cancelled)), "{result:?}");
    let elapsed = returned.duration_since(rx.recv().unwrap());
    assert!(
        elapsed < std::time::Duration::from_secs(1),
        "cancellation took {elapsed:?}"
    );

    // Inspect only the warm container owned by this test process. An
    // orphaned compiler, shell or Memcheck guest must not survive Esc.
    assert_eq!(leftover_processes(&own_container()), "", "leftover guests");
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn warm_exec_matches_cold_record() {
    let _guard = DOCKER_TEST.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/equivalence/loops_returns.cpp"),
    )
    .expect("loops_returns fixture");
    let req = RecordRequest {
        src: source,
        lang: Lang::Cpp,
        stdin: String::new(),
        limits: runner::Limits::legacy(),
    };
    let cold = runner::record_uncached(&req.src, req.lang, &req.stdin).expect("cold record");
    let warm = WarmContainer::start()
        .expect("warm container")
        .record_uncached(&req, &CancelToken::new(), &|_| {})
        .expect("warm record");
    assert_eq!(observable_log(&cold.log), observable_log(&warm.log));
    cold.remove_dir().unwrap();
    warm.remove_dir().unwrap();
}

/// The id of this test process's warm container (exactly one must exist).
fn own_container() -> String {
    let filter = format!("name=cpp-tutor-recorder-warm-{}-", std::process::id());
    let out = std::process::Command::new("docker")
        .args(["ps", "-q", "--filter", &filter])
        .output()
        .unwrap();
    let id = String::from_utf8(out.stdout).unwrap();
    assert_eq!(id.lines().count(), 1, "containers: {id:?}");
    id.trim().to_string()
}

/// `comm` of every process in the container except PID 1, the resident
/// agent and the listing shell itself.
fn leftover_processes(id: &str) -> String {
    let live = std::process::Command::new("docker")
        .args([
            "exec",
            id,
            "/bin/sh",
            "-c",
            r#"for p in /proc/[0-9]*; do
             case "$p" in /proc/1|/proc/$$) continue ;; esac
             if read -r name < "$p/comm" && [ "$name" != agent.sh ]; then echo "$name"; fi
           done"#,
        ])
        .output()
        .unwrap();
    assert!(live.status.success());
    String::from_utf8_lossy(&live.stdout).into_owned()
}

/// Asks the daemon: a connection to a Docker inside WSL drops what an `exec`
/// without standard input prints.
fn agent_running(id: &str) -> bool {
    let out = std::process::Command::new("docker")
        .args(["top", id, "-eo", "pid,comm"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).contains("agent.sh")
}

fn printing(n: i32) -> RecordRequest {
    RecordRequest {
        src: format!("#include <cstdio>\nint main() {{ printf(\"%d\\n\", {n}); }}"),
        lang: Lang::Cpp,
        stdin: String::new(),
        limits: runner::Limits::legacy(),
    }
}

fn program_stdout(rec: &runner::Recording) -> String {
    std::fs::read_to_string(rec.dir.join("program.stdout")).unwrap()
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn agent_runs_two_jobs_back_to_back() {
    let _guard = DOCKER_TEST.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let warm = WarmContainer::start().expect("warm container");
    let a = warm
        .record_uncached(&printing(1), &CancelToken::new(), &|_| {})
        .expect("first");
    assert!(agent_running(&own_container()), "no resident agent");
    let b = warm
        .record_uncached(&printing(2), &CancelToken::new(), &|_| {})
        .expect("second");
    assert_eq!(program_stdout(&a), "1\n");
    assert_eq!(program_stdout(&b), "2\n");
    // stdin still reaches the program through the agent.
    let echo = RecordRequest {
        src: "#include <iostream>\nint main() { int x; std::cin >> x; std::cout << x * 2; }".into(),
        lang: Lang::Cpp,
        stdin: "21".into(),
        limits: runner::Limits::legacy(),
    };
    let c = warm
        .record_uncached(&echo, &CancelToken::new(), &|_| {})
        .expect("stdin job");
    assert_eq!(program_stdout(&c), "42");
    for r in [a, b, c] {
        r.remove_dir().unwrap();
    }
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn agent_reports_unopenable_shared_files_and_survives() {
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let docker = |args: &[&str]| {
        let out = std::process::Command::new("docker")
            .args(args)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    // No /ctl mount: the job's stdin does not exist.
    let script = "printf 'cpp\ncpp\n' | /recorder/agent.sh";
    let id = docker(&[
        "run",
        "-d",
        "--net=none",
        runner::IMAGE,
        "/bin/sh",
        "-c",
        script,
    ]);
    docker(&["wait", &id]);
    let text = docker(&["logs", &id]);
    docker(&["rm", "-f", &id]);
    let done: Vec<_> = text.lines().filter(|l| l.starts_with("done")).collect();
    assert_eq!(done, ["done 65", "done 65"], "{text}");
}

/// The same file names come and go in the shared directory on every run;
/// each run must still see its own files. (The old host-side cleanup lost
/// `valgrind.log`, or the whole run, on OrbStack.)
#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn back_to_back_runs_never_lose_their_files() {
    let _guard = DOCKER_TEST.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let warm = WarmContainer::start().unwrap();
    for i in 0..25 {
        let req = RecordRequest {
            src: format!("int main() {{ int *p = nullptr; return *p + {i}; }}\n"),
            lang: runner::Lang::Cpp,
            stdin: String::new(),
            limits: runner::Limits::legacy(),
        };
        let rec = warm
            .record_uncached(&req, &CancelToken::new(), &|_| {})
            .unwrap_or_else(|e| panic!("run {i}: {e}"));
        let end = rec.end_error.clone().unwrap_or_default();
        assert!(end.contains("SIGSEGV"), "run {i}: {end:?}");
        assert!(rec.log.is_file() && rec.exe.is_file(), "run {i}");
        rec.remove_dir().unwrap();
        let bad = RecordRequest {
            src: format!("int main() {{ return x{i}; }}\n"),
            ..req
        };
        let rec = warm
            .record_uncached(&bad, &CancelToken::new(), &|_| {})
            .unwrap_or_else(|e| panic!("bad run {i}: {e}"));
        assert_eq!(rec.compile_error.clone().unwrap().line, Some(1), "run {i}");
        rec.remove_dir().unwrap();
    }
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn cancel_during_agent_job_kills_guest_and_agent_survives() {
    let _guard = DOCKER_TEST.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let warm = WarmContainer::start().expect("warm container");
    warm.record_uncached(&printing(0), &CancelToken::new(), &|_| {})
        .expect("warm-up")
        .remove_dir()
        .unwrap();
    let cancel = CancelToken::new();
    let req = RecordRequest {
        src: "#include <unistd.h>\nint main() { if (fork() == 0) setsid(); sleep(10); }".into(),
        lang: Lang::Cpp,
        stdin: String::new(),
        limits: runner::Limits::legacy(),
    };
    let result = warm.record_uncached(&req, &cancel, &|phase| {
        if matches!(phase, runner::Phase::Recording) {
            let token = cancel.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(500));
                token.cancel();
            });
        }
    });
    assert!(matches!(result, Err(RecordError::Cancelled)), "{result:?}");
    let id = own_container();
    assert_eq!(leftover_processes(&id), "", "leftover guests");
    assert!(agent_running(&id), "agent died on cancel");
    let next = warm
        .record_uncached(&printing(7), &CancelToken::new(), &|_| {})
        .expect("job after cancel");
    assert_eq!(program_stdout(&next), "7\n");
    next.remove_dir().unwrap();
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn agent_death_restarts_container() {
    let _guard = DOCKER_TEST.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let warm = WarmContainer::start().expect("warm container");
    warm.record_uncached(&printing(0), &CancelToken::new(), &|_| {})
        .expect("warm-up")
        .remove_dir()
        .unwrap();
    let id = own_container();
    assert!(agent_running(&id));
    // Kill everything but PID 1, the agent included.
    let killed = std::process::Command::new("docker")
        .args(["exec", &id, "/bin/sh", "-c", "kill -KILL -1"])
        .status()
        .unwrap();
    assert!(killed.success());
    let next = warm
        .record_uncached(&printing(9), &CancelToken::new(), &|_| {})
        .expect("job after agent death");
    assert_eq!(program_stdout(&next), "9\n");
    next.remove_dir().unwrap();
}

/// A program that runs until killed. (`tests/equivalence/spin.cpp`'s
/// busy loop is no good here: the recorder's step cap ends it in ~0.2 s.)
fn spin() -> RecordRequest {
    RecordRequest {
        src: "#include <unistd.h>\nint main() { while (true) sleep(1); }\n".into(),
        lang: Lang::Cpp,
        stdin: String::new(),
        limits: runner::Limits::legacy(),
    }
}

/// A request no earlier run can have cached.
fn fresh(n: i32) -> RecordRequest {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let mut r = printing(n);
    r.src.push_str(&format!("\n// {nonce}\n"));
    r
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn speculative_wall_timeout_not_served_from_cache() {
    let _guard = DOCKER_TEST.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let warm = WarmContainer::start().expect("warm container");
    let mut req = spin();
    req.src
        .push_str(&format!("\n// {:?}\n", std::time::Instant::now()));
    let key = runner::run_key_for(&req, warm.image_id());
    let t = std::time::Instant::now();
    let result = warm.record_with_wall(
        &req,
        &CancelToken::new(),
        &|_| {},
        &WallLimit::new(std::time::Duration::from_secs(2)),
    );
    assert!(
        matches!(result, Err(RecordError::SpeculativeTimeout)),
        "{result:?}"
    );
    assert!(t.elapsed() < std::time::Duration::from_secs(10));
    assert!(!warm.has_cached(&key));
    assert!(!runner::is_cached(&key));
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn speculative_run_is_cached_under_the_normal_key() {
    let _guard = DOCKER_TEST.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let warm = WarmContainer::start().expect("warm container");
    let req = fresh(5);
    let key = runner::run_key_for(&req, warm.image_id());
    assert!(!warm.has_cached(&key));
    warm.record_with_wall(
        &req,
        &CancelToken::new(),
        &|_| {},
        &WallLimit::new(std::time::Duration::from_secs(15)),
    )
    .expect("speculative record");
    assert!(warm.has_cached(&key));
    // A real run of the same request is a cache hit: no stage timeline.
    let hit = warm
        .record(&req, &CancelToken::new(), &|_| {})
        .expect("real record");
    assert!(hit.stages.is_none());
    assert_eq!(program_stdout(&hit), "5\n");
    hit.remove_dir().unwrap();
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn lifted_wall_lets_an_adopted_run_continue() {
    let _guard = DOCKER_TEST.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let warm = WarmContainer::start().expect("warm container");
    let req = RecordRequest {
        src: format!(
            "#include <unistd.h>\nint main() {{ sleep(3); }}\n// {:?}\n",
            std::time::Instant::now()
        ),
        lang: Lang::Cpp,
        stdin: String::new(),
        limits: runner::Limits::legacy(),
    };
    let wall = WallLimit::new(std::time::Duration::from_secs(1));
    let lifter = wall.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(200));
        lifter.lift();
    });
    let rec = warm
        .record_with_wall(&req, &CancelToken::new(), &|_| {}, &wall)
        .expect("adopted run finishes");
    rec.remove_dir().unwrap();
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn visualize_during_spin_speculation_starts_promptly() {
    let _guard = DOCKER_TEST.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let warm = std::sync::Arc::new(WarmContainer::start().expect("warm container"));
    let cancel = CancelToken::new();
    let (tx, rx) = std::sync::mpsc::channel();
    let spec = {
        let (warm, cancel) = (warm.clone(), cancel.clone());
        std::thread::spawn(move || {
            warm.record_with_wall(
                &spin(),
                &cancel,
                &|p| {
                    if p == runner::Phase::Recording {
                        let _ = tx.send(());
                    }
                },
                &WallLimit::new(std::time::Duration::from_secs(15)),
            )
        })
    };
    rx.recv().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    // Visualize: cancel the speculation and start the real run at once.
    cancel.cancel();
    let real = warm
        .record_uncached(&printing(3), &CancelToken::new(), &|_| {})
        .expect("real run");
    let stages = real.stages.expect("stages");
    assert!(
        stages.exec_start < std::time::Duration::from_millis(200),
        "real run's exec started {:?} after Visualize",
        stages.exec_start
    );
    assert!(matches!(spec.join().unwrap(), Err(RecordError::Cancelled)));
    real.remove_dir().unwrap();
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn speculative_runs_respect_cache_cap() {
    let _guard = DOCKER_TEST.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let warm = WarmContainer::start().expect("warm container");
    let wall = WallLimit::new(std::time::Duration::from_secs(15));
    let mut dirs = Vec::new();
    for n in [1, 2] {
        let req = fresh(n);
        let rec = warm
            .record_with_wall(&req, &CancelToken::new(), &|_| {}, &wall)
            .expect("speculative record");
        // Speculative runs are ordinary keyed run dirs in the shared cache.
        let key = runner::run_key_for(&req, warm.image_id());
        assert_eq!(rec.dir, runner::runs_dir().unwrap().join(&key));
        dirs.push(rec.dir);
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    // Evict in a copy of the cache, not the user's real one.
    let root = std::env::temp_dir().join(format!("spec-cap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let mut sizes = Vec::new();
    for d in &dirs {
        let to = root.join(d.file_name().unwrap());
        std::fs::create_dir_all(&to).unwrap();
        let mut size = 0;
        for e in std::fs::read_dir(d).unwrap() {
            let e = e.unwrap();
            if e.file_type().unwrap().is_file() {
                size += std::fs::copy(e.path(), to.join(e.file_name())).unwrap();
            }
        }
        sizes.push(size);
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    runner::enforce_cap(&root, sizes[1] + 1).unwrap();
    assert!(
        !root.join(dirs[0].file_name().unwrap()).exists(),
        "oldest kept"
    );
    assert!(
        root.join(dirs[1].file_name().unwrap()).exists(),
        "newest evicted"
    );
    let _ = std::fs::remove_dir_all(&root);
    for d in dirs {
        let _ = std::fs::remove_dir_all(d);
    }
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn threads_are_recorded_to_the_end() {
    let _guard = DOCKER_TEST.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let src = "#include <thread>\n#include <cstdio>\nvoid work(int n) {\n  int twice = n * 2;\n  \
               printf(\"%d\\n\", twice);\n}\nint main() {\n  std::thread a(work, 1), b(work, 2);\n  \
               a.join();\n  b.join();\n}\n";
    let begun = std::time::Instant::now();
    let limits = runner::Limits {
        wall: std::time::Duration::from_secs(30),
        ..runner::Limits::raised()
    };
    let rec = runner::record_with(src, Lang::Cpp, "", &limits).unwrap();
    assert!(begun.elapsed() < std::time::Duration::from_secs(25));
    let log = observable_log(&rec.log);
    assert_eq!(log.last(), Some(&Observable::End(0)));
    let on = |line| {
        log.iter()
            .filter(|r| matches!(r, Observable::Step(l, _) if *l == line))
            .count()
    };
    assert!(on(5) >= 2, "both threads' steps");
}
