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
    assert_eq!(library.children.len(), 8);
    assert_eq!(library.children[0].enter_step, 3);
    for (one, next) in library.children.iter().zip(&library.children[1..]) {
        assert_eq!(one.exit_step, Some(next.enter_step - 1));
        assert!(next.enter_step >= one.enter_step + 5);
    }
    assert_eq!(library.children[7].exit_step, library.exit_step);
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

/// What each call gave back, read with the function's own type.
#[test]
#[ignore = "needs Docker"]
fn results_read_as_the_function_declares_them() {
    use engine::analysis::calls::CallResult;
    let s = recorded(
        r#"#include <cstdint>
#include <string>
#include <vector>
enum Color { Red, Green = 5 };
struct Pair { int a, b; };
int cell = 7;
bool yes(int x) { return x > 0; }
bool no(int x) {
    return x < 0;
}
bool flip(bool b) { return !b; }
char letter() { return 'q'; }
short small() { return -3; }
unsigned big() { return 4000000000u; }
long long wide() { return 5000000000LL; }
uint8_t byte() { return 200; }
Color tint() { return Green; }
int* where() { return &cell; }
int* nowhere() { return nullptr; }
int& same() { return cell; }
double half() { return 0.5; }
Pair both() { return {1, 2}; }
std::vector<int> many() { return {1, 2, 3}; }
void nothing(int x) { cell = x; }
void early(int x) {
    if (x > 0) return;
    cell = 1;
}
void chained() { return nothing(3); }
int split(int a, int b) {
    return a +
           b;
}
auto deduced(int x) { return x * 2; }
auto quiet(int x) { cell = x; }
const char* label() { return "hi"; }
struct Box {
    int v;
    Box(int x) : v(x) {}
    ~Box() { cell = v; }
    bool full() const { return v > 1; }
};
int fell(int x) {
    if (x > 100) return 1;
}
int main() {
    int n = yes(1) + no(1) + flip(true) + letter() + small();
    n += big() > 1; n += wide() > 1; n += byte() + tint();
    n += *where() + (nowhere() == nullptr) + same();
    n += half() > 0; n += both().a; n += many().size();
    nothing(9);
    early(1);
    early(-1);
    chained();
    n += split(20, 22) + deduced(4);
    quiet(2);
    n += label()[0];
    {
        Box b(4);
        n += b.full();
    }
    auto show = [](int x) { cell = x; };
    show(1);
    auto even = [](int x) { return x % 2 == 0; };
    n += even(3);
    fell(1);
    return n > 0 ? 0 : 1;
}
"#,
        runner::Lang::Cpp,
    );
    let tree = s.call_tree();
    let of = |name: &str| {
        let n = tree.nodes.iter().find(|n| n.func_name == name);
        n.unwrap_or_else(|| panic!("no {name}")).result.clone()
    };
    let value = |v: &str| CallResult::Value(v.into());
    for (name, want) in [
        ("yes", value("true")),
        ("no", value("false")),
        ("flip", value("false")),
        ("letter", value("'q'")),
        ("small", value("-3")),
        ("big", value("4000000000")),
        ("wide", value("5000000000")),
        ("byte", value("200")),
        ("tint", value("5")),
        ("nowhere", value("null")),
        // Not in the register the recorder keeps.
        ("half", CallResult::Unknown),
        // An object, shown as an argument is.
        ("both", value("{…}")),
        ("many", value("{…}")),
        ("nothing", CallResult::Void),
        ("early", CallResult::Void),
        ("chained", CallResult::Void),
        ("split", value("42")),
        ("deduced", value("8")),
        ("quiet", CallResult::Void),
        ("Box::Box", CallResult::Void),
        ("Box::~Box", CallResult::Void),
        ("Box::full", value("true")),
        // It ran off its end: whatever the register held is not a result.
        ("fell", CallResult::Unknown),
    ] {
        assert_eq!(of(name), want, "{name}");
    }
    let CallResult::Value(at) = of("where") else {
        panic!()
    };
    assert!(at.starts_with("0x") && at == at.to_lowercase(), "{at}");
    assert_eq!(of("same"), value(&at));
    assert!(matches!(of("label"), CallResult::Value(v) if v.starts_with("0x")));
    let lambdas: Vec<_> = tree
        .nodes
        .iter()
        .filter(|n| n.func_name.contains("lambda"))
        .map(|n| n.result.clone())
        .collect();
    assert_eq!(lambdas, [CallResult::Void, value("false")]);
    // As the views write them.
    let label = |name: &str| final_label(tree.nodes.iter().find(|n| n.func_name == name).unwrap());
    assert_eq!(label("flip"), "flip(true) → false");
    assert_eq!(label("nothing"), "nothing(9)");
    assert_eq!(label("half"), "half() → ?");
    let where_is = tree.nodes.iter().find(|n| n.func_name == "Box::Box");
    assert!(where_is.unwrap().args[0].value.starts_with("0x"));
}

