//! Runs whose log is followed while they are still going. Needs Docker.
//!
//!   CPP_TUTOR_DOCKER=1 cargo test -p runner --test stream -- --ignored

use runner::{
    CancelToken, Growth, Lang, Limits, RecordError, RecordRequest, StopReason, WallLimit,
    WarmContainer,
};
use std::cell::RefCell;
use std::time::{Duration, Instant};
use tracelog::{LogReader, Record};

fn request(src: &str, limits: Limits) -> RecordRequest {
    RecordRequest {
        src: src.into(),
        lang: Lang::Cpp,
        stdin: String::new(),
        limits,
    }
}

fn warm() -> WarmContainer {
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    WarmContainer::start().expect("warm container")
}

/// The complete STEPs in a log prefix, and whether it ends in MAX_STEPS.
fn steps(log: &[u8]) -> (usize, bool) {
    let mut n = 0;
    let mut capped = false;
    for r in LogReader::new(log).expect("header").records() {
        match r {
            Record::Step { .. } => n += 1,
            Record::MaxSteps => capped = true,
            _ => {}
        }
    }
    (n, capped)
}

fn prefix(g: &Growth) -> Vec<u8> {
    let mut buf = vec![0; g.available as usize];
    runner::read_exact_at(&g.files.log, &mut buf, 0).unwrap();
    buf
}

