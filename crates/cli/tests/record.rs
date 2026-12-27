//! Recorder end-to-end tests. They run the `cpp-tutor-recorder:dev` image, so
//! each is `#[ignore]`d and runs only as (see `crates/README.md`):
//!
//!   CPP_TUTOR_DOCKER=1 cargo test -p cpp-tutor-cli --test record -- --ignored

use cpp_tutor_cli::record::{record, Lang, Recording};
use std::path::PathBuf;
use tracelog::{LogReader, Record};

fn require_docker() {
    assert_eq!(
        std::env::var("CPP_TUTOR_DOCKER").as_deref(),
        Ok("1"),
        "set CPP_TUTOR_DOCKER=1 to run the Docker tests"
    );
}

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(repo().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// Owned copy of the records we assert on (the reader borrows the file).
#[derive(Debug, Clone, PartialEq)]
enum Ev {
    Step {
        line: i32,
        flags: u8,
    },
    Alloc {
        addr: u64,
        size: u64,
        kind: u8,
    },
    Free {
        addr: u64,
    },
    Error {
        kind: u8,
        addr: u64,
        message: String,
    },
    Stdout {
        fd: u8,
        bytes: Vec<u8>,
    },
    MaxSteps,
    End {
        exit_code: i32,
    },
}

struct Log {
    evs: Vec<Ev>,
    truncated: bool,
}

fn load(rec: &Recording) -> Log {
    assert!(
        rec.compile_error.is_none(),
        "unexpected compile error: {:?}",
        rec.compile_error
    );
    let bytes = std::fs::read(&rec.log).unwrap_or_else(|e| panic!("{}: {e}", rec.log.display()));
    let reader = LogReader::new(&bytes).expect("log header");
    let mut it = reader.records();
    let mut evs = Vec::new();
    for r in it.by_ref() {
        evs.push(match r {
            Record::Step { line, flags, .. } => Ev::Step { line, flags },
            Record::Alloc { addr, size, kind } => Ev::Alloc { addr, size, kind },
            Record::Free { addr, .. } => Ev::Free { addr },
            Record::Error {
                kind,
                addr,
                message,
                ..
            } => Ev::Error {
                kind,
                addr,
                message: String::from_utf8_lossy(message).into_owned(),
            },
            Record::Stdout { fd, bytes } => Ev::Stdout {
                fd,
                bytes: bytes.to_vec(),
            },
            Record::MaxSteps => Ev::MaxSteps,
            Record::End { exit_code } => Ev::End { exit_code },
        });
    }
    Log {
        evs,
        truncated: it.truncated(),
    }
}

fn stdout_of(log: &Log) -> String {
    let mut out = Vec::new();
    for e in &log.evs {
        if let Ev::Stdout { fd: 1, bytes } = e {
            out.extend_from_slice(bytes);
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn program_stdout(rec: &Recording) -> String {
    std::fs::read_to_string(rec.dir.join("program.stdout")).unwrap_or_default()
}

#[test]
#[ignore = "needs CPP_TUTOR_DOCKER=1 and the recorder image"]
fn loops_returns_records_ret_steps() {
    require_docker();
    let src = read("tests/equivalence/loops_returns.cpp");
    let rec = record(&src, Lang::Cpp, "").expect("record");
    let log = load(&rec);
    // `int sq(int x) { return x * x; }` is line 2; it is called 3 times.
    let rets = log
        .evs
        .iter()
        .filter(|e| matches!(e, Ev::Step { line: 2, flags } if flags & 2 != 0))
        .count();
    assert!(rets >= 3, "only {rets} return steps on sq's line");
    assert_eq!(stdout_of(&log), program_stdout(&rec));
    assert!(
        matches!(log.evs.last(), Some(Ev::End { exit_code: 0 })),
        "{:?}",
        log.evs.last()
    );
}

#[test]
#[ignore = "needs CPP_TUTOR_DOCKER=1 and the recorder image"]
fn header_carries_the_pie_load_base() {
    require_docker();
    let src = read("tests/equivalence/loops_returns.cpp");
    let rec = record(&src, Lang::Cpp, "").expect("record");
    let bytes = std::fs::read(&rec.log).unwrap();
    let reader = LogReader::new(&bytes).expect("log header");
    let base = reader.header().load_base;
    // GCC here builds a PIE, which Valgrind maps at a fixed base.
    let want = match reader.header().arch {
        tracelog::Arch::Arm64 => 0x400_0000,
        tracelog::Arch::Amd64 => 0x10_8000,
    };
    assert_eq!(base, want, "load_base {base:#x}");
    // The first step (main's entry) lies in the executable's first 64 KiB.
    let ip = reader
        .records()
        .find_map(|r| match r {
            Record::Step { ip, .. } => Some(ip),
            _ => None,
        })
        .expect("a step");
    assert!(
        ip > base && ip - base < 0x1_0000,
        "ip {ip:#x}, base {base:#x}"
    );
}

#[test]
#[ignore = "needs CPP_TUTOR_DOCKER=1 and the recorder image"]
fn heap_interior_records_alloc_and_free() {
    require_docker();
    let src = read("tests/equivalence/heap_interior.cpp");
    let log = load(&record(&src, Lang::Cpp, "").expect("record"));
    // new int[6] -> 24 bytes, kind 2 (new[]), later freed by delete[].
    let i = log
        .evs
        .iter()
        .position(|e| {
            matches!(
                e,
                Ev::Alloc {
                    size: 24,
                    kind: 2,
                    ..
                }
            )
        })
        .expect("ALLOC of 24 bytes, kind new[]");
    let Ev::Alloc { addr, .. } = log.evs[i] else {
        unreachable!()
    };
    assert!(
        log.evs[i + 1..].contains(&Ev::Free { addr }),
        "no FREE of {addr:#x} after its ALLOC"
    );
}

#[test]
#[ignore = "needs CPP_TUTOR_DOCKER=1 and the recorder image"]
fn ub_invalid_write_records_error_with_address() {
    require_docker();
    let src = read("tests/fixtures/ub/invalid-write.cpp");
    let log = load(&record(&src, Lang::Cpp, "").expect("record"));
    let err = log
        .evs
        .iter()
        .find_map(|e| match e {
            Ev::Error {
                kind,
                addr,
                message,
            } => Some((*kind, *addr, message.clone())),
            _ => None,
        })
        .expect("an ERROR record");
    assert!(err.2.starts_with("Invalid write of size"), "{err:?}");
    assert_eq!(err.0, 2, "kind invalid write");
    assert_ne!(err.1, 0, "error address");
}

/// The image leaves out the libraries' debug information, never the program's.
#[test]
#[ignore = "needs CPP_TUTOR_DOCKER=1 and the recorder image"]
fn an_abort_keeps_the_programs_own_lines() {
    require_docker();
    let src = read("tests/equivalence/abort_throw.cpp");
    let rec = record(&src, Lang::Cpp, "").expect("record");
    let message = rec.end_error.expect("the end of the crash");
    for own in [
        "check(int) (usercode.cpp:8)",
        "run(int) (usercode.cpp:16)",
        "main (usercode.cpp:22)",
    ] {
        assert!(message.contains(own), "no {own:?} in {message}");
    }
    assert!(!message.contains("pthread_kill.c"), "{message}");
}

#[test]
#[ignore = "needs CPP_TUTOR_DOCKER=1 and the recorder image"]
fn crash_keeps_log_readable() {
    require_docker();
    let src = "int main(){ int* p = nullptr; *p = 1; }\n";
    let log = load(&record(src, Lang::Cpp, "").expect("record"));
    assert!(
        log.evs.iter().any(|e| matches!(e, Ev::Step { .. })),
        "no steps before the crash"
    );
    if log.truncated {
        return; // a clean truncation is acceptable
    }
    let n = log.evs.len();
    assert!(n >= 2);
    match (&log.evs[n - 2], &log.evs[n - 1]) {
        (Ev::Error { message, .. }, Ev::End { exit_code }) => {
            assert!(message.starts_with("Invalid write of size 4"), "{message}");
            assert_ne!(*exit_code, 0);
        }
        other => panic!("log ends with {other:?}"),
    }
}

#[test]
#[ignore = "needs CPP_TUTOR_DOCKER=1 and the recorder image"]
fn stdin_is_fed() {
    require_docker();
    // dp/input-fill: the fixture stores no stdin (the program reads none),
    // so it records with empty input and its output must match.
    let src = read("tests/fixtures/dp/input-fill.cpp");
    let rec = record(&src, Lang::Cpp, "").expect("record");
    let log = load(&rec);
    assert_eq!(stdout_of(&log), "10\n");
    assert_eq!(stdout_of(&log), program_stdout(&rec));

    // A program that does read stdin echoes what it was fed.
    let echo = "#include <iostream>\nint main(){ int n; std::cin >> n; \
                std::cout << \"got \" << n * 2 << std::endl; }\n";
    let rec = record(echo, Lang::Cpp, "21\n").expect("record");
    let log = load(&rec);
    assert_eq!(stdout_of(&log), "got 42\n");
}

#[test]
#[ignore = "needs CPP_TUTOR_DOCKER=1 and the recorder image"]
fn spin_hits_max_steps() {
    require_docker();
    let src = read("tests/equivalence/spin.cpp");
    let log = load(&record(&src, Lang::Cpp, "").expect("record"));
    assert!(!log.truncated);
    assert_eq!(log.evs.last(), Some(&Ev::MaxSteps));
}

#[test]
#[ignore = "needs CPP_TUTOR_DOCKER=1 and the recorder image"]
fn compile_error_is_reported() {
    require_docker();
    let src = read("tests/fixtures/dp/compile-error.cpp");
    let fixture = read("tests/fixtures/dp/compile-error.json");
    // The fixture is {"status": "compile_error", "message": ..., "line": N}.
    let at = fixture.find("\"line\":").expect("fixture line") + "\"line\":".len();
    let digits: String = fixture[at..]
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    let want: u32 = digits.parse().expect("fixture line number");
    let rec = record(&src, Lang::Cpp, "").expect("record");
    let ce = rec.compile_error.expect("compile error");
    assert_eq!(ce.line, Some(want), "{ce:?}");
    // ... and its message, which the old pipeline produced the same way.
    let m = fixture.find("\"message\":\"").expect("fixture message") + "\"message\":\"".len();
    let want_msg = &fixture[m..m + fixture[m..].find('"').expect("message end")];
    assert_eq!(ce.message, want_msg);
}

#[test]
#[ignore = "needs CPP_TUTOR_DOCKER=1 and the recorder image"]
fn c_programs_record_too() {
    require_docker();
    let src = "#include <stdio.h>\nint main(void) { printf(\"hi %d\\n\", 7); return 3; }\n";
    let log = load(&record(src, Lang::C, "").expect("record"));
    assert_eq!(stdout_of(&log), "hi 7\n");
    assert_eq!(log.evs.last(), Some(&Ev::End { exit_code: 3 }));
}

#[test]
#[ignore = "needs CPP_TUTOR_DOCKER=1 and the recorder image"]
fn watchdog_kills_and_keeps_partial_log() {
    require_docker();
    use cpp_tutor_cli::record::{record_with, Limits};
    use std::time::{Duration, Instant};
    // Wall time spent outside the user's code: few steps, no MAX_STEPS.
    // A unique source, so the first call is never a cache hit.
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let src = format!(
        "// {nonce}\n#include <cstdio>\n#include <unistd.h>\nint main() {{\n  \
         printf(\"start\\n\");\n  sleep(120);\n  printf(\"never\\n\");\n}}\n"
    );
    let limits = Limits {
        wall: Duration::from_secs(4),
        ..Limits::default()
    };
    let t = Instant::now();
    let rec = record_with(&src, Lang::Cpp, "", &limits).expect("record");
    assert!(
        t.elapsed() < Duration::from_secs(30),
        "watchdog took {:?}",
        t.elapsed()
    );
    assert!(rec.dir.join("watchdog").is_file());
    let log = load(&rec);
    // The header is written at startup, so even an unflushed tail leaves a
    // readable log; it must not claim the program ended.
    assert!(!log.evs.iter().any(|e| matches!(e, Ev::End { .. })));
    // A wall-timeout run is never served from the cache: the same call
    // records again (and is killed again).
    let status = std::fs::read_to_string(rec.dir.join("status")).unwrap();
    assert_eq!(status.trim(), "wall_timeout");
    let t = Instant::now();
    let again = record_with(&src, Lang::Cpp, "", &limits).expect("record");
    assert!(
        t.elapsed() >= Duration::from_secs(3),
        "served from cache: {:?}",
        t.elapsed()
    );
    assert!(again.dir.join("watchdog").is_file());
}

#[test]
#[ignore = "needs CPP_TUTOR_DOCKER=1 and the recorder image"]
fn concurrent_records_of_the_same_input_both_succeed() {
    require_docker();
    // Unique source so neither call is a cache hit.
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let src = format!("// {nonce}\n#include <cstdio>\nint main() {{ printf(\"same\\n\"); }}\n");
    let handles: Vec<_> = (0..2)
        .map(|_| {
            let src = src.clone();
            std::thread::spawn(move || record(&src, Lang::Cpp, ""))
        })
        .collect();
    let recs: Vec<Recording> = handles
        .into_iter()
        .map(|h| h.join().expect("thread").expect("record"))
        .collect();
    assert_eq!(recs[0].dir, recs[1].dir, "same input, same run dir");
    for rec in &recs {
        let log = load(rec);
        assert_eq!(stdout_of(&log), "same\n");
        assert!(matches!(log.evs.last(), Some(Ev::End { exit_code: 0 })));
    }
}

/// Runs record.sh in the image on a scratch dir holding `files`, with
/// `CPP_TUTOR_VALGRIND` pointing at `valgrind` (path inside the container).
fn record_sh(files: &[(&str, &str)], valgrind: &str) -> Option<i32> {
    let dir = std::env::temp_dir().join(format!(
        "cpp-tutor-recsh-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, body) in files {
        std::fs::write(dir.join(name), body).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir.join(name), std::fs::Permissions::from_mode(0o755))
                .unwrap();
        }
    }
    let status = std::process::Command::new("docker")
        .args(["run", "--rm", "--net=none", "-e"])
        .arg(format!("CPP_TUTOR_VALGRIND={valgrind}"))
        .arg("-v")
        .arg(format!("{}:/work", dir.display()))
        .args(["cpp-tutor-recorder:dev", "/recorder/record.sh", "cpp"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .expect("docker run");
    let _ = std::fs::remove_dir_all(&dir);
    status.code()
}

#[test]
#[ignore = "needs CPP_TUTOR_DOCKER=1 and the recorder image"]
fn record_sh_reports_valgrind_failures_as_status_3() {
    require_docker();
    let prog = ("usercode.cpp", "int main() { return 0; }\n");
    // Valgrind that writes no log at all.
    assert_eq!(record_sh(&[prog], "/bin/true"), Some(3));
    // Valgrind that writes a header, then dies with an internal error.
    let fake =
        "#!/bin/sh\nprintf 'CPTL\\001\\000\\002\\100\\000\\016./usercode.exe' > /work/run.tlog\n\
                echo \"==1== valgrind: the 'impossible' happened:\" > /work/valgrind.log\nexit 1\n";
    assert_eq!(
        record_sh(&[prog, ("fakevg.sh", fake)], "/work/fakevg.sh"),
        Some(3)
    );
    // The real recorder on a program that segfaults is a good recording.
    let crash = ("usercode.cpp", "int main() { int* p = nullptr; *p = 1; }\n");
    assert_eq!(
        record_sh(&[crash], "/opt/valgrind/inst/bin/valgrind"),
        Some(0)
    );
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn killing_the_command_ends_its_container() {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let file = std::env::temp_dir().join(format!("cpp-tutor-killed-{}.cpp", std::process::id()));
    let nonce = Instant::now();
    let src = format!("#include <unistd.h>\nint main() {{ sleep(100); }} // {nonce:?}\n");
    std::fs::write(&file, src).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_cpp-tutor"))
        .args(["record", file.to_str().unwrap()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    // The container's name has the recording process in it.
    let pid = child.id();
    let running = || {
        let filter = format!("name=cpp-tutor-rec-.*{pid}");
        let out = Command::new("docker")
            .args(["ps", "-q", "--filter", &filter])
            .output()
            .unwrap();
        !out.stdout.is_empty()
    };
    let wait = |what: bool| {
        let begun = Instant::now();
        while running() != what {
            assert!(
                begun.elapsed() < Duration::from_secs(20),
                "running: {}",
                !what
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    wait(true);
    child.kill().unwrap();
    child.wait().unwrap();
    wait(false);
    let _ = std::fs::remove_file(file);
}
