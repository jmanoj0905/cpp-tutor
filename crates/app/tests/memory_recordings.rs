//! End-to-end checks against gcc and the recorder, including addresses that
//! coincide (an array and its first element, an object and its first field).
use engine::{
    model::{CellArena, VisualMemory},
    Session,
};
use runner::{CancelToken, Lang, RecordRequest, WarmContainer};
fn record(src: &str) -> Session {
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let warm = WarmContainer::start().unwrap();
    let req = RecordRequest {
        src: src.into(),
        lang: Lang::from_path(std::path::Path::new("main.cpp")),
        stdin: String::new(),
        limits: runner::Limits::raised(),
    };
    let rec = warm.record(&req, &CancelToken::new(), &|_| {}).unwrap();
    assert!(rec.compile_error.is_none(), "{:?}", rec.compile_error);
    Session::open(&rec).unwrap()
}
fn local(m: &VisualMemory, name: &str) -> u32 {
    m.frames
        .last()
        .unwrap()
        .cells
        .indices()
        .map(|j| j as u32)
        .find(|&j| m.cells.get(m.cells.cell(j).name) == name)
        .unwrap_or_else(|| panic!("missing {name}"))
}
fn at(s: &Session, marker: &str) -> VisualMemory {
    let line = s.source().lines().position(|l| l.contains(marker)).unwrap() + 1;
    let i = (0..s.rows())
        .find(|&i| s.row(i).line == line as i32)
        .unwrap();
    shown(s, i)
}
/// The model the memory view draws at step `i`, every frame included.
fn shown(s: &Session, i: usize) -> VisualMemory {
    s.memory_page(i, 0..usize::MAX, &[], &mut CellArena::default())
}
/// The text beside variable `name` of the running function.
fn text(m: &VisualMemory, name: &str) -> String {
    let g = layout::layout_memory(m, 12., 1400., &Default::default());
    let i = local(m, name);
    g.value(g.boxes.iter().find(|b| b.cell == i).unwrap())
        .into()
}
fn check_texts(m: &VisualMemory, expected: &[(&str, &str)]) {
    let actual: Vec<_> = expected.iter().map(|(n, _)| (*n, text(m, n))).collect();
    let actual: Vec<_> = actual.iter().map(|(n, t)| (*n, t.as_str())).collect();
    assert_eq!(actual, expected);
}
#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn heap_array_end_without_a_remaining_base_pointer() {
    let s = record(
        r#"int main(){
    int *p=new int[3]{1,2,3};
    p+=3;
    delete[] (p-3); // CHECK
}"#,
    );
    let m = at(&s, "// CHECK");
    assert_eq!(
        m.cells.cell(local(&m, "p")).pointer,
        engine::model::PointerState::OnePast
    );
}

