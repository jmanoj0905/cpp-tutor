//! `cpp-tutor show` end to end (records with the recorder image, so it runs
//! only when `CPP_TUTOR_DOCKER=1`; otherwise it passes as a no-op).

use cpp_tutor_cli::jsonv::{self, Json};
use cpp_tutor_cli::show::show;
use std::path::PathBuf;

fn docker() -> bool {
    std::env::var("CPP_TUTOR_DOCKER").as_deref() == Ok("1")
}

#[test]
fn show_prints_one_steps_visual_json() {
    if !docker() {
        return;
    }
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tracer/equivalence/loops_returns.cpp");
    let first = jsonv::parse(&show(&file, 0, "").expect("show")).expect("json");
    let n = first.get("steps").and_then(Json::as_f64).expect("steps") as usize;
    assert!(n > 1);
    let last = jsonv::parse(&show(&file, n - 1, "").expect("show")).expect("json");
    assert_eq!(last.get("step").and_then(Json::as_f64), Some((n - 1) as f64));
    let mem = last.get("memory").expect("memory");
    for k in ["globals", "frames", "heap", "links"] {
        assert!(mem.get(k).and_then(Json::as_arr).is_some(), "memory.{k}");
    }
    assert!(last.get("event").and_then(Json::as_str).is_some());
    let err = show(&file, n, "").unwrap_err();
    assert!(err.contains("out of range"), "{err}");
}
