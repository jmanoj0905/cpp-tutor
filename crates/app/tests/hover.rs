//! Hovering the code: the value of what is under the pointer, or nothing.
use cpp_tutor_app::hover::{values, word};
use engine::Session;
use runner::Lang;

struct Program {
    src: String,
    s: Session,
}
impl Program {
    fn new(src: &str) -> Self {
        assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
        let rec = runner::record_compat(src, Lang::Cpp, "").unwrap();
        assert!(rec.compile_error.is_none(), "{:?}", rec.compile_error);
        let s = Session::open(&rec).unwrap();
        Self { src: src.into(), s }
    }
    /// The `n`-th step on the line that holds `mark`.
    fn step(&self, mark: &str, n: usize) -> usize {
        let line = 1 + self.src[..self.src.find(mark).unwrap()]
            .matches('\n')
            .count();
        let steps = (0..self.s.rows()).filter(|&i| self.s.row(i).line == line as i32);
        steps.collect::<Vec<_>>()[n]
    }
    /// What hovering the last name of `code`'s only occurrence says, joined.
    fn hover(&self, step: usize, code: &str) -> String {
        assert_eq!(self.src.matches(code).count(), 1, "{code}");
        let end = self.src.find(code).unwrap() + code.len();
        let part = |c: char| c.is_alphanumeric() || c == '_';
        let at = end - 1 - code.bytes().rev().take_while(|&c| !part(c as char)).count();
        self.at(step, at)
    }
    fn at(&self, step: usize, at: usize) -> String {
        let Some(w) = word(&self.src, at) else {
            return String::new();
        };
        let found = values(Lang::Cpp, &self.src, w.start, &self.s, step);
        let lines = found.iter().map(|(n, v)| format!("{n} = {v}"));
        lines.collect::<Vec<_>>().join(" | ")
    }
}

