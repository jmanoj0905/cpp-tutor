//! The editor through real egui frames: keys reach `edit::Model` before
//! the text widget, and folds, find and completion draw where the site's
//! CodeMirror draws them.
use cpp_tutor_app::{
    edit::Sel,
    keymap::MAC,
    run::RunState,
    scene::SceneRecorder,
    state::AppState,
    views::{editor_pane::Editor, root},
};
use eframe::egui::*;

struct Harness {
    ctx: Context,
    s: AppState,
    editor: Editor,
    time: f64,
}
fn key(key: Key, m: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers: m,
    }
}
const CMD: Modifiers = Modifiers {
    alt: false,
    ctrl: false,
    shift: false,
    mac_cmd: true,
    command: true,
};
const CMD_SHIFT: Modifiers = Modifiers { shift: true, ..CMD };
impl Harness {
    fn new(source: &str) -> Self {
        let ctx = Context::default();
        let mut s = AppState::new(&ctx, true);
        s.source = source.into();
        let mut h = Harness {
            ctx,
            s,
            editor: Editor::default(),
            time: 1.,
        };
        h.frame(vec![]);
        h.frame(vec![]);
        h
    }
    /// One frame, `dt` seconds after the last; key presses are tapped
    /// (pressed, then released).
    fn frame_at(&mut self, dt: f64, events: Vec<Event>) -> Vec<layout::scene::Node> {
        self.time += dt;
        let events = events
            .into_iter()
            .flat_map(|e| {
                let mut up = e.clone();
                match &mut up {
                    Event::Key { pressed, .. } => *pressed = false,
                    Event::PointerButton { .. } => return vec![e],
                    _ => return vec![e],
                }
                vec![e, up]
            })
            .collect();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1280., 800.))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        self.s.scene = SceneRecorder::on();
        let (s, editor) = (&mut self.s, &mut self.editor);
        let _ = self.ctx.run(input, |ctx| root::show(ctx, s, editor));
        self.s.scene.take()
    }
    fn frame(&mut self, events: Vec<Event>) -> Vec<layout::scene::Node> {
        self.frame_at(0.05, events)
    }
    fn cursor(&mut self, at: usize) {
        self.editor.model.select(Sel::cursor(at));
        self.frame(vec![]);
    }
    fn click(&mut self, at: Pos2) -> Vec<layout::scene::Node> {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
        self.frame(vec![])
    }
    fn focused(&self) -> bool {
        self.ctx.memory(|m| m.has_focus(Id::new("source")))
    }
}
fn node<'a>(nodes: &'a [layout::scene::Node], id: &str) -> Option<&'a layout::scene::Node> {
    nodes.iter().find(|n| n.id == id)
}
fn centre(n: &layout::scene::Node) -> Pos2 {
    pos2(n.rect[0] + n.rect[2] / 2., n.rect[1] + n.rect[3] / 2.)
}

