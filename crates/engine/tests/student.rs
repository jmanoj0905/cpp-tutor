//! What students stumbled over in ordinary programs.
mod common;
use common::Shown;
use engine::steps::Event;

fn student() -> engine::Session {
    common::session("student", include_str!("data/student.cpp"))
}

/// The heap lies below a thread's stack, near enough to look like the unused
/// part of it.
#[test]
fn a_map_in_a_thread_shows_its_entries() {
    let m = Shown::at(&student(), "puts(\"THREAD\")");
    assert_eq!(m.text("prices.[1].key"), "\"tea\"");
    assert_eq!(m.text("prices.[1].value"), "11");
}

/// GCC opens the loop's scope before the loop's variable has a value.
#[test]
fn a_variable_shows_until_another_of_its_name_is_declared() {
    let s = student();
    let loop_ = common::step_on(&s, "for (int i = 0");
    assert_eq!(Shown::step(&s, loop_).text("i"), "5");
    assert_eq!(Shown::at(&s, "puts(\"INSIDE\")").text("i"), "0");
}

#[test]
fn a_function_without_its_return_ends_in_an_error() {
    let s = common::session_ending(
        "unfinished",
        include_str!("data/unfinished.cpp"),
        Some("Process terminating with default action of signal 5 (SIGTRAP)"),
    );
    let last = s.rows() - 1;
    assert_eq!(s.row(last).event, Event::Exception);
    assert!(s.error_at(last).is_some_and(|e| e.contains("SIGTRAP")));
}

#[test]
fn a_crash_is_told_apart_from_a_memory_error() {
    let title = |signal: &str| {
        let msg = format!("Process terminating with default action of signal {signal}");
        engine::ub::diagnose(&msg).unwrap().title
    };
    assert_eq!(title("5 (SIGTRAP)"), "No value returned");
    assert_eq!(title("4 (SIGILL)"), "No value returned");
    assert_eq!(title("8 (SIGFPE)"), "Impossible arithmetic");
    assert_eq!(title("6 (SIGABRT)"), "The program gave up");
    assert_eq!(title("11 (SIGSEGV)"), "Crash");
    assert_eq!(engine::ub::diagnose("odd").unwrap().title, "Memory error");
}
