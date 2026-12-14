use cpp_tutor_app::run::*;
use runner::{CompileError, Lang, RecordRequest, Recording};
fn start() -> RunEvent {
    RunEvent::Visualize(RecordRequest {
        src: "int main(){}".into(),
        lang: Lang::Cpp,
        stdin: String::new(),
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
        }),
        end_error: None,
        stages: None,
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