#[test]
#[ignore = "needs Docker"]
fn addresses_in_a_label_read_like_the_programs_output() {
    let s = recorded(
        "int first(int *p, int *q, const char *s) { return q ? 0 : *p; }\nint main() {\n    int a = 3;\n    return first(&a, nullptr, \"0xAB\") - 3;\n}\n",
        runner::Lang::Cpp,
    );
    let label = final_label(&s.call_tree().nodes[1]);
    let inside = &label["first(".len()..label.find(')').unwrap()];
    let args: Vec<_> = inside.split(", ").collect();
    assert!(args[0].starts_with("0x") && args[0] == args[0].to_lowercase());
    assert_eq!(args[1], "null");
    assert!(label.ends_with(" → 3"), "{label}");
}

/// A call that threw gave nothing back.
#[test]
#[ignore = "needs Docker"]
fn a_call_that_threw_has_no_result() {
    use engine::analysis::calls::CallResult;
    let s = recorded(
        "int risky(int x) {\n    if (x > 0) throw x;\n    return x;\n}\nint main() {\n    int r = risky(0);\n    try {\n        r = risky(1);\n    } catch (int e) {\n        r = e;\n    }\n    return r - 1;\n}\n",
        runner::Lang::Cpp,
    );
    let calls: Vec<_> = s
        .call_tree()
        .nodes
        .iter()
        .filter(|n| n.func_name == "risky")
        .map(|n| n.result.clone())
        .collect();
    assert_eq!(calls, [CallResult::Value("0".into()), CallResult::Unknown]);
}

/// A template or a lambda is called what the source calls it.
#[test]
#[ignore = "needs Docker"]
fn labels_name_functions_as_written() {
    let s = recorded(
        "#include <vector>\ntemplate <class A, class B> A add(A a, B b) {\n    return a + b;\n}\nint solve(std::vector<int> &v) {\n    auto twice = [&](int x) {\n        return x * v[0];\n    };\n    return twice(4);\n}\nint main() {\n    std::vector<int> v{2};\n    return add<int, long>(1, 2) + solve(v) - 11;\n}\n",
        runner::Lang::Cpp,
    );
    let tree = s.call_tree();
    let labels: Vec<_> = tree.nodes.iter().map(|n| final_label(n)).collect();
    assert_eq!(labels[1], "add(1, 2) → 3");
    assert!(labels[2].starts_with("solve("), "{labels:?}");
    assert_eq!(labels[3], "lambda(4) in solve() → 8");
    assert!(!tree.has_recursion, "a lambda is not its function");
}

/// The label of every call, in order.
fn labels(source: &str) -> Vec<String> {
    let s = recorded(source, runner::Lang::Cpp);
    s.call_tree().nodes.iter().map(|n| final_label(n)).collect()
}

