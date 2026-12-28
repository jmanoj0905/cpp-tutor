//! `cpp-tutor show` end to end (records with the recorder image, so it is
//! `#[ignore]`d; run it with `CPP_TUTOR_DOCKER=1 ... -- --ignored`).

use cpp_tutor_cli::jsonv::{self, Json};
use cpp_tutor_cli::show::{show, Steps};
use std::path::PathBuf;

fn require_docker() {
    assert_eq!(
        std::env::var("CPP_TUTOR_DOCKER").as_deref(),
        Ok("1"),
        "set CPP_TUTOR_DOCKER=1 to run the Docker tests"
    );
}

#[test]
#[ignore = "needs CPP_TUTOR_DOCKER=1 and the recorder image"]
fn show_prints_one_steps_visual_json() {
    require_docker();
    let legacy = cpp_tutor_cli::record::Limits::legacy();
    let file =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/equivalence/loops_returns.cpp");
    let first =
        jsonv::parse(&show(&file, Steps::One(0), "", &legacy).expect("show")).expect("json");
    let n = first.get("steps").and_then(Json::as_f64).expect("steps") as usize;
    assert!(n > 1);
    let last =
        jsonv::parse(&show(&file, Steps::One(n - 1), "", &legacy).expect("show")).expect("json");
    assert_eq!(
        last.get("step").and_then(Json::as_f64),
        Some((n - 1) as f64)
    );
    let mem = last.get("memory").expect("memory");
    for k in ["globals", "frames", "heap", "links"] {
        assert!(mem.get(k).and_then(Json::as_arr).is_some(), "memory.{k}");
    }
    assert!(last.get("event").and_then(Json::as_str).is_some());
    let all = show(&file, Steps::All, "", &legacy).expect("show");
    assert_eq!(all.lines().count(), n);
    let line = jsonv::parse(all.lines().last().unwrap()).expect("json");
    assert_eq!(line.get("step"), last.get("step"));
    let err = show(&file, Steps::One(n), "", &legacy).unwrap_err();
    assert!(err.contains("out of range"), "{err}");
}
