use cpp_tutor_app::run::*;
use runner::{CompileError, Lang, RecordRequest, Recording};
fn start() -> RunEvent {
    RunEvent::Visualize(RecordRequest {
        src: "int main(){}".into(),
        lang: Lang::Cpp,
        stdin: String::new(),
        limits: runner::Limits::legacy(),
    })
}
#[test]
fn visualize_from_idle_starts_record() {
    let (s, e) = reduce(&RunState::Idle, start());
    assert!(matches!(s, RunState::Compiling));
    assert!(matches!(e.as_slice(), [Effect::StartRecord(_)]));
}
#[test]
fn esc_while_recording_returns_to_edit() {
    let (s, e) = reduce(&RunState::Recording, RunEvent::Esc);
    assert!(matches!(s, RunState::Cancelled));
    assert!(matches!(e.as_slice(), [Effect::Cancel, Effect::EnterEdit]));
}
#[test]
fn new_run_cancels_previous() {
    let (_, e) = reduce(&RunState::Recording, start());
    assert!(matches!(
        e.as_slice(),
        [Effect::Cancel, Effect::StartRecord(_)]
    ));
}
#[test]
fn compile_error_marks_line_and_stays_in_edit() {
    let r = Recording {
        dir: Default::default(),
        log: Default::default(),
        exe: Default::default(),
        compile_error: Some(CompileError {
            message: "expected ;".into(),
            line: Some(5),
            ..Default::default()
        }),
        end_error: None,
        stages: None,
        limits: runner::Limits::legacy(),
        stopped: None,
    };
    let (s, e) = reduce(&RunState::Compiling, RunEvent::Recorded(Ok(r)));
    assert!(matches!(s, RunState::CompileError { line: Some(5), .. }));
    assert!(matches!(e.as_slice(), [Effect::EnterEdit]));
}
#[test]
fn cancelled_run_ignores_late_progress() {
    assert!(matches!(
        reduce(
            &RunState::Cancelled,
            RunEvent::Progress(runner::Phase::Recording)
        )
        .0,
        RunState::Cancelled
    ));
}
#[test]
fn stdin_notice_shown_when_source_reads_cin() {
    for word in ["cin", "scanf", "getchar", "fgets", "getline"] {
        assert!(reads_stdin(&format!("std::{word}(x);")))
    }
    assert!(!reads_stdin("int coincidental, my_getline;"));
}

// ---- Record ahead while typing ----

use std::time::{Duration, Instant};

const IMG: &str = "sha256:test";

fn req(src: &str) -> RecordRequest {
    RecordRequest {
        src: src.into(),
        lang: Lang::Cpp,
        stdin: String::new(),
        limits: runner::Limits::legacy(),
    }
}

fn due_event(src: &str, cached: bool) -> RunEvent {
    let r = req(src);
    RunEvent::SpeculateDue {
        key: runner::run_key_for(&r, IMG),
        req: r,
        cached,
    }
}

fn spec_of(src: &str, id: u64, done: bool) -> Option<Speculation> {
    Some(Speculation {
        key: runner::run_key_for(&req(src), IMG),
        id,
        done,
    })
}

#[test]
fn speculate_due_starts_one_run() {
    let (spec, fx) = reduce_spec(&None, &RunState::Idle, &due_event("a", false), IMG);
    let spec = spec.expect("a speculation");
    assert!(!spec.done);
    assert_eq!(spec.key, runner::run_key_for(&req("a"), IMG));
    assert!(
        matches!(fx.as_slice(), [Effect::StartSpeculate(id, r)] if *id == spec.id && r.src == "a"),
        "{fx:?}"
    );
}