const POINTERS: &str = r#"#include <vector>
#include <iostream>
#include <memory>
using namespace std;
struct Pt { int a; int b; };
struct Box { Pt pt; int z; };
using Ref = int&;
int twice(int n) {
    int y = n * 2;
    return y;
}
int one(int k) { return k + 1; }
int main() {
    int raw[3] = {4, 5, 6};
    Box box{{1, 2}, 3};
    Pt& pr = box.pt;
    int& ir = box.pt.a;
    int* ip = raw;
    Pt* pp = &box.pt;
    Pt* heap = new Pt{8, 9};
    vector<Pt> pts{{1, 1}, {2, 2}};
    auto& last = pts[1];
    int (&whole)[3] = raw;
    Ref alias = raw[1];
    Pt** dbl = &pp;
    unique_ptr<Pt> up(new Pt{5, 6});
    int base = 10;
    int* q = &base;
    auto byval = [base, q](int m) {
        int t = base + *q;
        return t + m;
    };
    auto byref = [&](int m) {
        int t = base + *q + ip[0];
        return t + m;
    };
    int s = byval(1) + byref(2) + twice(3);
    for (int i = 0; i < 2; i++) s += one(i);
    for (int i = 0; i < 2; i++) {
        s += i;
        int late = i;
        s += late;
    }
    for (auto& [c, d] : pts) s += c + d;
    delete heap;
    cout << s << endl;
    return pr.a + ir + last.a + whole[0] + alias + (*dbl)->a + up->a;
}
"#;
const LOOPS: &str = r#"#include <map>
#include <string>
#include <vector>
#include <queue>
using namespace std;
struct Edge { int to; int w; };
struct Animal { int legs = 4; virtual int feet() { return legs; } };
struct Dog : Animal { int age = 3; int feet() override { return legs + age; } };
int fact(int n) {
    if (n <= 1) return 1;
    int rest = fact(n - 1);
    return n * rest;
}
template <class T> T biggest(const vector<T>& a) {
    T best = a[0];
    for (const T& each : a)
        if (each > best) best = each;
    return best;
}
int g[2][2] = {{1, 2}, {3, 4}};
int sum(int a[], int len) {
    int s = 0;
    for (int i = 0; i < len; i++)
        s += a[i];
    return s;
}
int main() {
    vector<vector<Edge>> adj(2);
    adj[0].push_back({1, 5});
    adj[1].push_back({0, 7});
    int total = 0;
    for (int u = 0; u < 2; ++u) {
        for (const auto& e : adj[u]) {
            total += e.w;
        }
    }
    map<string, int> seen{{"a", 1}, {"b", 2}};
    for (auto& [k, v] : seen) {
        total += v;
    }
    if (auto it = seen.find("b"); it != seen.end()) {
        total += it->second;
    }
    for (auto& row : g) {
        total += row[1];
    }
    vector<int> path(3, 9);
    int* mid = &path[1];
    int j = 1;
    total += path[j + 1] + mid[1] + g[1][0] + sum(g[0], 2);
    Dog rex;
    Animal* pet = &rex;
    total += pet->feet() + fact(3) + biggest(path);
    int* gone = new int(3);
    delete gone;
    pair<int, string> pr{4, "four"};
    total += pr.first;
    { int j = 50;
        total += j;
    }
    total += j;
    int x1 = 1, x2 = 2; int x3 = x1 + x2;
    priority_queue<int> pq;
    pq.push(4);
    switch (j) {
        case 1: { int in = 6; total += in; break; }
        default: break;
    }
    return total > 1000;
}
"#;
const MEMBERS: &str = r#"#include <vector>
#include <string>
#include <map>
#include <array>
#include <deque>
using namespace std;
struct Node { int val; Node* next; };
struct Base { int hidden; };
int total = 3;
class Sol : public Base {
    int count = 0;
public:
    int run(vector<int>& nums, const string& s, Node* head) {
        int x = 1;
        {
            int x = 2;
            count += x;
        }
        static int calls = 0;
        calls++;
        int raw[4] = {1, 2, 3, 4};
        int* p = &raw[1];
        int* h = new int[3]{7, 8, 9};
        map<char, int> seen;
        seen['a'] = 4;
        array<int, 2> arr{5, 6};
        deque<int> dq{1, 2};
        vector<bool> flags(5, true);
        vector<vector<int>> grid(2, vector<int>(2, 7));
        auto [aa, bb] = make_pair(1, 'z');
        auto f = [&](int q) {
            int w = q + x;
            return w;
        };
        int r = f(2);
        char c = s[1];
        vector<int>::iterator it = nums.begin();
        delete[] h;
        return nums[2] + p[1] + head->next->val + r + c + total + *it + aa + bb;
    }
};
int main() {
    vector<int> v{1, 3, 5, 7};
    Node b{2, nullptr}, a{1, &b};
    Sol sol;
    string text = "hello";
    string lng = "hello there this is a long string that is on the heap";
    return sol.run(v, text, &a);
}
"#;

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn names_elements_and_members_have_their_values() {
    let p = Program::new(LOOPS);
    let at = p.step("total += path[j", 0);
    assert_eq!(p.hover(at, "path[j"), "j = 1 | path[j + 1] = 9");
    assert_eq!(
        p.hover(at, "+ g"),
        "g = [[1, 2], [3, 4]] | g[1] = [3, 4] | g[1][0] = 3"
    );
    assert!(p.hover(at, "+ mid").ends_with("\u{2192} 9 | mid[1] = 9"));
    // An array handed over as a pointer.
    let second = p.step("s += a[i]", 1);
    assert_eq!(p.hover(second, "s += a[i"), "i = 1 | a[i] = 2");
    // Each time round, and in each call, its own.
    let e: Vec<_> = (0..2)
        .map(|n| p.hover(p.step("total += e.w", n), "total += e.w"))
        .collect();
    assert_eq!(e, ["e.w = 5", "e.w = 7"]);
    assert_eq!(
        p.hover(p.step("total += row", 1), "total += row"),
        "row = [3, 4] | row[1] = 4"
    );
    let n: Vec<_> = (0..3)
        .map(|n| p.hover(p.step("if (n <= 1)", n), "if (n"))
        .collect();
    assert_eq!(n, ["n = 3", "n = 2", "n = 1"]);
    // A name inside a block hides the one outside, there alone.
    let inner = p.step("total += j;\n    }", 0);
    assert_eq!(p.hover(inner, "{ int j"), "j = 50");
    assert_eq!(p.hover(inner, "    int j"), "");
    let after = p.step("int x1", 0);
    assert_eq!(p.hover(after, "    int j"), "j = 1");
    assert_eq!(p.hover(after, "{ int j"), "");
}

