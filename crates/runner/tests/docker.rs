use runner::{CancelToken, Lang, RecordError, RecordRequest, WarmContainer};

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

fn agent_running(id: &str) -> bool {
    let out = std::process::Command::new("docker")
        .args([
            "exec",
            id,
            "/bin/sh",
            "-c",
            r#"for p in /proc/[0-9]*; do read -r n < "$p/comm" 2>/dev/null; [ "$n" = agent.sh ] && echo yes; done"#,
        ])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).contains("yes")
}

fn printing(n: i32) -> RecordRequest {
    RecordRequest {
        src: format!("#include <cstdio>\nint main() {{ printf(\"%d\\n\", {n}); }}"),
        lang: Lang::Cpp,
        stdin: String::new(),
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
        src: "#include <iostream>\nint main() { int x; std::cin >> x; std::cout << x * 2; }"
            .into(),
        lang: Lang::Cpp,
        stdin: "21".into(),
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
