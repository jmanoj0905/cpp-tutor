use runner::{CancelToken, Lang, RecordError, RecordRequest, WarmContainer};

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
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let warm = WarmContainer::start().expect("warm container");
    let cancel = CancelToken::new();
    let req = RecordRequest {
        src: "int main(){while(1){} }".into(),
        lang: Lang::Cpp,
        stdin: String::new(),
    };
    let c = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        c.cancel();
    });
    let start = std::time::Instant::now();
    assert!(matches!(
        warm.record(&req, &cancel, &|_| {}),
        Err(RecordError::Cancelled)
    ));
    assert!(start.elapsed() < std::time::Duration::from_secs(1));
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn warm_exec_matches_cold_record() {
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tracer/equivalence/loops_returns.cpp"),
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
