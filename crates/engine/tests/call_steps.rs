//! Stepping over and out of calls, against the call tree of the same run.
use engine::{analysis::calls::CallTree, Session};
use runner::{Lang, Recording};
use std::{fs, io::Read, path::Path};

fn fixture(name: &str) -> Session {
    let gunzip = |file: String| {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(fs::File::open(path.join(file)).unwrap())
            .read_to_end(&mut out)
            .unwrap();
        out
    };
    let dir = std::env::temp_dir().join(format!("cpp-tutor-steps-{}-{name}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("usercode.cpp"), "").unwrap();
    let (exe, log) = (dir.join("usercode.exe"), dir.join("trace.tlog"));
    fs::write(&exe, gunzip(format!("{name}.exe.gz"))).unwrap();
    fs::write(&log, gunzip(format!("{name}.tlog.gz"))).unwrap();
    let s = Session::open(&Recording {
        dir: dir.clone(),
        exe,
        log,
        compile_error: None,
        end_error: None,
        stages: None,
        limits: runner::Limits::legacy(),
        stopped: None,
    })
    .unwrap();
    fs::remove_dir_all(dir).unwrap();
    s
}

/// The tree's nodes on the stack at each step, outermost first.
fn stacks(tree: &CallTree, rows: usize) -> Vec<Vec<usize>> {
    let mut at = vec![Vec::new(); rows];
    for n in &tree.nodes {
        for stack in &mut at[n.enter_step..=n.exit_step.unwrap_or(rows - 1)] {
            stack.push(n.id)
        }
    }
    at
}

/// Every `every`-th step against a search of the steps after it.
fn check(name: &str, s: &Session, every: usize) {
    let at = stacks(s.call_tree(), s.rows());
    for i in (0..s.rows()).step_by(every) {
        let top = at[i].last().unwrap();
        let out = (i + 1..s.rows()).find(|&j| !at[j].contains(top));
        assert_eq!(s.step_out(i), out, "out of {name} at {i}");
        let over = (i + 1..s.rows())
            .find(|&j| at[i].contains(at[j].last().unwrap()) || at[j][0] != at[i][0]);
        assert_eq!(s.step_over(i), over, "over {name} at {i}");
    }
}

#[test]
fn steps_over_and_out_agree_with_the_call_tree() {
    let names = [
        "fib",
        "loops_returns",
        "shortestPathDAG",
        "statics_globals",
        "stl_allocs",
        "decode_core",
        "bench_10k",
    ];
    for name in names {
        let s = fixture(name);
        check(name, &s, s.rows().div_ceil(300));
    }
}

fn recorded(source: &str) -> Session {
    let rec = runner::record_compat(source, Lang::Cpp, "").unwrap();
    assert!(rec.compile_error.is_none(), "{:?}", rec.compile_error);
    Session::open(&rec).unwrap()
}
/// The step of the `n`-th time (from 1) a line is about to run.
fn step(s: &Session, line: i32, n: usize) -> usize {
    s.find_point(line, engine::steps::Event::StepLine, n)
        .unwrap()
}

#[test]
#[ignore = "needs Docker"]
fn recursion_is_stepped_over_by_invocation() {
    let s = recorded(
        "int fact(int n) {\n    if (n < 2)\n        return 1;\n    int rest = fact(n - 1);\n    return n * rest;\n}\nint main() {\n    int a = fact(4);\n    return a;\n}\n",
    );
    check("fact", &s, 1);
    // From `fact(n - 1)` in fact(4): on to line 5 of fact(4), not of fact(2),
    // which gets there first.
    let from = step(&s, 4, 1);
    let to = s.step_over(from).unwrap();
    assert_eq!(s.row(to).line, 5);
    assert_eq!(to, step(&s, 5, 3));
    assert_eq!(s.row(to).frames.len(), s.row(from).frames.len());
    // Out of the innermost call: back in the one that called it.
    let inner = step(&s, 3, 1);
    let back = s.step_out(inner).unwrap();
    assert_eq!(s.row(back).frames.len() + 1, s.row(inner).frames.len());
}

#[test]
#[ignore = "needs Docker"]
fn a_line_with_two_calls_is_passed_in_two_steps() {
    let s = recorded(
        "int one(int x) {\n    return x + 1;\n}\nint two(int x) {\n    return x * 2;\n}\nint main() {\n    int a = two(one(3));\n    return a;\n}\n",
    );
    check("two calls", &s, 1);
    // `main` has a step of its own between the calls, on the same line.
    let line = step(&s, 8, 1);
    let between = step(&s, 8, 2);
    assert_eq!(s.step_over(line), Some(between));
    assert_eq!(s.step_out(step(&s, 2, 1)), Some(between));
    assert_eq!(s.step_over(between), Some(step(&s, 9, 1)));
    assert_eq!(s.step_out(step(&s, 5, 1)), Some(step(&s, 9, 1)));
}

#[test]
#[ignore = "needs Docker"]
fn a_call_that_never_returns_has_nowhere_to_go() {
    let s = recorded(
        "#include <cstdlib>\nvoid stop() {\n    exit(0);\n}\nint main() {\n    stop();\n    return 1;\n}\n",
    );
    let call = step(&s, 6, 1);
    assert_eq!(s.step_over(call), None);
    let inside = s.rows() - 1;
    assert_eq!(s.row(inside).frames.len(), 2);
    assert_eq!(s.step_out(inside), None);
}

#[test]
#[ignore = "needs Docker"]
fn callbacks_from_library_code_are_stepped_over_with_it() {
    let s = recorded(include_str!("../../../tests/equivalence/qsort_cb.cpp"));
    check("qsort", &s, 1);
}
