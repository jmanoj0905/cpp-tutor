//! Exercise the analyses gate without Docker or the user's cached recordings.
use cpp_tutor_cli::gate::analyses::{compare, Kind};
use cpp_tutor_cli::gate::Verdict;
use cpp_tutor_cli::jsonv::{parse, Json};
use std::process::Command;

fn json(s: &str) -> Json {
    parse(s).unwrap()
}

#[test]
fn analyses_gate_normalises_addresses() {
    let old =
        json(r#"{"callTree":{"nodes":[{"address":"0x10_0","label":"p=0x20","args":["0x20"]}]}}"#);
    let new = json(r#"{"nodes":[{"address":"0x30_0","label":"p=0x40","args":["0x40"]}]}"#);
    assert_eq!(compare(Kind::Calls, &old, Some(new)).verdict, Verdict::Ok);
    let broken = json(r#"{"nodes":[{"address":"0x30_0","label":"p=0x40","args":["0x30"]}]}"#);
    assert_eq!(
        compare(Kind::Calls, &old, Some(broken)).verdict,
        Verdict::Diff
    );
}

#[test]
fn analyses_gate_sorts_map_keys() {
    let old = json(
        r#"{"dp":{"readSteps":[["b",[1,2]],["a",[3]]],"cone":[["a",{"operands":[[0,1],[0,2]]}]]}}"#,
    );
    let new =
        json(r#"{"readSteps":[["a",[3]],["b",[1,2]]],"cone":[["a",{"operands":[[0,1],[0,2]]}]]}"#);
    assert_eq!(compare(Kind::Dp, &old, Some(new)).verdict, Verdict::Ok);
    // An ordered list of two-element coordinates must never be sorted as a map.
    let reordered =
        json(r#"{"readSteps":[["a",[3]],["b",[1,2]]],"cone":[["a",{"operands":[[0,2],[0,1]]}]]}"#);
    assert_eq!(
        compare(Kind::Dp, &old, Some(reordered)).verdict,
        Verdict::Diff
    );
}

#[test]
fn compares_only_the_selected_per_step_analysis() {
    let old = json(r#"{"steps":[{"graph":null,"shapes":[]},{"graph":{"value":"?"},"shapes":[]}]}"#);
    let filled = json(r#"[null,{"value":"7"}]"#);
    assert_eq!(
        compare(Kind::Graph, &old, Some(filled)).verdict,
        Verdict::Improvement
    );
    assert_eq!(
        compare(Kind::Shapes, &old, Some(json("[[],[]]"))).verdict,
        Verdict::Ok
    );
    assert_eq!(
        compare(Kind::Shapes, &old, Some(json("[[]]"))).verdict,
        Verdict::Diff
    );
    assert_eq!(
        compare(Kind::Heap, &old, Some(json("[[],[]]"))).verdict,
        Verdict::Fail
    );
}

#[test]
fn unimplemented_kind_reports_fail() {
    let r = compare(Kind::Calls, &json(r#"{"callTree":{}}"#), None);
    assert_eq!(r.verdict, Verdict::Fail);
    assert_eq!(r.label(), "FAIL(unimplemented)");
    assert!(r.note.contains("calls"));
}

#[test]
fn rejects_invalid_modes_before_recording() {
    for flags in [
        &["--kind", "heap"][..],
        &["--analyses", "--kind", "other"],
        &["--analyses", "--steps-only"],
        &["--analyses", "--kind"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_cpp-tutor"))
            .arg("gate")
            .args(flags)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(64), "{flags:?}");
    }
}

#[test]
fn cli_filters_cases_and_writes_an_analysis_report() {
    let home = std::env::temp_dir().join(format!("cpp-tutor-analysis-{}", std::process::id()));
    let cache = home.join(".cache/cpp-tutor");
    let dir = cache.join("goldens/analyses");
    std::fs::create_dir_all(&dir).unwrap();
    for key in ["extras__fib18", "extras__dp_realloc"] {
        std::fs::write(dir.join(format!("{key}.json")), r#"{"steps":[{}]}"#).unwrap();
    }
    let output = Command::new(env!("CARGO_BIN_EXE_cpp-tutor"))
        .args([
            "gate",
            "--analyses",
            "--only",
            "fib18,extras__dp_realloc",
            "--kind",
            "graph",
        ])
        .env("HOME", &home)
        .env("CPP_TUTOR_GATE_DIR", &cache)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(stdout.matches("invalid golden").count(), 2, "{stdout}");
    let report = std::fs::read_to_string(cache.join("gate-report.md")).unwrap();
    assert!(report.contains("extras__fib18") && report.contains("extras__dp_realloc"));
    assert!(report.contains("graph") && !report.contains("extras__spin"));
    assert!(!cache.join("gate-counts.txt").exists());
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn classified_step_gaps_do_not_shift_every_later_scene() {
    use cpp_tutor_cli::gate::{analyses::compare_aligned, StepCompare};
    let mut alignment = StepCompare {
        pairs: vec![(0, 0), (2, 1)],
        ..Default::default()
    };
    let old = json(r#"{"steps":[{"heapTrees":[]},{"heapTrees":[]},{"heapTrees":[{"rows":1}]}]}"#);
    let new = json(r#"[[],[{"rows":1}]]"#);
    assert_eq!(
        compare_aligned(Kind::Heap, &old, new.clone(), &alignment).verdict,
        Verdict::Ok
    );
    let changed = json(r#"[[],[{"rows":2}]]"#);
    assert_eq!(
        compare_aligned(Kind::Heap, &old, changed, &alignment).verdict,
        Verdict::Diff
    );
    alignment.pairs.push((3, 2));
    assert_eq!(
        compare_aligned(Kind::Heap, &old, new, &alignment).verdict,
        Verdict::Fail
    );
}