#[test]
fn speculate_skips_cached_key() {
    let (spec, fx) = reduce_spec(&None, &RunState::Idle, &due_event("a", true), IMG);
    assert!(spec.is_none());
    assert!(fx.is_empty(), "{fx:?}");
    // Nor does a key already speculated (finished or not) start another.
    let had = spec_of("a", 3, true);
    let (spec, fx) = reduce_spec(&had, &RunState::Idle, &due_event("a", false), IMG);
    assert_eq!(spec, had);
    assert!(fx.is_empty(), "{fx:?}");
}

#[test]
fn new_key_cancels_running_speculation() {
    let (spec, fx) = reduce_spec(
        &spec_of("a", 3, false),
        &RunState::Idle,
        &due_event("b", false),
        IMG,
    );
    let spec = spec.unwrap();
    assert_ne!(spec.id, 3);
    assert!(
        matches!(fx.as_slice(), [Effect::CancelSpeculate(3), Effect::StartSpeculate(id, _)] if *id == spec.id),
        "{fx:?}"
    );
}

#[test]
fn visualize_same_key_in_flight_adopts() {
    let (run, spec, fx) = reduce_with_spec(
        &spec_of("a", 4, false),
        &RunState::Idle,
        RunEvent::Visualize(req("a")),
        IMG,
    );
    assert!(matches!(run, RunState::Recording));
    // Adopting ends the speculation: the run is now the user's.
    assert_eq!(spec, spec_of("a", 4, true));
    assert!(matches!(fx.as_slice(), [Effect::Adopt(4)]), "{fx:?}");
}

#[test]
fn visualize_other_key_cancels_speculation_first() {
    let (run, spec, fx) = reduce_with_spec(
        &spec_of("a", 4, false),
        &RunState::Idle,
        RunEvent::Visualize(req("b")),
        IMG,
    );
    assert!(matches!(run, RunState::Compiling));
    assert!(spec.is_none_or(|s| s.done && s.key != runner::run_key_for(&req("a"), IMG)));
    assert!(
        matches!(fx.as_slice(), [Effect::CancelSpeculate(4), Effect::StartRecord(r)] if r.src == "b"),
        "{fx:?}"
    );
}

#[test]
fn visualize_after_finished_speculation_records_from_cache() {
    // The runner serves a finished key from its cache: a normal start.
    let (run, _, fx) = reduce_with_spec(
        &spec_of("a", 4, true),
        &RunState::Idle,
        RunEvent::Visualize(req("a")),
        IMG,
    );
    assert!(matches!(run, RunState::Compiling));
    assert!(matches!(fx.as_slice(), [Effect::StartRecord(_)]), "{fx:?}");
}

#[test]
fn speculative_compile_error_shows_nothing() {
    // A finished speculation (a compile error included) only marks the
    // speculation done; the run state stays Idle.
    let (run, spec, fx) = reduce_with_spec(
        &spec_of("a", 5, false),
        &RunState::Idle,
        RunEvent::SpecFinished { id: 5, ok: true },
        IMG,
    );
    assert!(matches!(run, RunState::Idle));
    assert_eq!(spec, spec_of("a", 5, true));
    assert!(fx.is_empty(), "{fx:?}");
}

#[test]
fn speculative_failure_is_silent() {
    // Docker stopping mid-speculation: nothing changes on screen, and the
    // key is not treated as recorded, so Visualize runs it for real (and
    // shows the preflight message there).
    let (run, spec, fx) = reduce_with_spec(
        &spec_of("a", 5, false),
        &RunState::Idle,
        RunEvent::SpecFinished { id: 5, ok: false },
        IMG,
    );
    assert!(matches!(run, RunState::Idle));
    assert!(fx.is_empty(), "{fx:?}");
    let (run, _, fx) = reduce_with_spec(&spec, &run, RunEvent::Visualize(req("a")), IMG);
    assert!(matches!(run, RunState::Compiling));
    assert!(matches!(fx.as_slice(), [Effect::StartRecord(_)]), "{fx:?}");
}

