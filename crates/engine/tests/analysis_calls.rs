use engine::analysis::calls::{
    build_call_tree, final_label, inspect_variable, node_state, settled_entry_step, NodeState,
};
use engine::Session;
use runner::Recording;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::Instant,
};

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

fn gunzip(path: &Path) -> Vec<u8> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(fs::File::open(path).unwrap())
        .read_to_end(&mut out)
        .unwrap();
    out
}

fn session() -> Session {
    let dir = std::env::temp_dir().join(format!(
        "cpp-tutor-calls-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("usercode.cpp"),
        fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/recursion/fib.cpp"),
        )
        .unwrap(),
    )
    .unwrap();
    let exe = dir.join("usercode.exe");
    let log = dir.join("trace.tlog");
    fs::write(&exe, gunzip(&data("fib.exe.gz"))).unwrap();
    fs::write(&log, gunzip(&data("fib.tlog.gz"))).unwrap();
    Session::open(&Recording {
        dir,
        exe,
        log,
        compile_error: None,
        end_error: None,
        stages: None,
        limits: runner::Limits::legacy(),
        stopped: None,
    })
    .unwrap()
}

#[test]
fn fib_tree_has_recursion_nesting_and_stable_call_labels() {
    let s = session();
    let tree = build_call_tree(&s);
    assert!(tree.has_recursion);
    assert_eq!(tree.roots.len(), 1);
    assert_eq!(tree.roots[0].func_name, "main");
    let fib = tree.roots[0]
        .children
        .iter()
        .find(|n| n.func_name == "fib")
        .unwrap();
    assert_eq!(fib.label, "fib(4)");
    assert_eq!(
        fib.children
            .iter()
            .map(|n| n.label.as_str())
            .collect::<Vec<_>>(),
        ["fib(3)", "fib(2)"]
    );
    assert_eq!(
        tree.nodes.iter().filter(|n| n.func_name == "fib").count(),
        9
    );
}

#[test]
fn recursive_arguments_match_full_frame_inspection_at_each_depth() {
    let s = session();
    let tree = build_call_tree(&s);
    let mut checked = 0;
    for call in tree.nodes.iter().filter(|call| call.func_name == "fib") {
        let at = settled_entry_step(&s, call);
        let inspected = inspect_variable(&s, call, "n", at).unwrap();
        assert_eq!(call.args.len(), 1);
        assert_eq!(call.args[0].name, "n");
        assert_eq!(call.args[0].value, inspected.cell.value, "call {}", call.id);
        checked += 1;
    }
    assert_eq!(checked, 9);
}

#[test]
fn states_labels_and_variable_inspection_follow_invocation() {
    let s = session();
    let tree = build_call_tree(&s);
    let leaf = tree
        .nodes
        .iter()
        .rfind(|n| n.func_name == "fib" && n.children.is_empty())
        .unwrap();
    assert!(matches!(node_state(leaf, 0), NodeState::Future));
    assert_eq!(
        final_label(leaf),
        format!(
            "{} → {}",
            leaf.label,
            leaf.return_value.as_deref().unwrap_or("?")
        )
    );
    let at = settled_entry_step(&s, leaf);
    assert!(at >= leaf.enter_step);
    assert!(at <= leaf.exit_step.unwrap_or(s.rows() - 1));
    let inspected = inspect_variable(&s, leaf, "n", at).unwrap();
    assert_eq!(inspected.step, at);
    assert!(!inspected.deref);
    assert_eq!(inspected.cell.value, "0");
}

#[test]
#[ignore = "requires Docker and an optimized build"]
fn call_tree_fib18_under_budget() {
    if std::env::var_os("CPP_TUTOR_DOCKER").is_none() {
        return;
    }
    let source = include_str!("../../../tests/equivalence/fib18.cpp");
    let recording = runner::record_compat(source, runner::Lang::Cpp, "").unwrap();
    let s = Session::open(&recording).unwrap();
    assert_eq!(s.rows(), 2000);
    let start = Instant::now();
    let tree = build_call_tree(&s);
    assert!(!tree.nodes.is_empty());
    assert!(
        start.elapsed().as_millis() < 5,
        "call tree took {:?}",
        start.elapsed()
    );
}

fn recorded(source: &str, lang: runner::Lang) -> Session {
    let rec = runner::record_compat(source, lang, "").unwrap();
    assert!(rec.compile_error.is_none(), "{:?}", rec.compile_error);
    Session::open(&rec).unwrap()
}

#[test]
#[ignore = "needs Docker"]
fn a_member_function_is_labelled_with_what_was_written() {
    let s = recorded(
        include_str!("../../../tests/fixtures/shapes/list-reverse.cpp"),
        runner::Lang::Cpp,
    );
    let node = &s.call_tree().nodes[1];
    assert_eq!(node.label, "ListNode::ListNode(1)");
    // Which object it is stays in the call's detail.
    assert_eq!(node.args[0].name, "this");
    assert!(node.args[0].value.starts_with("0x"));

    // In C that is a name like any other.
    let s = recorded(
        "int twice(int this) {\n    return 2 * this;\n}\nint main(void) {\n    return twice(3);\n}\n",
        runner::Lang::C,
    );
    assert_eq!(s.call_tree().nodes[1].label, "twice(3)");
}

