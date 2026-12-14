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
    let filter = format!("name=cpp-tutor-recorder-warm-{}-", std::process::id());
    let containers = std::process::Command::new("docker")
        .args(["ps", "-q", "--filter", &filter])
        .output()
        .unwrap();
    assert!(containers.status.success());
    let id = String::from_utf8(containers.stdout).unwrap();
    assert_eq!(id.lines().count(), 1);
    let live = std::process::Command::new("docker")
        .args([
            "exec",
            id.trim(),
            "/bin/sh",
            "-c",
            r#"for p in /proc/[0-9]*; do
             case "$p" in /proc/1|/proc/$$) continue ;; esac
             if read -r name < "$p/comm"; then echo "$name"; fi
           done"#,
        ])
        .output()
        .unwrap();
    assert!(live.status.success());
    assert!(
        live.stdout.is_empty(),
        "leftover guests: {}",
        String::from_utf8_lossy(&live.stdout)
    );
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