/// The memory of a variable whose declaration has not run yet holds
/// whatever was there before.
#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn nothing_is_said_of_what_does_not_exist_yet_or_any_more() {
    let p = Program::new(LOOPS);
    let early = p.step("int total = 0;", 0);
    for name in [
        "int* mid",
        "    int j",
        "Dog rex",
        "total += pr",
        "map<string, int> seen",
    ] {
        assert_eq!(p.hover(early, name), "", "{name}");
    }
    // A loop's variable, before the first time round.
    let u = p.step("for (int u", 0);
    assert_eq!(p.hover(u, "for (int u"), "");
    assert_eq!(p.hover(p.step("for (int u", 1), "for (int u"), "u = 0");
    assert_eq!(
        p.hover(p.step("for (const auto& e", 0), "for (int u"),
        "u = 0"
    );
    // The compiler ends the map's temporaries on main's last line, long
    // before main is there.
    let line = LOOPS.matches('\n').count() as i32;
    let end = (0..p.s.rows()).find(|&i| p.s.row(i).line == line).unwrap();
    assert!(end < p.step("int* mid", 0));
    assert_eq!(p.hover(end, "total += pr"), "");
    // Returning, main's own objects are gone, its numbers are not.
    let last = p.s.rows() - 1;
    assert_eq!(p.hover(last, "vector<int> path"), "");
    assert_eq!(p.hover(last, "return total"), "total = 130");
    // Freed: an address, and nothing there.
    let freed = p.step("pair<int, string> pr", 0);
    assert!(p.hover(freed - 1, "delete gone").ends_with("\u{2192} 3"));
    assert!(!p.hover(freed, "delete gone").contains('\u{2192}'));
    // Another function's names, and words that are no variable.
    assert_eq!(p.hover(last, "int rest"), "");
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn references_pointers_and_captures_lead_to_the_right_thing() {
    let p = Program::new(POINTERS);
    let at = p.step("cout << s", 0);
    // `box` starts where its first member does.
    assert_eq!(p.hover(at, "Pt& pr"), "pr = {a: 1, b: 2}");
    assert_eq!(p.hover(at, "int& ir"), "ir = 1");
    assert_eq!(p.hover(at, "return pr.a"), "pr.a = 1");
    assert_eq!(p.hover(at, "last.a"), "last.a = 2");
    assert_eq!(p.hover(at, "up->a"), "up->a = 5");
    // A typedef hides that this is a reference from the source alone.
    assert_eq!(p.hover(at, "Ref alias"), "alias = 5");
    for t in ["int t = base + *q;", "int t = base + *q + ip"] {
        let inside = p.step(t, 0) + 1;
        let code = t.trim_end_matches(" + ip").trim_end_matches(';');
        let at = POINTERS.find(t).unwrap() + code.find("base").unwrap();
        assert_eq!(p.at(inside, at), "base = 10", "{t}");
    }
    let by_reference = p.step("int t = base + *q + ip", 0);
    assert!(p
        .hover(by_reference, "+ ip")
        .ends_with("\u{2192} 4 | ip[0] = 4"));
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn members_statics_and_globals_are_found_by_their_bare_names() {
    let p = Program::new(MEMBERS);
    let inside = p.step("count += x", 0);
    assert_eq!(p.hover(inside, "count += x"), "x = 2");
    assert_eq!(p.hover(inside + 1, "count +"), "count = 2");
    let at = p.step("delete[] h", 0);
    assert_eq!(p.hover(at, "head->next->val"), "head->next->val = 2");
    assert_eq!(p.hover(at, "c + total"), "total = 3");
    assert_eq!(p.hover(at, "static int calls"), "calls = 1");
    assert_eq!(
        p.hover(at, "return nums"),
        "nums = [1, 3, 5, 7] | nums[2] = 5"
    );
    assert_eq!(p.hover(at, "auto [aa"), "aa = 1");
    assert_eq!(p.hover(at, "iterator it"), "it = iterator \u{2192} 1");
}

#[test]
fn a_name_is_found_from_anywhere_in_it() {
    let src = "int été_1 = 42;";
    let start = src.find("été").unwrap();
    for (at, _) in "été_1".char_indices() {
        assert_eq!(word(src, start + at), Some(start..start + "été_1".len()));
    }
    for none in ["=", "42", " "] {
        assert_eq!(word(src, src.find(none).unwrap()), None);
    }
}

/// The tip is under the name, says so to a test, and moves nothing.
#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn the_tip_shows_by_the_name_under_the_pointer() {
    use cpp_tutor_app::{
        run::{RunEvent, RunState},
        scene::SceneRecorder,
        state::AppState,
        views::{editor_pane::Editor, root},
    };
    use eframe::egui::*;
    let ctx = Context::default();
    let (mut s, mut e) = (AppState::new(&ctx, true), Editor::default());
    s.source = LOOPS.into();
    let p = Program::new(LOOPS);
    let step = p.step("total += path[j", 0);
    s.run = RunState::Indexing;
    s.dispatch(RunEvent::Indexed(Ok(std::sync::Arc::new(p.s))));
    s.player.goto(step);
    let mut frame = |s: &mut AppState, events| {
        s.scene = SceneRecorder::on();
        s.env = Some(runner::EnvStatus::Ready);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440., 1400.))),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| root::show(ctx, s, &mut e));
        s.scene.take()
    };
    frame(&mut s, vec![]);
    let nodes = frame(&mut s, vec![]);
    let line = nodes.iter().find(|n| n.id == "code.line[50]").unwrap();
    let column = "    total += path[".len() as f32;
    let px = line.font.unwrap().size;
    let at = pos2(
        line.rect[0] + 6. + (column + 0.5) * 0.6 * px,
        line.rect[1] + line.rect[3] / 2.,
    );
    let mut shown = vec![];
    for _ in 0..200 {
        let nodes = frame(&mut s, vec![Event::PointerMoved(at)]);
        shown = nodes
            .into_iter()
            .filter(|n| n.id.starts_with("code.value["))
            .collect();
        if !shown.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let text: Vec<_> = shown.iter().map(|n| n.text.as_deref().unwrap()).collect();
    assert_eq!(text, ["j = 1", "path[j + 1] = 9"]);
    assert!(
        (at.y..at.y + 40.).contains(&shown[0].rect[1]),
        "{at:?} {shown:?}"
    );
    assert_eq!(s.player.index, step);
    let nodes = frame(&mut s, vec![Event::PointerMoved(at + vec2(0.6 * px, 0.))]);
    assert!(!nodes.iter().any(|n| n.id.starts_with("code.value[")));
}

