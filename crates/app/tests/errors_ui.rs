//! Compile errors on screen: every one of them, where it is, and what to do.
use cpp_tutor_app::{
    run::RunState,
    scene::{css, SceneRecorder},
    state::AppState,
    theme::Theme,
    views::{editor_pane::Editor, root},
};
use eframe::egui::*;
use layout::scene::Node;

const SOURCE: &str = "#include <iostream>\nint main() {\n    int best = INT_MAX;\n    int x = 1\n    undeclared = 2;\n    if (x) {\n        foo();\n    }\n}\n";

struct App(Context, AppState, Editor);
impl App {
    fn new(stderr: &str, source: &str) -> Self {
        let ctx = Context::default();
        let mut s = AppState::new(&ctx, true);
        s.source = source.into();
        let mut app = App(ctx, s, Editor::default());
        app.frame(vec![]);
        let error = runner::parse_compile_error(stderr, runner::Lang::Cpp);
        app.1.run = RunState::CompileError(error.into());
        app
    }
    fn frame(&mut self, events: Vec<Event>) -> Vec<Node> {
        let App(ctx, s, e) = self;
        s.scene = SceneRecorder::on();
        s.env = Some(runner::EnvStatus::Ready);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440., 900.))),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| root::show(ctx, s, e));
        s.scene.take()
    }
    fn click(&mut self, id: &str) -> Vec<Node> {
        let r = get(&self.frame(vec![]), id).rect;
        let at = pos2(r[0] + 30., r[1] + r[3] / 2.);
        self.frame(vec![Event::PointerMoved(at)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.frame(vec![])
    }
}
fn get<'a>(nodes: &'a [Node], id: &str) -> &'a Node {
    nodes
        .iter()
        .find(|n| n.id == id)
        .unwrap_or_else(|| panic!("no {id}"))
}
const STDERR: &str = "usercode.cpp: In function ‘int main()’:
usercode.cpp:3:16: error: ‘INT_MAX’ was not declared in this scope
    3 |     int best = INT_MAX;
      |                ^~~~~~~
usercode.cpp:2:1: note: ‘INT_MAX’ is defined in header ‘<climits>’; did you forget to ‘#include <climits>’?
    1 | #include <iostream>
  +++ |+#include <climits>
    2 | int main() {
usercode.cpp:5:5: error: expected ‘,’ or ‘;’ before ‘undeclared’
usercode.cpp:7:9: error: ‘foo’ was not declared in this scope
";

#[test]
fn every_error_is_listed_and_leads_to_its_line() {
    let mut a = App::new(STDERR, SOURCE);
    let nodes = a.frame(vec![]);
    let text = |id: &str| get(&nodes, id).text.clone().unwrap();
    assert!(text("errors.title").contains("3 errors"));
    assert_eq!(text("errors[0].place"), "3:16");
    assert!(text("errors[0]").contains("INT_MAX"));
    assert_eq!(text("errors[0].hint[0]"), "Hint: add #include <climits>");
    assert_eq!(text("errors[2].place"), "7:9");
    // Every one of the lines is marked, in red and with a cross.
    let wash = Some(css(Theme::error_line()));
    for line in [3, 5, 7] {
        assert_eq!(get(&nodes, &format!("code.line[{line}]")).fill, wash);
    }
    assert_ne!(get(&nodes, "code.line[4]").fill, wash);
    let crosses = nodes.iter().filter(|n| n.id == "code.marker.error");
    assert_eq!(crosses.count(), 3);
    // The rest of the window is still there, under it.
    let panel = get(&nodes, "errors").rect;
    assert_eq!(get(&nodes, "split").rect[1], panel[1] + panel[3]);
    // A click puts the cursor on the very character, even inside a fold.
    a.2.model.folds.toggle_line(&a.1.source, 6);
    a.click("errors[2]");
    assert_eq!(a.2.model.sel.head, SOURCE.find("foo").unwrap());
    assert!(a.2.model.folds.is_empty());
    assert!(a.0.memory(|m| m.has_focus(Id::new("source"))));
    a.click("errors[0].hint[0]");
    assert_eq!(a.2.model.sel.head, SOURCE.find("INT_MAX").unwrap());
}

#[test]
fn the_compilers_own_words_are_one_click_away() {
    let mut a = App::new(STDERR, SOURCE);
    let nodes = a.click("errors.raw");
    let raw = get(&nodes, "errors.output").text.clone().unwrap();
    assert!(raw.contains("+++ |+#include <climits>"), "{raw}");
    assert!(!nodes.iter().any(|n| n.id == "errors[0]"));
    let nodes = a.click("errors.raw");
    assert!(nodes.iter().any(|n| n.id == "errors[0]"));
}

#[test]
fn many_errors_scroll_in_less_than_half_the_window() {
    let many: String = (1..200)
        .map(|i| format!("usercode.cpp:{}:1: error: number {i}\n", 1 + i % 8))
        .collect();
    let mut a = App::new(&many, SOURCE);
    let nodes = a.frame(vec![]);
    assert!(get(&nodes, "errors.title")
        .text
        .as_ref()
        .unwrap()
        .contains("199"));
    let h = get(&nodes, "errors").rect[3];
    assert!(h <= 0.4 * 864. + 1., "{h}");
}

#[test]
fn a_linker_error_has_no_line_but_a_whole_name() {
    let stderr = "/usr/bin/ld: /tmp/cc.o: in function `main':
usercode.cpp:(.text+0x1c): undefined reference to `geo::Shape::area() const'
collect2: error: ld returned 1 exit status
";
    let mut a = App::new(stderr, "int main() {}\n");
    let nodes = a.frame(vec![]);
    let text = get(&nodes, "errors[0]").text.clone().unwrap();
    assert!(text.contains("geo::Shape::area() const"), "{text}");
}

/// The list stays while its errors are being corrected, each error at the
/// line it has moved to.
#[test]
fn the_list_stays_while_the_program_is_corrected() {
    let mut a = App::new(STDERR, SOURCE);
    a.click("errors[0]");
    a.frame(vec![Event::Text(";".into())]);
    let nodes = a.frame(vec![]);
    assert!(matches!(a.1.run, RunState::Idle));
    let text = |nodes: &[Node], id: &str| get(nodes, id).text.clone().unwrap();
    assert_eq!(text(&nodes, "errors.title"), "✖ 3 errors in the last run");
    // Nothing is marked as wrong in code that was not compiled.
    assert!(!nodes.iter().any(|n| n.id == "code.marker.error"));
    // A new line above moves the ones below.
    a.frame(vec![Event::Text("\n".into())]);
    let nodes = a.frame(vec![]);
    let places = [0, 1, 2].map(|i| text(&nodes, &format!("errors[{i}].place")));
    assert_eq!(places, ["4:16", "6:5", "8:9"]);
    a.click("errors[2]");
    let line = a.1.source[..a.2.model.sel.head].matches('\n').count() + 1;
    assert_eq!(line, 8);
}
