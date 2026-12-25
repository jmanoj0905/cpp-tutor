use engine::session::Session;
use engine::steps::Event;
use runner::Recording;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

fn gunzip(path: &Path) -> Vec<u8> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(fs::File::open(path).unwrap())
        .read_to_end(&mut out)
        .unwrap();
    out
}

fn session() -> Session {
    let dir = std::env::temp_dir().join(format!("cpp-tutor-find-point-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/equivalence/loops_returns.cpp");
    fs::write(dir.join("usercode.cpp"), fs::read(source).unwrap()).unwrap();
    let exe = dir.join("usercode.exe");
    let log = dir.join("trace.tlog");
    fs::write(&exe, gunzip(&data("loops_returns.exe.gz"))).unwrap();
    fs::write(&log, gunzip(&data("loops_returns.tlog.gz"))).unwrap();
    let s = Session::open(&Recording {
        dir: dir.clone(),
        exe,
        log,
        compile_error: None,
        end_error: None,
        stages: None,
        limits: runner::Limits::legacy(),
        stopped: false,
    })
    .unwrap();
    let _ = fs::remove_dir_all(dir);
    s
}

#[test]
fn find_point_counts_occurrences() {
    let s = session();
    // loops_returns has no repeated step_line row (its loop is one row), but
    // `sq` on line 2 is called three times: rows (2, call) are 4, 7 and 10.
    let rows = |line: i32, event: Event| -> Vec<usize> {
        (0..s.rows())
            .filter(|&i| s.row(i).line == line && s.row(i).event == event)
            .collect()
    };
    let calls = rows(2, Event::Call);
    assert_eq!(calls.len(), 3);
    assert_eq!(s.find_point(2, Event::Call, 1), Some(calls[0]));
    assert_eq!(s.find_point(2, Event::Call, 2), Some(calls[1]));
    assert_eq!(s.find_point(2, Event::Call, 3), Some(calls[2]));
    assert_eq!(s.find_point(2, Event::Call, 4), None);
    assert_eq!(s.find_point(2, Event::Call, 0), None);
    let returns = rows(2, Event::Return);
    assert_eq!(s.find_point(2, Event::Return, 2), Some(returns[1]));
    assert_eq!(
        s.find_point(6, Event::StepLine, 1),
        Some(rows(6, Event::StepLine)[0])
    );
    assert_eq!(s.find_point(6, Event::StepLine, 2), None);
    assert_eq!(s.find_point(6, Event::Call, 1), None);
}