const NAMES: &str = r#"#include <algorithm>
#include <cstdint>
#include <string>
#include <vector>
int tally = 100;
int cnt2 = 4;
int member_x = 77;
int cap = 777;
int deep = 6;
int calls = 50;
int plainly = 9;
namespace NS { int val = 77; int deep = 5; int f() { return deep; } }
enum class Color { red, blue };
struct Other { int plainly = 1; };
struct Base { int tally = 1; int fee() {
        int got = tally;
        return got + 1;
    }
};
struct Sol : Base {
    static int cnt2;
    int member_x;
    int cap = 3;
    Sol() : member_x(0) { member_x = 8; }
    int own() { return tally + cap + plainly; }
    int more() { return cnt2 + 1; }
    int lam() {
        auto f = [this](int q) { return q + cap; };
        return f(1);
    }
};
int Sol::cnt2 = 40;
int counted() {
    static int calls = 0;
    calls++;
    return calls;
}
struct Bits { unsigned a : 3; int b : 5; };
int main() {
    int max = 3, swap = 2, red = 5, val = 6;
    int g = std::max(1, 2) + NS::val + (int)Color::red;
    std::swap(max, swap);
    std::string digits = "33";
    std::vector<int> cnt(128, 0);
    cnt[3] = 555;
    int i = 0;
    cnt[digits[i]]++;
    int8_t i8 = 51;
    uint8_t u8 = 51;
    cnt[i8]++;
    cnt[u8]++;
    cnt[digits[1] - '0']++;
    int n = 0x41424344;
    char* cp = (char*)&n;
    int arr[3] = {1, 2, 3};
    char* ca = (char*)arr;
    float half = 1.0f;
    int* asint = (int*)&half;
    long* wide = (long*)arr;
    int* same = arr;
    g += cp[0] + ca[1] + asint[0] + (wide[1] > 0) + same[1];
    std::string text = "abc";
    const char* c_str = text.c_str();
    g += c_str[1];
    Bits bits{1, -5};
    g += bits.a + bits.b;
    int len = 3;
    int vla[len];
    vla[0] = 1;
    Sol s;
    g += s.fee() + s.own() + s.more() + s.lam() + NS::f() + counted() + plainly;
    return g > max + swap + red + val + vla[0];
}
"#;

