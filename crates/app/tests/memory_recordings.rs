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
    s.model_at(i, &mut CellArena::default())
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
        assert_eq!(e.to.y, (r.top + r.bottom) * 0.5);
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
    let page = s.memory_page(i, 20..36, &mut CellArena::default());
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
    let m = s.memory_page(i, top - 16..top, &mut CellArena::default());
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
