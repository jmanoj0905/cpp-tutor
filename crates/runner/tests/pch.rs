//! Precompiled first headers: used when they apply, invisible otherwise.
//! Each test runs `record.sh` (or bare `g++` with its flags minus the PCH
//! directory) in a throwaway container of the recorder image.
use runner::{parse_compile_error, CompileError, Lang, IMAGE};
use std::path::{Path, PathBuf};
use std::process::Command;

fn docker_gate() {
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
}

fn workdir(src: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let dir = runner::runs_dir().unwrap().join(format!(
        "pch-test-{}-{}",
        std::process::id(),
        N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("usercode.cpp"), src).unwrap();
    dir
}

/// Runs `sh -c script` in /work = `dir` and returns gcc.stderr.
fn in_image(dir: &Path, env: &[&str], script: &str) -> String {
    let mount = format!("{}:/work", dir.display());
    let mut cmd = Command::new("docker");
    cmd.args(["run", "--rm", "--net=none", "-v", &mount]);
    for e in env {
        cmd.args(["-e", e]);
    }
    let status = cmd.args([IMAGE, "/bin/sh", "-c", script]).status().unwrap();
    assert!(status.code().is_some(), "container killed");
    std::fs::read_to_string(dir.join("gcc.stderr")).unwrap_or_default()
}

/// `record.sh cpp`'s compile, with the PCH directory.
fn record_compile(src: &str, env: &[&str]) -> String {
    let dir = workdir(src);
    let out = in_image(&dir, env, "/recorder/record.sh cpp >/dev/null 2>&1; true");
    let _ = std::fs::remove_dir_all(&dir);
    out
}

/// The same compile without any precompiled header.
fn plain_compile(src: &str) -> String {
    let dir = workdir(src);
    let out = in_image(
        &dir,
        &[],
        "cd /work && g++ -std=c++17 -ggdb -gdwarf-2 -O0 -fno-omit-frame-pointer \
         -o usercode.exe usercode.cpp 2> gcc.stderr; true",
    );
    let _ = std::fs::remove_dir_all(&dir);
    out
}

fn first_error(stderr: &str) -> CompileError {
    parse_compile_error(stderr, Lang::Cpp)
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn pch_used_for_bits_stdcpp_first() {
    docker_gate();
    let trace = record_compile(
        "#include <bits/stdc++.h>\nint main() { std::cout << 1; }\n",
        &["CPP_TUTOR_COMPILE_TRACE=1"],
    );
    assert!(
        trace
            .lines()
            .any(|l| l.starts_with("! /opt/pch/") && l.ends_with("/bits/stdc++.h.gch")),
        "no valid PCH in -H output:\n{}",
        trace.lines().take(5).collect::<Vec<_>>().join("\n")
    );
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn pch_used_for_iostream_first() {
    docker_gate();
    let trace = record_compile(
        "#include <iostream>\nint main() { std::cout << 1; }\n",
        &["CPP_TUTOR_COMPILE_TRACE=1"],
    );
    assert!(
        trace
            .lines()
            .any(|l| l.starts_with("! /opt/pch/") && l.ends_with("/iostream.gch")),
        "no valid PCH in -H output:\n{}",
        trace.lines().take(5).collect::<Vec<_>>().join("\n")
    );
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn missing_include_still_fails() {
    docker_gate();
    let src = "#include <vector>\nint main() { std::vector<int> v{1}; std::cout << v[0]; }\n";
    let with = first_error(&record_compile(src, &[]));
    let without = first_error(&plain_compile(src));
    assert_eq!(with.line, Some(2), "{with:?}");
    assert!(with.message.contains("cout"), "{with:?}");
    assert_eq!(with, without);
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn compile_errors_unchanged_on_compile_error_fixture() {
    docker_gate();
    let src = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/dp/compile-error.cpp"),
    )
    .unwrap();
    let with = first_error(&record_compile(&src, &[]));
    let without = first_error(&plain_compile(&src));
    assert!(with.line.is_some(), "{with:?}");
    assert_eq!(with, without);
}

/// Any header after another, whichever of them is precompiled.
#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn headers_that_include_each_other_compile() {
    docker_gate();
    let headers = [
        "iostream",
        "vector",
        "string",
        "queue",
        "memory",
        "list",
        "utility",
        "cstdio",
        "functional",
        "map",
        "algorithm",
        "bits/stdc++.h",
    ];
    for first in headers {
        let mut src = format!("#include <{first}>\n");
        for h in headers {
            src += &format!("#include <{h}>\n");
        }
        src += "int main() { std::priority_queue<int> q; std::function<int()> f = [] { return 0; }; return f(); }\n";
        assert_eq!(record_compile(&src, &[]), "", "{first} first");
    }
}