#[test]
#[ignore = "needs Docker"]
fn library_frames_in_a_row_are_one_call() {
    let s = recorded(
        include_str!("../../../tests/equivalence/qsort_cb.cpp"),
        runner::Lang::Cpp,
    );
    let tree = s.call_tree();
    let main = &tree.roots[0];
    assert_eq!(main.children.len(), 1);
    let library = &main.children[0];
    assert!(library.is_library());
    assert_eq!(final_label(library), "library code");
    assert!(library.children.iter().all(|c| c.func_name == "cmp"));
    // The library calls `cmp` again and again with nothing recorded between.
    let entered: Vec<_> = library.children.iter().map(|c| c.enter_step).collect();
    assert_eq!(entered, [3, 9, 15, 21, 27, 33, 39, 45]);
    let left: Vec<_> = library.children.iter().map(|c| c.exit_step).collect();
    assert_eq!(left, [8, 14, 20, 26, 32, 38, 44, 50].map(Some));
    assert_eq!(tree.nodes.len(), 2 + library.children.len());
    assert!(tree.nodes.iter().enumerate().all(|(i, n)| n.id == i));
    assert!(!tree.has_recursion);
    // A call still finds its frame, however many library frames are between.
    for n in &library.children {
        assert!(inspect_variable(&s, n, "x", settled_entry_step(&s, n)).is_some());
    }
}

/// The program counts its own calls; the tree must agree with its output.
#[test]
#[ignore = "needs Docker"]
fn every_call_from_library_code_is_its_own_call() {
    let programs = [
        // One line: a call can be a single step.
        "int cmp(const void *a, const void *b) { n++; return *(const int *)a - *(const int *)b; }\n",
        // The last thing a call does is call something else.
        "int sign(int d) { return d; }\nint cmp(const void *a, const void *b) {\n    n++;\n    return sign(*(const int *)a - *(const int *)b);\n}\n",
        "int sign(int d) { return d; }\nint cmp(const void *a, const void *b) { n++; return sign(*(const int *)a - *(const int *)b); }\n",
        // Recursion inside a callback is not another callback.
        "int down(int d) { return d <= 0 ? 0 : down(d - 1); }\nint cmp(const void *a, const void *b) {\n    n++;\n    int d = *(const int *)a - *(const int *)b;\n    down(1);\n    down(2);\n    return d;\n}\n",
    ];
    for cmp in programs {
        let source = format!(
            "#include <cstdio>\n#include <cstdlib>\nint n = 0;\n{cmp}int main() {{\n    int a[6] = {{5, 2, 6, 1, 4, 3}};\n    qsort(a, 6, sizeof(int), cmp);\n    printf(\"%d\", n);\n    return 0;\n}}\n"
        );
        let s = recorded(&source, runner::Lang::Cpp);
        let count = |name: &str| {
            let nodes = &s.call_tree().nodes;
            nodes.iter().filter(|n| n.func_name == name).count()
        };
        let ran: usize = s.stdout_at(s.rows() - 1).parse().unwrap();
        assert!(ran > 5);
        assert_eq!(count("cmp"), ran, "{cmp}");
        if cmp.contains("sign") {
            assert_eq!(count("sign"), ran, "{cmp}");
        }
        if cmp.contains("down") {
            assert_eq!(count("down"), 5 * ran, "{cmp}");
        }
    }

    let s = recorded(
        "#include <algorithm>\n#include <cstdio>\nint n = 0;\nint main() {\n    int a[6] = {5, 2, 6, 1, 4, 3};\n    std::sort(a, a + 6, [](int x, int y) { n++; return x < y; });\n    printf(\"%d\", n);\n    return 0;\n}\n",
        runner::Lang::Cpp,
    );
    let ran: usize = s.stdout_at(s.rows() - 1).parse().unwrap();
    let nodes = &s.call_tree().nodes;
    let lambdas = nodes
        .iter()
        .filter(|n| n.func_name.starts_with("main::{lambda"));
    assert_eq!(lambdas.count(), ran);
}

#[test]
#[ignore = "needs Docker"]
fn an_object_being_constructed_is_not_a_dangling_pointer() {
    let s = recorded(
        include_str!("../../../tests/fixtures/shapes/list-reverse.cpp"),
        runner::Lang::Cpp,
    );
    let mut seen = 0;
    for i in 0..s.rows() {
        let m = s.model_at(i, &mut engine::model::CellArena::default());
        for f in &m.frames {
            for c in m.cells.cells(f.cells) {
                if m.cells.get(c.name) == "this" && m.cells.get(c.display_value).contains("0x") {
                    assert_ne!(c.unresolved, Some(true), "step {i}");
                    seen += 1;
                }
            }
        }
    }
    assert!(seen >= 6);

    // One that dangles as the call starts still says so.
    let s = recorded(
        "void look(int *p) {\n    int x = 0;\n}\nint main() {\n    int *p = new int(1);\n    delete p;\n    look(p);\n    return 0;\n}\n",
        runner::Lang::Cpp,
    );
    let i = (0..s.rows()).find(|&i| s.row(i).frames.len() == 2).unwrap();
    let m = s.model_at(i, &mut engine::model::CellArena::default());
    assert_eq!(m.cells.cells(m.frames[1].cells)[0].unresolved, Some(true));
}