fn check_arrow(m: &VisualMemory, name: &str, target: u32) {
    let g = layout::layout_memory(m, 12., 714., &Default::default());
    let i = local(m, name);
    let edges = layout::edges(&g, &m.links, Default::default());
    let e = edges
        .iter()
        .find(|e| e.from_cell == i)
        .unwrap_or_else(|| panic!("missing arrow for {name}"));
    assert_eq!(e.to_cell, Some(target), "{name}");
    assert!(g.addresses.iter().any(|&(j, _)| j == target), "{name}");
    let r = g.targets[&target];
    if g.vertical.contains(&target) {
        assert_eq!(e.to.y, r.bottom);
        assert_eq!(e.to.x, (r.left + r.right) * 0.5);
    } else {
        // Arrows from several calls to one place share its side.
        assert!(e.to.y > r.top && e.to.y < r.bottom);
        assert!(e.to.x == r.left || e.to.x == r.right);
    }
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn exact_pointer_targets_and_lifetimes() {
    let s = record(
        r#"#include <vector>
#include <array>
#include <deque>
struct Node { int a,b; Node *next; };
int inspect(std::vector<int>& nums, int&& r) {
    int a[4]={1,2,3,4};
    int *first=a, *inside=a+2, *end=a+4;
    Node n{1,2,nullptr};
    Node *node=&n, **next=&node->next;
    int *f=&n.a, *g=&n.b;
    int *p=&nums[3];
    auto it=nums.begin()+1;
    auto last=nums.end();
    int *dead=new int(7), *nil=nullptr, *unset, *wild=(int*)0xabc;
    delete dead;
    unset = inside; // CHECK
    return *unset;
}
int main(){
    std::vector<int> v{10,20,30,40};
    return inspect(v,42);
}"#,
    );
    let m = at(&s, "// CHECK");
    let c = |name: &str| m.cells.cell(local(&m, name));
    use engine::model::PointerState::*;
    let kids = |i| m.cells.cell(i).children.unwrap().start;
    let a = kids(local(&m, "a"));
    let n = local(&m, "n");
    let v = m.frames[0].cells.start;
    for (name, j) in [
        ("first", a),
        ("inside", a + 2),
        ("node", n),
        ("next", kids(n) + 2),
        ("f", kids(n)),
        ("g", kids(n) + 1),
        ("nums", v),
        ("p", kids(v) + 3),
        ("it", kids(v) + 1),
    ] {
        assert_eq!(c(name).pointer, Target(j), "{name} {:?}", c(name));
        assert_eq!(c(name).target_address, m.cells.cell(j).address);
        check_arrow(&m, name, j);
    }
    assert!(c("nums").is_reference && !c("p").is_reference);
    assert_eq!(m.cells.get(c("nums").pointer_type), "vector<int>&");
    assert_eq!(m.cells.get(c("r").pointer_type), "int&&");
    assert_eq!(c("end").pointer, OnePast);
    assert_eq!(c("last").pointer, OnePast);
    assert_eq!(c("wild").pointer, Unknown);
    assert_eq!(c("nil").pointer, Null);
    assert_eq!(m.cells.get(c("unset").display_value), "<UNINITIALIZED>");
    let Freed { raw } = c("dead").pointer else {
        panic!("missing free")
    };
    let step = s.event_step(raw).unwrap();
    assert!(s.row(step).raw >= raw && s.row(step - 1).raw < raw);
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn indexes_survive_deque_front_offset_and_nested_rows() {
    let s = record(
        r#"#include <deque>
#include <vector>
#include <array>
int main(){
 std::deque<int> d{1,2,3,4};
 d.pop_front();
 d.push_front(9);
 d.push_front(8);
 std::vector<std::array<int,3>> rows{{1,2,3},{4,5,6}};
 int *p=&d[3], *q=&rows[1][2], *z=&rows[0][0];
 return *q; // CHECK
}"#,
    );
    let m = at(&s, "// CHECK");
    let kids = |i| m.cells.cell(i).children.unwrap().start;
    let rows = kids(local(&m, "rows"));
    for (name, parent, index, expected) in [
        ("p", local(&m, "d"), 3, "3"),
        ("q", rows + 1, 2, "6"),
        ("z", rows, 0, "1"),
    ] {
        let j = kids(parent) + index;
        let c = m.cells.cell(j);
        check_arrow(&m, name, j);
        assert_eq!(m.cells.get(c.name), format!("[{index}]"));
        assert_eq!(m.cells.get(c.display_value), expected);
        assert_eq!(
            m.cells.cell(local(&m, name)).pointer,
            engine::model::PointerState::Target(j)
        );
    }
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn deep_stack_decodes_only_a_page_and_the_running_frame() {
    let s = std::sync::Arc::new(record(
        r#"int descend(int n,int &answer) {
    if (!n) return answer;
    return descend(n-1,answer);
}
int main() {
    int value=8;
    return descend(300,value);
}"#,
    ));
    let i = (0..s.rows())
        .max_by_key(|&i| s.row(i).frames.len())
        .unwrap();
    assert!(s.row(i).frames.len() > 250);
    let mut frames = cpp_tutor_app::frames::Frames::default();
    let ctx = eframe::egui::Context::default();
    let (f, _) = frames.show(&ctx, &s, i, 714., 12.).unwrap();
    assert!(
        f.model.frames.len() <= 34,
        "decoded {} frames",
        f.model.frames.len()
    );
    assert_eq!(layout::MemoryLayout::frame_name(&f.model, 0), "main()");
    let answer = local(&f.model, "answer");
    assert_eq!(
        f.geometry.destinations.get(&answer),
        Some(&f.model.frames[0].cells.start)
    );

    assert_eq!(f.geometry.pages[0].1, 1);
    let page = s.memory_page(i, 20..36, &[], &mut CellArena::default());
    assert_eq!(page.frames.len(), 18);
    let full = s.model_at(i, &mut CellArena::default());
    for (fi, frame) in page.frames[1..17].iter().enumerate() {
        let actual = page.cells.cells(frame.cells);
        let expected = full.cells.cells(full.frames[fi + 20].cells);
        assert_eq!(actual.len(), expected.len());
        for (a, b) in actual.iter().zip(expected) {
            assert_eq!(page.cells.get(a.id), full.cells.get(b.id));
            assert_eq!(
                page.cells.get(a.display_value),
                full.cells.get(b.display_value)
            );
        }
    }
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn only_memo_maps_open_as_dp() {
    for (source, name, auto) in [
        (
            include_str!("../../../tests/fixtures/dp/map-memo.cpp"),
            "memo",
            true,
        ),
        (
            include_str!("../../../tests/fixtures/dp/map-counter.cpp"),
            "freq",
            false,
        ),
        (
            r#"#include <unordered_map>
int main(){
    std::unordered_map<int,int> lastSeen;
    int left=0;
    for(int i=0;i<6;i++){
        if (lastSeen.count(i%3)) left=lastSeen[i%3]+1;
        lastSeen[i%3]=i;
    }
    return left;
}"#,
            "lastSeen",
            false,
        ),
    ] {
        let s = record(source);
        let dp = s.dp();
        assert_eq!(dp.candidates.iter().any(|c| c.name == name), auto, "{name}");
        let table = dp.tables.values().find(|t| t.name == name).unwrap();
        assert!(dp.promote(&table.cell_id).unwrap().keyed.is_some());
    }
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn inspecting_a_list_field_retains_the_field_instead_of_a_shape() {
    let s = std::sync::Arc::new(record(
        r#"struct Node { int a; Node *next; };
int main(){
    Node *head=new Node{1,nullptr};
    head->next=new Node{2,nullptr};
    Node **link=&head->next;
    return (*link)->a;
}"#,
    ));
    let i = (0..s.rows()).find(|&i| s.row(i).line == 6).unwrap();
    let mut frames = cpp_tutor_app::frames::Frames::default();
    frames.set_shapes(true);
    let ctx = eframe::egui::Context::default();
    let (f, _) = frames.show(&ctx, &s, i, 714., 12.).unwrap();
    let link = local(&f.model, "link");
    let j = f.geometry.destinations[&link];
    assert_eq!(f.model.cells.get(f.model.cells.cell(j).name), "next");
    assert!(f.geometry.boxes.iter().any(|b| b.cell == j));
    assert!(f.geometry.addresses.iter().any(|(i, _)| *i == j));
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn deep_pointer_reaches_a_local_outside_the_caller_page() {
    let s = record(
        r#"int descend(int n,int *p) {
    int here=n;
    if (n==150) p=&here;
    if (!n) return *p;
    return descend(n-1,p);
}
int main() {
    return descend(300,nullptr);
}"#,
    );
    let i = (0..s.rows())
        .max_by_key(|&i| s.row(i).frames.len())
        .unwrap();
    let top = s.row(i).frames.len() - 1;
    let m = s.memory_page(i, top - 16..top, &[], &mut CellArena::default());
    assert!(m.frames.len() <= 20);
    let p = m.cells.cell(local(&m, "p"));
    let engine::model::PointerState::Target(j) = p.pointer else {
        panic!("unresolved {p:?}")
    };
    assert_eq!(m.cells.get(m.cells.cell(j).name), "here");
    assert_eq!(m.cells.get(m.cells.cell(j).display_value), "150");
    check_arrow(&m, "p", j);
}
#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn nested_vector_type_is_readable_on_both_ends() {
    let s = record(include_str!("../../../tests/fixtures/graph/dijkstra.cpp"));
    let m = at(&s, "int currDist =");
    let r = m.cells.cell(local(&m, "adj"));
    assert_eq!(m.cells.get(r.pointer_type), "vector<vector<int>>&");
    let engine::model::PointerState::Target(j) = r.pointer else {
        panic!("unresolved {r:?}")
    };
    assert_eq!(
        layout::value_text(&m, m.cells.cell(j)).0,
        "vector<vector<int>>, 3 items"
    );
}

/// A text without the addresses in it, which differ between machines.
fn no_address(t: &str) -> String {
    t.split(' ')
        .filter(|w| !w.starts_with("0x"))
        .collect::<Vec<_>>()
        .join(" ")
}
fn check_words(m: &VisualMemory, expected: &[(&str, &str)]) {
    let actual: Vec<_> = expected
        .iter()
        .map(|(n, _)| (*n, no_address(&text(m, n))))
        .collect();
    let actual: Vec<_> = actual.iter().map(|(n, t)| (*n, t.as_str())).collect();
    assert_eq!(actual, expected);
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn references_to_temporaries_never_name_another_variable() {
    let s = record(
        r#"#include <string>
#include <vector>
struct Rec { int key; char name[4]; };
int twice(const int& a, const int& b) {
    return a * b; // CHECK
}
int size(const std::string& s, const std::vector<int>& v, int&& r) {
    return s.size() + v.size() + r; // MORE
}
int main() {
    int x = twice(3, 4);
    int y = size("abc", {7, 8}, 5);
    std::vector<Rec> recs(3);
    std::vector<double> dv{1.5};
    return x + y + recs.size() + dv.size();
}"#,
    );
    check_texts(
        &at(&s, "// CHECK"),
        &[
            ("a", "refers to an unnamed int, 3"),
            ("b", "refers to an unnamed int, 4"),
        ],
    );
    let m = at(&s, "// MORE");
    check_texts(
        &m,
        &[
            ("s", "refers to an unnamed string"),
            ("v", "refers to an unnamed vector<int>"),
            ("r", "refers to an unnamed int, 5"),
        ],
    );
    let v = m.cells.cell(local(&m, "v")).children.unwrap();
    let shown: Vec<_> = m
        .cells
        .cells(v)
        .iter()
        .map(|c| m.cells.get(c.display_value))
        .collect();
    assert_eq!(shown, ["7", "8"]);
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn valid_iterators_and_pointers_are_not_past_the_end() {
    use engine::model::PointerState::*;
    let s = record(
        r#"#include <vector>
#include <array>
#include <memory>
#include <string>
struct Rec { int key; char name[4]; };
struct Two { int a[2]; int b; };
int main() {
    std::vector<Rec> recs(3);
    auto r0 = recs.begin(), r1 = r0 + 1, r2 = r0 + 2, r3 = recs.end();
    std::vector<std::array<int, 2>> rows(2);
    auto w1 = rows.begin() + 1;
    Two s{{1, 2}, 3};
    void* v = &s.b;
    char* c = (char*)&s.b;
    int* past = s.a + 2;
    auto owned = std::make_shared<Rec>();
    std::string text = "hi";
    auto t1 = text.begin() + 1, t2 = text.end();
    const char* literal = "two words";
    int (*f)() = &main;
    int m[2][2] = {{1, 2}, {3, 4}};
    int (*row)[2] = m + 1;
    int* over = m[0] + 2;
    return *past + f == nullptr; // CHECK
}"#
        .replace("*past + f == nullptr", "*past")
        .as_str(),
    );
    let m = at(&s, "// CHECK");
    let kids = |i| m.cells.cell(i).children.unwrap().start;
    let at = |name: &str| m.cells.cell(local(&m, name)).pointer;
    let recs = kids(local(&m, "recs"));
    assert_eq!(
        [at("r0"), at("r1"), at("r2")],
        [Target(recs), Target(recs + 1), Target(recs + 2)]
    );
    assert_eq!(at("w1"), Target(kids(local(&m, "rows")) + 1));
    let b = kids(local(&m, "s")) + 1;
    assert_eq!([at("v"), at("c"), at("past")], [Target(b); 3]);
    assert_eq!(at("t1"), Target(kids(local(&m, "text")) + 1));
    let grid = kids(local(&m, "m"));
    assert_eq!(at("row"), Target(grid + 1));
    assert_eq!(at("over"), Target(kids(grid + 1)));
    assert!(
        !matches!(at("owned"), OnePast | Unknown),
        "{:?}",
        at("owned")
    );
    check_words(
        &m,
        &[
            ("r3", "one past the end of recs in main()"),
            ("t2", "one past the end of text in main()"),
            ("past", "also the end of s.a in main()"),
            ("over", "also the end of m[0] in main()"),
            ("literal", "\"two words\""),
            ("f", "main()"),
        ],
    );
    let ty = |name: &str| {
        m.cells
            .get(m.cells.cell(local(&m, name)).pointer_type)
            .to_owned()
    };
    assert_eq!(ty("row"), "int (*)[2]");
    assert_eq!(ty("literal"), "const char*");
    assert_eq!(ty("f"), "function pointer");
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn node_iterators_point_at_values() {
    use engine::model::PointerState::*;
    let s = record(
        r#"#include <list>
#include <map>
#include <set>
#include <unordered_map>
int main() {
    std::list<int> l{4, 5, 6};
    auto l1 = std::next(l.begin()), l9 = l.end();
    std::map<int, int> m{{5, 10}, {1, 20}};
    auto m5 = m.find(5), m9 = m.find(7);
    std::set<int> s{3, 2};
    auto s3 = s.find(3), s9 = s.end();
    std::unordered_map<int, int> h{{8, 80}};
    auto h8 = h.find(8), h9 = h.end();
    return 0; // CHECK
}"#,
    );
    let m = at(&s, "// CHECK");
    let g = layout::layout_memory(&m, 12., 1400., &Default::default());
    for (name, target) in [
        ("l1", "l[1] in main()"),
        ("m5", "m[5] in main()"),
        ("s3", "3 in s in main()"),
        ("h8", "h[8] in main()"),
    ] {
        let Target(j) = m.cells.cell(local(&m, name)).pointer else {
            panic!("{name}: {:?}", m.cells.cell(local(&m, name)))
        };
        assert_eq!(g.target_name(&m, j), target);
    }
    for name in ["l9", "m9", "s9", "h9"] {
        assert_eq!(text(&m, name), "the end", "{name}");
        assert!(!layout::bad_pointer(m.cells.cell(local(&m, name))));
    }
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn targets_are_named_as_the_program_names_them() {
    let s = record(
        r#"#include <map>
#include <string>
struct Node { int val; Node* next; };
struct Base { int x; };
struct Circle : Base { int r; };
int run(Node* h, int* arr, std::map<int,int>& last, std::map<std::string,int>& cnt, Circle& c) {
    int& e = last[5];
    int& n = cnt["b"];
    int& val = h->val;
    Node*& link = h->next;
    int& mid = arr[1];
    Base& base = c;
    int& x = c.x;
    return e + n + val + mid + x; // CHECK
}
int main() {
    std::map<int,int> last{{5,10},{1,20}};
    std::map<std::string,int> cnt{{"a",1},{"b",2}};
    Circle c{{1}, 2};
    Node* h = new Node{1, nullptr};
    int* arr = new int[3]{1, 2, 3};
    return run(h, arr, last, cnt, c);
}"#,
    );
    let m = at(&s, "// CHECK");
    check_texts(
        &m,
        &[
            ("e", "refers to last[5] in main()"),
            ("n", "refers to cnt[\"b\"] in main()"),
            ("val", "refers to val of a Node on the heap"),
            ("link", "refers to next of a Node on the heap"),
            ("mid", "refers to [1] of an int[3] on the heap"),
            ("base", "refers to c in main()"),
            ("x", "refers to c.x in main()"),
        ],
    );
    let cnt = m.cells.cell(local(&m, "cnt"));
    assert_eq!(m.cells.get(cnt.pointer_type), "map<string, int>&");
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn functions_are_titled_as_written() {
    let s = record(
        r#"#include <algorithm>
namespace { int helper(int q) {
    return q; // HELPER
} }
template <class A, class B> int add(A a, B b) {
    return a + b; // ADD
}
struct Cmp { bool operator()(int a, int b) const {
    return a < b; // CMP
} };
int main() {
    auto f = [&](int&& x, int& y) {
        return x + y; // LAMBDA
    };
    int k = 2;
    return helper(1) + add<int, long>(1, 2L) + Cmp()(1, 2) + f(1, k);
}"#,
    );
    for (marker, title) in [
        ("// HELPER", "helper(q)"),
        ("// ADD", "add(a, b)"),
        ("// CMP", "Cmp::operator()(a, b)"),
        ("// LAMBDA", "lambda(x, y) in main()"),
    ] {
        let m = at(&s, marker);
        assert_eq!(
            layout::MemoryLayout::frame_name(&m, m.frames.len() - 1),
            title
        );
    }
    let m = at(&s, "// LAMBDA");
    let ty = |name: &str| {
        m.cells
            .get(m.cells.cell(local(&m, name)).pointer_type)
            .to_owned()
    };
    assert_eq!((ty("x").as_str(), ty("y").as_str()), ("int&&", "int&"));
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn an_empty_heap_pane_says_why() {
    let s = record(
        r#"#include <vector>
#include <cstdio>
#include <cstdlib>
int main() {
    int x = 1; // NONE
    printf("%d\n", x);
    { std::vector<int> v{1, 2, 3};
      x += v[0]; // INSIDE
    }
    int* p = new int(4);
    delete p;
    x++; // FREED
    int* leak = (int*)malloc(40);
    leak = nullptr;
    return x; // LEAK
}"#,
    );
    let note = |marker: &str| {
        layout::layout_memory(&at(&s, marker), 12., 714., &Default::default()).heap_note
    };
    assert_eq!(note("// NONE"), "Nothing on the heap yet");
    assert_eq!(
        note("// INSIDE"),
        "Heap data is shown inside its containers"
    );
    assert_eq!(note("// FREED"), "Everything on the heap was freed");
    let end = shown(&s, s.rows() - 1);
    let ended = layout::MemoryOptions {
        ended: true,
        ..Default::default()
    };
    assert_eq!(
        layout::layout_memory(&end, 12., 714., &ended).heap_note,
        "1 block was never freed: a memory leak"
    );
    assert_eq!(
        note("// LEAK"),
        "1 block on the heap that nothing here points to"
    );
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn returning_from_deep_recursion_marks_only_what_changed() {
    let s = std::sync::Arc::new(record(
        r#"int g(int n) {
    int a = n, b = n * 2;
    if (n == 0) return 0;
    int c = g(n - 1);
    return a + b + c;
}
int main() { return g(30); }"#,
    ));
    let mut frames = cpp_tutor_app::frames::Frames::default();
    let ctx = eframe::egui::Context::default();
    let mut returns = 0;
    for i in 1..s.rows() {
        if s.row(i).frames.len() >= s.row(i - 1).frames.len() || s.row(i).frames.len() < 20 {
            continue;
        }
        returns += 1;
        let (f, _) = frames.show(&ctx, &s, i, 714., 12.).unwrap();
        for name in ["n", "a", "b"] {
            assert!(
                !f.changes.cells.contains(&local(&f.model, name)),
                "{name} at {i}"
            );
        }
    }
    assert!(returns >= 5);
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn bottom_up_maps_are_dp_whatever_their_name() {
    for name in ["ways", "best", "dpMap", "m_dp"] {
        let s = record(&format!(
            r#"#include <unordered_map>
int main() {{
    std::unordered_map<int,int> {name};
    {name}[0] = 1;
    {name}[1] = 1;
    for (int i = 2; i < 8; i++)
        {name}[i] = {name}[i-1] + {name}[i-2];
    return {name}[7];
}}"#
        ));
        assert!(s.dp().candidates.iter().any(|c| c.name == name), "{name}");
    }
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn a_container_is_not_set_before_its_line_runs() {
    let s = record(
        r#"#include <deque>
#include <functional>
#include <list>
#include <map>
#include <memory>
#include <queue>
#include <stack>
#include <string>
#include <unordered_map>
#include <vector>
struct Bag { std::vector<int> items; int *spare; };
void fill() { volatile long junk[200]; for (int i = 0; i < 200; i++) junk[i] = i; }
int use() {
    int first = 1; // BEFORE
    std::queue<int*> q;
    std::vector<int> v;
    std::string s;
    std::map<int, int> m;
    std::unordered_map<int, int> u;
    std::list<int> l;
    std::stack<int> st;
    std::unique_ptr<int> p;
    std::shared_ptr<int> sp;
    std::function<bool(int, int)> less = [](int a, int b) { return a < b; };
    std::priority_queue<int, std::vector<int>, std::function<bool(int, int)>> h(less);
    Bag bag;
    return first; // AFTER
}
int main() { fill(); return use(); }"#,
    );
    let before = at(&s, "// BEFORE");
    for name in ["q", "v", "s", "m", "u", "l", "st", "p", "sp", "h"] {
        assert_eq!(text(&before, name), "not set yet", "{name}");
    }
    let after = at(&s, "// AFTER");
    for name in ["q", "v", "s", "m", "u", "l", "st", "p", "sp", "h"] {
        assert_ne!(text(&after, name), "not set yet", "{name}");
    }
    check_texts(&after, &[("v", "vector<int>, 0 items")]);
    // An empty member beside a pointer that was never set.
    let bag = after.cells.cell(local(&after, "bag")).children.unwrap();
    let kinds: Vec<_> = after.cells.cells(bag).iter().map(|c| c.kind).collect();
    assert_eq!(kinds[0], engine::model::Kind::Container);
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn numbers_are_exact_whatever_their_width() {
    let s = record(
        r#"#include <climits>
enum class Small : unsigned char { A = 1, B = 200 };
struct Flags { unsigned lo : 3; int neg : 5; unsigned hi : 20; };
int main() {
    unsigned long long big = ULLONG_MAX;
    long long low = LLONG_MIN;
    long long odd = 9007199254740993LL;
    Small e = Small::B;
    Flags f{5, -7, 70000};
    return f.lo == 5 && e == Small::B && big && low && odd ? 0 : 1; // CHECK
}"#,
    );
    let m = at(&s, "// CHECK");
    check_texts(
        &m,
        &[
            ("big", "18446744073709551615"),
            ("low", "-9223372036854775808"),
            ("odd", "9007199254740993"),
        ],
    );
    check_texts(&m, &[("e", "200")]);
    let bits = m.cells.cell(local(&m, "f")).children.unwrap();
    let bits = m.cells.cells(bits).iter();
    let bits: Vec<_> = bits.map(|c| m.cells.get(c.display_value)).collect();
    assert_eq!(bits, ["5", "-7", "70000"]);
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn a_bitset_is_indexed_as_the_program_indexes_it() {
    let s = record(
        r#"#include <bitset>
#include <list>
#include <set>
int main() {
    std::bitset<8> bs(5);
    std::bitset<100> wide;
    wide[63] = wide[64] = wide[99] = 1;
    std::list<int> l{7};
    std::multiset<int> ms{7, 7};
    std::list<int> none;
    return bs[2] ? 0 : 1; // CHECK
}"#,
    );
    let m = at(&s, "// CHECK");
    let set = |name: &str| -> Vec<String> {
        let r = m.cells.cell(local(&m, name)).children.unwrap();
        let on = m.cells.cells(r).iter();
        on.filter(|c| m.cells.get(c.display_value) == "1")
            .map(|c| m.cells.get(c.name).to_string())
            .collect()
    };
    assert_eq!(set("bs"), ["[0]", "[2]"]);
    assert_eq!(set("wide"), ["[63]", "[64]", "[99]"]);
    check_texts(
        &m,
        &[
            // As the program prints it.
            ("bs", "00000101"),
            ("l", "list<int>, 1 item"),
            ("ms", "multiset<int>, 2 items"),
            ("none", "list<int>, 0 items"),
        ],
    );
    let g = layout::layout_memory(&m, 12., 1400., &Default::default());
    let bs = local(&m, "bs");
    let b = g.boxes.iter().find(|b| b.cell == bs).unwrap();
    assert_eq!(b.children.unwrap().1, layout::ChildrenKind::Grid);
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn a_destroyed_container_says_so() {
    let s = record(
        r#"#include <deque>
#include <list>
#include <map>
#include <memory>
#include <queue>
#include <stack>
#include <string>
#include <unordered_map>
#include <vector>
int main() {
    std::queue<int> q;
    std::stack<int> st;
    std::deque<int> d{1};
    std::vector<int> v{1};
    std::list<int> l{1};
    std::map<int, int> m{{1, 2}};
    std::unordered_map<int, int> u{{1, 2}};
    std::string s(40, 'x');
    std::vector<int> empty;
    std::vector<int> moved{1, 2};
    std::vector<int> into = std::move(moved);
    v.push_back(2);
    q.push(1); // LIVE
}"#,
    );
    let names = ["q", "st", "d", "v", "l", "m", "u", "s", "into"];
    let live = at(&s, "// LIVE");
    for name in names {
        assert_ne!(text(&live, name), "destroyed", "{name}");
    }
    check_texts(&live, &[("moved", "vector<int>, 0 items")]);
    let end = shown(&s, s.rows() - 1);
    for name in names {
        assert_eq!(text(&end, name), "destroyed", "{name}");
    }
    check_texts(&end, &[("empty", "vector<int>, 0 items")]);
}