/// What the function does to its parameters is not what it was called with.
#[test]
#[ignore = "needs Docker"]
fn a_label_has_the_arguments_as_they_were_passed() {
    let got = labels(
        r#"#include <cstdio>
struct T { ~T() { puts("d"); } };
enum class Color : unsigned char { Red = 200 };
enum Small : signed char { Low = -3 };
enum Big : unsigned { Top = 4000000000u };
int countdown(int n) {
    while (n > 0)
        n--;
    return n;
}
int gcd(int a, int b) {
    if (b == 0) return a;
    return gcd(b, a % b);
}
int swp(int a, int b) {
    int t = a;
    a = b;
    b = t;
    return a - b;
}
int withdtor(int n) { T t; return n * 2; }
int nested(int n) { return n <= 0 ? 0 : 1 + nested(n - 1); }
Color pass(Color c) { return c; }
Small low(Small c) { return c; }
Big top(Big b) { return b; }
char passc(char c) { return c; }
long long far(long long v) { return v; }
int unset(int n) { return 1; }
int main() {
    int x;
    countdown(3);
    gcd(12, 18);
    swp(1, 2);
    withdtor(3);
    nested(2);
    pass(Color::Red);
    low(Low);
    top(Top);
    passc((char)200);
    far(9223372036854775807LL);
    unset(x);
    return 0;
}
"#,
    );
    let want = [
        "main()",
        "countdown(3) → 0",
        "gcd(12, 18) → 6",
        "gcd(18, 12) → 6",
        "gcd(12, 6) → 6",
        "gcd(6, 0) → 6",
        "swp(1, 2) → 1",
        "withdtor(3) → 6",
        "T::~T()",
        "nested(2) → 2",
        "nested(1) → 1",
        "nested(0) → 0",
        "pass(200) → 200",
        "low(-3) → -3",
        "top(4000000000) → 4000000000",
        // `char` is signed on amd64.
        if got.iter().any(|l| l.contains("-56")) {
            "passc(-56) → -56"
        } else {
            "passc(200) → 200"
        },
        "far(9223372036854775807) → 9223372036854775807",
        "unset(not set yet) → 1",
    ];
    assert!(got[0].starts_with("main()"));
    assert_eq!(got[1..], want[1..]);
}

// ---- Looking calls up by step and by row ----------------------------------

use engine::analysis::calls::{Call, CallTree};
use std::collections::HashMap;

/// A call tree of `n` calls in which nothing is regular, and its step count.
fn irregular(n: usize) -> (CallTree, usize) {
    let mut seed = 0x9e37_79b9_u32;
    let mut random = |m: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed % m
    };
    let mut calls: Vec<Call> = Vec::new();
    let mut live: Vec<usize> = Vec::new();
    let mut step = 0;
    while calls.len() < n {
        if live.len() > 1 && random(5) < 2 {
            // Several can return between two steps.
            for _ in 0..1 + random(3) {
                if live.len() > 1 {
                    calls[live.pop().unwrap()].exit_step = Some(step);
                }
            }
        } else {
            let id = calls.len();
            calls.push(Call {
                parent: live.last().copied(),
                enter_step: step + 1,
                exit_step: None,
                label: format!("f({id})"),
            });
            live.push(id);
        }
        step += 1 + random(3) as usize;
    }
    (CallTree::from_calls(calls), step + 2)
}
/// The rows as they were always found: by walking every unfolded call.
fn walked(t: &CallTree, step: usize, folds: &HashMap<usize, bool>) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut stack: Vec<_> = t.roots.iter().rev().map(|n| (n, 0)).collect();
    while let Some((n, depth)) = stack.pop() {
        out.push((n.id, depth));
        let folded = folds.get(&n.id).copied();
        if !folded.unwrap_or_else(|| n.exit_step.is_some_and(|e| e < step)) {
            stack.extend(n.children.iter().rev().map(|c| (c, depth + 1)));
        }
    }
    out
}

#[test]
fn the_log_finds_the_rows_a_walk_of_every_call_finds() {
    let (t, steps) = irregular(300);
    let mut folds = HashMap::new();
    for round in 0..40 {
        for step in (round % 3..steps).step_by(7) {
            let want = walked(&t, step, &folds);
            let rows = t.log_rows(step, &folds);
            assert_eq!(rows.len(), want.len(), "step {step} {folds:?}");
            for (i, &(id, depth)) in want.iter().enumerate() {
                assert_eq!(rows.get(i), Some((id, depth)), "step {step} row {i}");
                assert_eq!(rows.find(id), Some(i), "step {step} call {id}");
            }
            assert_eq!(rows.get(want.len()), None);
            for n in &t.nodes {
                assert_eq!(t.state(n.id, step), node_state(n, step));
                if !want.iter().any(|r| r.0 == n.id) {
                    assert_eq!(rows.find(n.id), None, "hidden call {}", n.id);
                }
            }
            let current = t
                .nodes
                .iter()
                .find(|n| node_state(n, step) == NodeState::Current);
            assert_eq!(t.current(step), current.map(|n| n.id), "step {step}");
        }
        // Another click on some fold, visible or not.
        let id = round * 7919 % 300;
        let was = folds.get(&id).copied().unwrap_or(round % 2 == 0);
        folds.insert(id, !was);
    }
}