const SLEEPS: &str = "#include <unistd.h>\nint main() {\n  int x = 1;\n  x = x + 1;\n  \
                      x = x + 1;\n  sleep(2);\n  return x;\n}\n";

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn first_steps_arrive_while_the_program_sleeps() {
    let warm = warm();
    let seen = RefCell::new(Vec::new());
    let start = Instant::now();
    let rec = warm
        .record_live(
            &request(SLEEPS, Limits::legacy()),
            &CancelToken::new(),
            &|_| {},
            &WallLimit::default(),
            false,
            &|g| seen.borrow_mut().push((start.elapsed(), g)),
        )
        .unwrap();
    let total = start.elapsed();
    let seen = seen.into_inner();
    // What had arrived a second before the end; the very first bytes may be
    // fewer steps on a slow disk.
    let early = |at: &Duration| *at + Duration::from_secs(1) < total;
    let (_, first) = seen.iter().rfind(|s| early(&s.0)).expect("went live");
    assert!(steps(&prefix(first)).0 >= 4, "the steps before sleep()");
    assert!(first.files.exe.starts_with(b"\x7fELF"));
    // The final log is the same file, complete.
    let whole = std::fs::read(&rec.log).unwrap();
    let (_, last) = seen.last().unwrap();
    assert_eq!(last.available, whole.len() as u64);
    assert!(whole.starts_with(&prefix(first)));
    assert!(seen.windows(2).all(|w| w[0].1.available < w[1].1.available));
    assert!(rec.stopped.is_none() && rec.dir.join("status").is_file());
    rec.remove_dir().unwrap();
    // What went live stays readable without its directory.
    assert_eq!(prefix(last), whole);
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn short_runs_never_go_live() {
    let warm = warm();
    let live = RefCell::new(0);
    let req = request("int main() { return 0; }", Limits::legacy());
    for _ in 0..3 {
        let start = Instant::now();
        let rec = warm
            .record_live(
                &req,
                &CancelToken::new(),
                &|_| {},
                &WallLimit::default(),
                false,
                &|_| *live.borrow_mut() += 1,
            )
            .unwrap();
        if start.elapsed() < runner::LIVE_AFTER {
            assert_eq!(live.take(), 0);
        }
        assert!(steps(&std::fs::read(&rec.log).unwrap()).0 > 0);
        rec.remove_dir().unwrap();
        live.take();
    }
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn stop_keeps_the_prefix_and_cancel_discards_it() {
    let warm = warm();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let src = format!(
        "#include <unistd.h>\nint main() {{\n  int x = 1;\n  while (true) {{ x++; usleep(1000); }}\n}}\n// {nonce}\n"
    );
    let req = request(&src, Limits::raised());
    let token = CancelToken::new();
    let run = |token: &CancelToken, act: &dyn Fn()| {
        warm.record_live(&req, token, &|_| {}, &WallLimit::default(), true, &|_| {
            act()
        })
    };
    let rec = run(&token, &|| token.stop(StopReason::User)).unwrap();
    assert_eq!(rec.stopped, Some(StopReason::User));
    assert!(steps(&std::fs::read(&rec.log).unwrap()).0 > 0);
    let key = runner::run_key_for(&req, warm.image_id());
    assert!(!runner::is_cached(&key), "a stopped run is not reused");
    // The container is still usable, and a cancel leaves nothing.
    let token = CancelToken::new();
    let result = run(&token, &|| token.cancel());
    assert!(matches!(result, Err(RecordError::Cancelled)), "{result:?}");
    // A display-cap stop is a property of the program: it is reused.
    let token = CancelToken::new();
    let rec = run(&token, &|| token.stop(StopReason::DisplayCap)).unwrap();
    assert!(runner::is_cached(&key));
    // Served again with its reason.
    let again = run(&CancelToken::new(), &|| panic!("a cache hit")).unwrap();
    assert_eq!(
        (rec.stopped, again.stopped),
        (Some(StopReason::DisplayCap), Some(StopReason::DisplayCap))
    );
    // A second process recording the same program: the one already shown
    // keeps its own files.
    let copy = again.dir.with_extension("aside");
    std::fs::rename(&again.dir, &copy).unwrap();
    let token = CancelToken::new();
    let mine = run(&token, &|| {
        if !again.dir.exists() {
            std::fs::rename(&copy, &again.dir).unwrap();
        }
        token.stop(StopReason::DisplayCap)
    })
    .unwrap();
    assert_ne!(mine.dir, again.dir);
    assert!(mine.log.is_file() && again.log.is_file());
    mine.remove_dir().unwrap();
    rec.remove_dir().unwrap();
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn the_instruction_limit_is_the_requested_one() {
    let warm = warm();
    let src = "int main() {\n  int x = 0;\n  while (true)\n    x++;\n}\n";
    let mut counts = Vec::new();
    for max_steps in [100, 30_000, 3_000_000] {
        let req = request(
            src,
            Limits {
                max_steps,
                ..Limits::raised()
            },
        );
        let rec = warm
            .record_uncached(&req, &CancelToken::new(), &|_| {})
            .unwrap();
        let (n, capped) = steps(&std::fs::read(&rec.log).unwrap());
        assert!(capped, "{max_steps}: {n} steps");
        counts.push(n);
        rec.remove_dir().unwrap();
    }
    assert!(counts[0] < 100 && counts[1] > 50 * counts[0] && counts[2] > 90 * counts[1]);
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn a_killed_recorder_is_shown_but_never_cached() {
    let warm = warm();
    let src = "#include <cstdlib>\nint main() {\n  int x = 1;\n  x++;\n  \
               system(\"kill -9 $PPID\");\n  return x;\n}\n";
    let req = request(src, Limits::legacy());
    let rec = warm
        .record(&req, &CancelToken::new(), &|_| {})
        .expect("a recording");
    assert!(steps(&std::fs::read(&rec.log).unwrap()).0 > 0);
    assert!(!runner::is_cached(&runner::run_key_for(
        &req,
        warm.image_id()
    )));
    rec.remove_dir().unwrap();
}

/// A forked child runs the same instrumented code with a copy of the
/// recorder's buffer; only the parent may write the log.
#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn a_forked_child_adds_nothing_to_the_log() {
    let warm = warm();
    let src = "#include <sys/wait.h>\n#include <unistd.h>\nint main() {\n  int x = 1;\n  \
               if (fork() == 0) {\n    for (int i = 0; i < 5000; i++)\n      x++;\n    \
               write(1, \"child\", 5);\n    _exit(0);\n  }\n  wait(nullptr);\n  \
               write(1, \"parent\", 6);\n  return 0;\n}\n";
    let rec = warm
        .record_uncached(
            &request(src, Limits::raised()),
            &CancelToken::new(),
            &|_| {},
        )
        .unwrap();
    let log = std::fs::read(&rec.log).unwrap();
    let mut lines = Vec::new();
    let mut out = Vec::new();
    let mut ends = 0;
    let mut records = LogReader::new(&log).unwrap().records();
    for r in records.by_ref() {
        match r {
            Record::Step { line, .. } => lines.push(line),
            Record::Stdout { fd: 1, bytes } => out.extend_from_slice(bytes),
            Record::End { .. } => ends += 1,
            _ => {}
        }
    }
    assert!(!records.truncated());
    assert_eq!(
        (ends, String::from_utf8(out).unwrap().as_str()),
        (1, "parent")
    );
    assert!(lines.contains(&11) && !lines.contains(&7), "{lines:?}");
    rec.remove_dir().unwrap();
}