#[test]
fn stale_spec_finish_is_ignored() {
    let had = spec_of("b", 6, false);
    let (_, spec, fx) = reduce_with_spec(
        &had,
        &RunState::Idle,
        RunEvent::SpecFinished { id: 5, ok: true },
        IMG,
    );
    assert_eq!(spec, had);
    assert!(fx.is_empty());
}

#[test]
fn esc_during_adopted_run_cancels() {
    let (run, spec, _) = reduce_with_spec(
        &spec_of("a", 4, false),
        &RunState::Idle,
        RunEvent::Visualize(req("a")),
        IMG,
    );
    let (run, _, fx) = reduce_with_spec(&spec, &run, RunEvent::Esc, IMG);
    assert!(matches!(run, RunState::Cancelled));
    assert!(
        matches!(fx.as_slice(), [Effect::Cancel, Effect::EnterEdit]),
        "{fx:?}"
    );
}

#[test]
fn due_only_after_full_pause() {
    let t = Instant::now();
    let delay = Duration::from_millis(800);
    assert!(!due(t, t + Duration::from_millis(799), delay));
    assert!(due(t, t + Duration::from_millis(800), delay));
}

#[test]
fn no_speculation_while_playing_back() {
    for run in [RunState::Compiling, RunState::Recording, RunState::Indexing] {
        let (spec, fx) = reduce_spec(&None, &run, &due_event("a", false), IMG);
        assert!(spec.is_none() && fx.is_empty(), "{}", run.stage());
    }
    // Playback (Ready) needs a session; Ready is covered by `editing`.
    assert!(!speculation_allowed(&RunState::Compiling));
    assert!(speculation_allowed(&RunState::Idle));
    assert!(speculation_allowed(&RunState::CompileError {
        message: String::new(),
        line: None
    }));
}

#[test]
fn edit_cancels_running_speculation() {
    let (spec, fx) = reduce_spec(
        &spec_of("a", 7, false),
        &RunState::Idle,
        &RunEvent::Edited,
        IMG,
    );
    // Nothing live remains, and the stale key isn't remembered as recorded.
    assert!(spec.is_none_or(|s| s.done && s.key != runner::run_key_for(&req("a"), IMG)));
    assert!(
        matches!(fx.as_slice(), [Effect::CancelSpeculate(7)]),
        "{fx:?}"
    );
    // A finished speculation stays: its run is in the cache.
    let done = spec_of("a", 7, true);
    let (spec, fx) = reduce_spec(&done, &RunState::Idle, &RunEvent::Edited, IMG);
    assert_eq!(spec, done);
    assert!(fx.is_empty());
}

#[test]
fn speculation_ids_never_repeat() {
    // An id reused after a cancel would be routed to an earlier adoption
    // of the same id, losing its result (Visualize then hangs).
    let (spec, _) = reduce_spec(
        &spec_of("a", 7, false),
        &RunState::Idle,
        &RunEvent::Edited,
        IMG,
    );
    let (spec, _) = reduce_spec(&spec, &RunState::Idle, &due_event("b", false), IMG);
    assert!(spec.as_ref().unwrap().id > 7, "{spec:?}");
    let (_, spec, _) = reduce_with_spec(
        &spec_of("a", 7, false),
        &RunState::Idle,
        RunEvent::Visualize(req("b")),
        IMG,
    );
    let (spec, _) = reduce_spec(&spec, &RunState::Idle, &due_event("c", false), IMG);
    assert!(spec.as_ref().unwrap().id > 7, "{spec:?}");
    // A cancelled speculation's key may be speculated again.
    let (spec, _) = reduce_spec(
        &spec_of("a", 7, false),
        &RunState::Idle,
        &RunEvent::Edited,
        IMG,
    );
    let (spec, fx) = reduce_spec(&spec, &RunState::Idle, &due_event("a", false), IMG);
    assert!(
        matches!(fx.as_slice(), [Effect::StartSpeculate(..)]),
        "{fx:?} {spec:?}"
    );
}