#[test]
fn a_recorded_tree_is_looked_up_like_a_made_one() {
    let s = session();
    let t = s.call_tree();
    for step in 0..s.rows() {
        let want = walked(t, step, &HashMap::new());
        let rows = t.log_rows(step, &HashMap::new());
        let got: Vec<_> = (0..rows.len()).map(|i| rows.get(i).unwrap()).collect();
        assert_eq!(got, want, "step {step}");
        for n in &t.nodes {
            assert_eq!(t.state(n.id, step), node_state(n, step));
        }
    }
}

/// A frame of the log costs the same after a thousand calls and after a
/// million, whatever the user folded, wherever the player is.
#[test]
fn finding_rows_does_not_depend_on_the_number_of_calls() {
    let (t, steps) = irregular(1_000_000);
    let folds: HashMap<_, _> = (0..20).map(|i| (i * 49_999, i % 2 == 0)).collect();
    let start = Instant::now();
    for k in 0..2_000 {
        let step = k * 7919 % steps;
        let rows = t.log_rows(step, &folds);
        assert!(rows.pieces() <= 2 * folds.len() + 1);
        let first = rows.len() / 2;
        for i in first..first + 40 {
            std::hint::black_box(rows.get(i));
        }
        if let Some(current) = t.current(step) {
            std::hint::black_box((rows.find(current), t.state(current, step)));
        }
    }
    // One walk of a million calls takes longer than a millisecond.
    assert!(
        start.elapsed().as_millis() < 500,
        "2000 frames took {:?}",
        start.elapsed()
    );
}

/// The stack of a runaway recursion is no dearer than a shallow one.
#[test]
fn finding_rows_does_not_depend_on_the_depth_of_the_stack() {
    let n = 5_000;
    let calls = (0..n).map(|i: usize| Call {
        parent: i.checked_sub(1),
        enter_step: i,
        exit_step: None,
        label: "down()".into(),
    });
    let t = CallTree::from_calls(calls.collect());
    for step in [0, 1, 17, 2_500, n - 1] {
        let rows = t.log_rows(step, &HashMap::new());
        assert_eq!(rows.len(), n);
        for i in [0, 1, step, n - 1] {
            assert_eq!(rows.get(i), Some((i, i)));
            assert_eq!(rows.find(i), Some(i));
        }
    }
    // Climbing from the innermost call to each row would take seconds.
    let rows = t.log_rows(n - 1, &HashMap::new());
    let start = Instant::now();
    for _ in 0..200 {
        for i in 0..n {
            std::hint::black_box(rows.get(i));
        }
    }
    assert!(start.elapsed().as_millis() < 500, "{:?}", start.elapsed());
}

#[test]
#[ignore = "needs Docker"]
fn c_booleans_read_as_words_too() {
    let s = recorded(
        "#include <stdbool.h>\nbool flip(bool b) { return !b; }\nint main(void) {\n    return flip(true) + flip(false) - 1;\n}\n",
        runner::Lang::C,
    );
    let calls = &s.call_tree().nodes[1..];
    let labels: Vec<_> = calls.iter().map(|n| final_label(n)).collect();
    assert_eq!(labels, ["flip(true) → false", "flip(false) → true"]);
}

/// A longer recording of the same run keeps every call's number, so what
/// the user folded while it recorded stays folded.
#[test]
fn a_growing_recording_keeps_its_calls_and_their_folds() {
    let (whole, steps) = irregular(400);
    let calls = |upto: usize| {
        let began = whole.nodes.iter().take_while(|n| n.enter_step < upto);
        let calls = began.map(|n| Call {
            parent: whole.parent(n.id),
            enter_step: n.enter_step,
            exit_step: n.exit_step.filter(|&e| e + 1 < upto),
            label: n.label.clone(),
        });
        CallTree::from_calls(calls.collect())
    };
    let folds: HashMap<_, _> = (0..400).step_by(9).map(|i| (i, i % 2 == 0)).collect();
    for upto in (steps / 5..=steps).step_by(steps / 5) {
        let part = calls(upto);
        for step in [upto / 3, upto / 2, upto - 1] {
            let rows = part.log_rows(step, &folds);
            let want = walked(&part, step, &folds);
            assert!((0..want.len()).all(|i| rows.get(i) == Some(want[i])));
            assert_eq!(part.current(step), whole.current(step));
            // The same calls, down to the newest.
            let all = whole.log_rows(step, &folds);
            let now = part.current(step).and_then(|c| rows.find(c));
            assert_eq!(now, whole.current(step).and_then(|c| all.find(c)));
        }
    }
}