/// A name is the variable the program means by it, or nothing.
#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn names_that_mean_something_else_have_no_value() {
    let p = Program::new(NAMES);
    let g = p.step("int g =", 0);
    for code in ["std::max", "+ NS::val", "Color::red", "std::swap"] {
        let step = if code == "std::swap" { g + 1 } else { g };
        assert_eq!(p.hover(step, code), "", "{code}");
    }
    let f = p.step("namespace NS", 0);
    assert_eq!(p.hover(f, "int f() { return deep"), "");
    // Members hide globals, wherever they come from.
    let base = p.step("int got = tally", 0);
    assert_eq!(p.hover(base, "int got = tally"), "tally = 1");
    let own = p.step("int own()", 0);
    assert_eq!(p.hover(own, "return tally + cap"), "cap = 3");
    // Another class's member is not in the way.
    assert_eq!(p.hover(own, "+ cap + plainly"), "plainly = 9");
    for (at, code) in [
        ("int more()", "return cnt2"),
        ("auto f = [this]", "q + cap"),
        ("Sol() :", "{ member_x"),
    ] {
        let said = p.hover(p.step(at, 0), code);
        for global in ["= 4", "= 77", "= 777"] {
            assert!(!said.ends_with(global), "{code}: {said}");
        }
    }
    // A static of this function, not the global.
    assert_eq!(
        p.hover(p.step("return calls;", 0), "return calls"),
        "calls = 1"
    );
}

/// An index is the number the program computes, and a pointer steps by what
/// it points to.
#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn elements_are_the_ones_the_program_reads() {
    let p = Program::new(NAMES);
    let at = p.step("cnt[digits[i]]++", 0);
    let bracket = |code: &str| NAMES.find(code).unwrap();
    let said = |step, code: &str| p.at(step, bracket(code));
    assert_eq!(
        said(at, "digits[i]]++"),
        "digits = \"33\" | digits[i] = '3' | cnt[digits[i]] = 0"
    );
    assert!(said(p.step("cnt[i8]++", 0), "i8]++").ends_with("cnt[i8] = 1"));
    let u = said(p.step("cnt[u8]++", 0), "u8]++");
    assert_eq!(u, "u8 = 51 | cnt[u8] = 2");
    let zero = said(p.step("cnt[digits[1] - '0']++", 0), "digits[1] - '0'");
    assert!(zero.ends_with("cnt[digits[1] - '0'] = 555"), "{zero}");

    let g = p.step("g += cp[0]", 0);
    for (code, wrong) in [
        ("cp[0] +", "cp[0]"),
        ("ca[1] +", "ca[1]"),
        ("asint[0] +", "asint[0]"),
        ("wide[1] >", "wide[1]"),
    ] {
        let said = said(g, code);
        assert!(!said.contains(wrong), "{said}");
    }
    assert!(said(g, "same[1];").ends_with("same[1] = 2"));
    let c = said(p.step("g += c_str", 0), "c_str[1];");
    assert!(c.ends_with("c_str[1] = 'b'"), "{c}");
    let b = p.step("g += bits.a", 0);
    assert_eq!(p.hover(b, "+= bits.a"), "bits.a = 1");
    assert_eq!(p.hover(b, "+ bits.b"), "bits.b = -5");
    // How long it is was not recorded.
    assert_eq!(p.hover(p.step("Sol s;", 0), "int vla"), "");
}

/// An object is gone once its function is on its last line.
#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn a_destroyed_object_has_no_value() {
    let p = Program::new(
        "#include <vector>\nvoid f() {\n    std::vector<int> gone{1, 2};\n    int kept = gone[0];\n    kept++;\n}\nint main() {\n    f();\n}\n",
    );
    assert_eq!(p.hover(p.step("kept++", 0), "int> gone"), "gone = [1, 2]");
    let end = p.step("kept++", 0) + 1;
    assert_eq!(p.hover(end, "int> gone"), "");
    assert_eq!(p.hover(end, "int kept"), "kept = 2");
}
