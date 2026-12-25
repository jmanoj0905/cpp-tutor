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
    assert!(library.children.len() > 1);
    assert!(library.children.iter().all(|c| c.func_name == "cmp"));
    assert_eq!(tree.nodes.len(), 2 + library.children.len());
    assert!(tree.nodes.iter().enumerate().all(|(i, n)| n.id == i));
    assert!(!tree.has_recursion);
    // A call still finds its frame, however many library frames are between.
    for n in &library.children {
        assert!(inspect_variable(&s, n, "x", settled_entry_step(&s, n)).is_some());
    }
}