#[test]
fn typed_brackets_close_and_enter_indents() {
    let mut h = Harness::new("int main() \n");
    assert!(h.focused());
    h.cursor(11);
    h.frame(vec![Event::Text("{".into())]);
    assert_eq!(h.s.source, "int main() {}\n");
    h.frame(vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(h.s.source, "int main() {\n  \n}\n");
    h.frame(vec![Event::Text("f(".into())]);
    h.frame(vec![Event::Text("x".into())]);
    h.frame(vec![Event::Text(")".into())]);
    // The auto-inserted closer is stepped over, not doubled.
    assert_eq!(h.s.source, "int main() {\n  f(x)\n}\n");
    // Tab indents the line (indentWithTab) and keeps the focus.
    h.frame(vec![key(Key::Tab, Modifiers::NONE)]);
    assert_eq!(h.s.source, "int main() {\n    f(x)\n}\n");
    assert!(h.focused());
    // Escape keeps the focus too (CodeMirror's editor never lets go).
    h.frame(vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(h.focused());
    assert!(matches!(h.s.run, RunState::Idle));
}

#[test]
fn undo_and_redo_go_through_the_editor_history() {
    let mut h = Harness::new("int x;\n");
    h.cursor(6);
    h.frame(vec![Event::Text(" ".into())]);
    h.frame(vec![Event::Text("y".into())]);
    assert_eq!(h.s.source, "int x; y\n");
    h.frame(vec![key(Key::Z, CMD)]);
    assert_eq!(h.s.source, "int x;\n");
    assert_eq!(h.editor.model.sel, Sel::cursor(6));
    h.frame(vec![key(Key::Z, CMD_SHIFT)]);
    assert_eq!(h.s.source, "int x; y\n");
    // Cmd-Y is not redo on macOS, as Ctrl-Y is elsewhere, and the text
    // widget's own undo never runs.
    h.frame(vec![key(Key::Z, CMD)]);
    h.frame(vec![key(Key::Y, CMD)]);
    let after = if MAC { "int x;\n" } else { "int x; y\n" };
    assert_eq!(h.s.source, after);
}

#[test]
fn line_commands_and_comment_toggle() {
    let mut h = Harness::new("a;\nb;\n");
    h.cursor(0);
    h.frame(vec![key(Key::Slash, CMD)]);
    assert_eq!(h.s.source, "// a;\nb;\n");
    h.frame(vec![key(
        Key::ArrowDown,
        Modifiers {
            alt: true,
            ..Modifiers::NONE
        },
    )]);
    assert_eq!(h.s.source, "b;\n// a;\n");
    // Shift-Cmd-K deletes the line in the editor; the palette stays shut.
    h.frame(vec![key(Key::K, CMD_SHIFT)]);
    assert_eq!(h.s.source, "b;\n");
    assert!(h.s.palette.is_none());
}

#[test]
fn completion_opens_after_the_pause_and_enter_accepts() {
    let mut h = Harness::new("int main() {\n  \n}\n");
    h.cursor(15);
    h.frame_at(0.01, vec![Event::Text("p".into())]);
    h.frame_at(0.03, vec![Event::Text("u".into())]);
    // Nothing until typing pauses for 100 ms.
    assert!(h.editor.model.completion.is_none());
    let nodes = h.frame_at(0.15, vec![]);
    let nodes = if node(&nodes, "code.complete").is_some() {
        nodes
    } else {
        h.frame(vec![])
    };
    let tip = node(&nodes, "code.complete").expect("tooltip drawn");
    assert_eq!(tip.rect[2], 252.);
    let first = node(&nodes, "code.complete.row[0]").unwrap();
    // Both prefix matches score alike; then `localeCompare`.
    assert_eq!(first.text.as_deref(), Some("public"));
    assert_eq!(
        node(&nodes, "code.complete.row[1]")
            .unwrap()
            .text
            .as_deref(),
        Some("push_back")
    );
    h.frame(vec![key(Key::ArrowDown, Modifiers::NONE)]);
    h.frame(vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(h.s.source, "int main() {\n  push_back\n}\n");
    assert!(h.editor.model.completion.is_none());
}

#[test]
fn fold_marker_folds_and_the_placeholder_unfolds() {
    let src = "int main() {\n  int a = 1;\n  int b = 2;\n}\nint z;\n";
    let mut h = Harness::new(src);
    let nodes = h.frame(vec![]);
    let marker = node(&nodes, "code.fold[1]").expect("fold marker").clone();
    assert_eq!(marker.text.as_deref(), Some("\u{2304}"));
    let nodes = h.click(centre(&marker));
    assert!(h.editor.model.folds.is_folded(src, 1));
    assert_eq!(h.s.source, src, "folding never edits");
    // The folded lines are gone, the rest moves up, the marker turns.
    assert!(node(&nodes, "code.line[2]").is_none());
    assert!(node(&nodes, "code.line[4]").is_none());
    let z = node(&nodes, "code.line[5]").unwrap();
    let one = node(&nodes, "code.line[1]").unwrap();
    assert_eq!(z.rect[1], one.rect[1] + one.rect[3]);
    assert_eq!(
        node(&nodes, "code.fold[1]").unwrap().text.as_deref(),
        Some("\u{203a}")
    );
    // Clicking the marker again unfolds; so does clicking the `…`.
    let nodes = h.click(centre(&marker));
    assert!(!h.editor.model.folds.is_folded(src, 1));
    assert!(node(&nodes, "code.line[3]").is_some());
    let nodes = h.click(centre(&marker));
    let placeholder = node(&nodes, "code.placeholder[1]")
        .expect("placeholder")
        .clone();
    assert_eq!(placeholder.text.as_deref(), Some("\u{2026}"));
    // `.cm-foldPlaceholder` at 14px: 18.4 wide.
    assert!(
        (placeholder.rect[2] - 18.4).abs() < 0.5,
        "{:?}",
        placeholder.rect
    );
    let nodes = h.click(centre(&placeholder));
    assert!(!h.editor.model.folds.is_folded(src, 1));
    assert!(node(&nodes, "code.placeholder[1]").is_none());
}

#[test]
fn find_bar_counts_matches_and_escape_closes_only_it() {
    let mut h = Harness::new("int a;\nint b;\nfloat c;\n");
    h.frame(vec![key(Key::F, CMD)]);
    assert!(h.editor.find.open);
    h.frame(vec![]);
    assert!(h.ctx.memory(|m| m.has_focus(Id::new("find"))));
    let nodes = h.frame(vec![Event::Text("INT".into())]);
    let nodes = if node(&nodes, "find.count").is_some_and(|n| n.text.as_deref() == Some("1/2")) {
        nodes
    } else {
        h.frame(vec![])
    };
    assert_eq!(
        node(&nodes, "find.count").unwrap().text.as_deref(),
        Some("1/2")
    );
    h.frame(vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(h.editor.find.active, 1);
    // Typing in the find bar never reaches the source.
    assert_eq!(h.s.source, "int a;\nint b;\nfloat c;\n");
    h.frame(vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(!h.editor.find.open);
    h.frame(vec![]);
    assert!(h.focused());
}

#[test]
fn cursor_line_is_tinted_while_editing() {
    use cpp_tutor_app::{scene::css, theme::Theme};
    let mut h = Harness::new("int a;\nint b;\n");
    h.cursor(8);
    let nodes = h.frame(vec![]);
    let tint = Some(css(Theme::active_line()));
    assert_eq!(node(&nodes, "code.line[2]").unwrap().fill, tint);
    assert_eq!(node(&nodes, "code.gutter[2]").unwrap().fill, tint);
    assert_eq!(node(&nodes, "code.line[1]").unwrap().fill, None);
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn trace_mode_locks_the_editor_and_drops_the_cursor_line() {
    use cpp_tutor_app::{run::RunEvent, scene::css, theme::Theme};
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let mut h = Harness::new(include_str!("../../../tests/fixtures/recursion/fib.cpp"));
    h.cursor(3);
    let rec = runner::record_compat(&h.s.source, runner::Lang::Cpp, "").unwrap();
    let session = std::sync::Arc::new(engine::Session::open(&rec).unwrap());
    h.s.run = RunState::Indexing;
    h.s.dispatch(RunEvent::Indexed(Ok(session)));
    h.frame(vec![]);
    assert!(h.s.trace());
    let before = h.s.source.clone();
    let nodes = h.frame(vec![
        Event::Text("x".into()),
        key(Key::Enter, Modifiers::NONE),
        key(Key::Z, CMD),
    ]);
    assert_eq!(h.s.source, before);
    assert!(nodes
        .iter()
        .filter(|n| n.id.starts_with("code.line["))
        .all(|n| n.fill != Some(css(Theme::active_line()))));
    // Back: editable again, the same code, the cursor where it was.
    h.frame(vec![key(Key::E, CMD)]);
    assert!(h.s.editable());
    h.frame(vec![Event::Text("x".into())]);
    assert_eq!(h.s.source, format!("{}x{}", &before[..3], &before[3..]));
}

#[test]
fn cmd_enter_in_the_focused_editor_visualizes() {
    // The site's CodeMirror would take Mod-Enter (`insertBlankLine`) and
    // the window would never see it, against its own help table; the
    // desktop visualizes, as that table promises.
    let mut h = Harness::new("int main() {\n  return 0;\n}\n");
    h.cursor(13);
    assert!(h.focused());
    let before = h.s.source.clone();
    h.frame(vec![key(Key::Enter, CMD)]);
    assert!(h.s.run.busy(), "{}", h.s.run.stage());
    assert_eq!(h.s.source, before);
}

/// Line 300's number, tint and hit box are on line 300's text, whatever the
/// screen's pixels.
#[test]
fn the_text_stays_on_its_lines_far_down() {
    let source: String = (1..=300).map(|i| format!("int v{i};\n")).collect();
    for pixels in [1., 1.5, 2.] {
        let ctx = Context::default();
        ctx.set_pixels_per_point(pixels);
        let mut e = Editor::default();
        for _ in 0..2 {
            let _ = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let galley = e.galley(ui, runner::Lang::Cpp, &source, 14.);
                    for (i, row) in galley.rows.iter().enumerate() {
                        let line = layout::code::line_top(-layout::code::PAD_Y, i as i32 + 1, 14.);
                        assert!(
                            (row.pos.y - line).abs() <= 0.51 / pixels,
                            "{pixels}: row {i}"
                        );
                    }
                    let bottom = 301. * layout::code::line_h(14.);
                    assert!((galley.size().y - bottom).abs() < 1.);
                });
            });
        }
    }
}

const READS: &str = "#include <iostream>\nint main() { int n; std::cin >> n; }\n";

#[test]
fn a_program_that_reads_gets_a_field_for_its_input() {
    let mut h = Harness::new("int main() {}\n");
    assert!(node(&h.frame(vec![]), "stdin").is_none());
    let mut h = Harness::new(READS);
    let nodes = h.frame(vec![]);
    let field = centre(node(&nodes, "stdin.text").unwrap());
    assert!(h.focused(), "typing goes to the program until asked");
    h.click(field);
    h.frame(vec![Event::Text("5 7".into())]);
    h.frame(vec![key(Key::Enter, Modifiers::NONE)]);
    h.frame(vec![Event::Text("9".into())]);
    assert_eq!(h.s.stdin, "5 7\n9");
    assert_eq!(h.s.source, READS);
    assert_eq!(h.s.request().stdin, "5 7\n9");
    // Cmd-Enter runs it from there too.
    assert!(h.s.last_edit.is_some());
}

#[test]
fn another_program_starts_without_input() {
    let mut h = Harness::new(READS);
    h.s.saved = h.s.source.clone();
    h.s.stdin = "1 2".into();
    h.s.intend(cpp_tutor_app::files::Intent::Example(0));
    assert_eq!(h.s.stdin, "");
}

/// A change of theme recolours the code already on screen, at once.
#[test]
fn the_code_takes_the_colours_of_a_new_theme() {
    use cpp_tutor_app::theme::{Palette, DARK, LIGHT};
    let mut h = Harness::new("int main() { return 0; }\n");
    let mut colours = |id: &str| {
        h.s.menu(id);
        h.frame(vec![]);
        let g = h.editor.galley_shown().expect("the code is drawn");
        let sections = &g.job.sections;
        sections.iter().map(|s| s.format.color).collect::<Vec<_>>()
    };
    let has = |c: &[Color32], p: &Palette| c.contains(&p.keyword) && c.contains(&p.ink);
    let dark = colours("theme-dark");
    assert!(has(&dark, &DARK) && !has(&dark, &LIGHT));
    let light = colours("theme-light");
    assert!(has(&light, &LIGHT) && !has(&light, &DARK));
}

/// egui makes its picture of the glyphs anew for another theme. The code is
/// laid out again with it, or it would draw pieces of other letters.
#[test]
fn the_code_keeps_its_letters_in_a_new_theme() {
    let mut h = Harness::new("int main() { return 0; }\n");
    cpp_tutor_app::theme::install(&h.ctx);
    for id in ["theme-light", "theme-dark", "theme-system", "theme-light"] {
        h.s.menu(id);
        for _ in 0..4 {
            h.frame(vec![]);
        }
        let shown = h.editor.galley_shown().unwrap().clone();
        // Laid out now; the width keeps egui from handing out one it has.
        let mut job = (*shown.job).clone();
        job.wrap.max_width = 9999.;
        let fresh = h.ctx.fonts_mut(|f| f.layout_job(job));
        let glyphs = |g: &Galley| -> Vec<_> {
            let rows = g.rows.iter().flat_map(|r| r.glyphs.clone());
            rows.map(|g| (g.chr, g.uv_rect.min, g.uv_rect.max))
                .collect()
        };
        assert_eq!(glyphs(&shown), glyphs(&fresh), "{id}");
    }
}
