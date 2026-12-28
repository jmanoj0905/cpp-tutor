//! The program as a file: opening, saving, examples, the clipboard, and never
//! losing what is not saved.
use cpp_tutor_app::{
    examples::EXAMPLES,
    files::{Answer, Intent},
    run::RunState,
    scene::SceneRecorder,
    state::{AppState, FileRequest},
    views::{editor_pane::Editor, root},
};
use eframe::egui::*;
use layout::scene::Node;
use runner::Lang;
use std::path::PathBuf;

struct App {
    ctx: Context,
    s: AppState,
    e: Editor,
    dir: PathBuf,
    size: Vec2,
    /// What the last frame asked of the window.
    asked: Vec<ViewportCommand>,
}
impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl App {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tutor-files-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ctx = Context::default();
        let mut s = AppState::new(&ctx, true);
        s.env = Some(runner::EnvStatus::Ready);
        let mut app = App {
            ctx,
            s,
            e: Editor::default(),
            dir,
            size: vec2(1440., 900.),
            asked: vec![],
        };
        app.frame(vec![]);
        app
    }
    fn file(&self, name: &str, text: &str) -> PathBuf {
        let path = self.dir.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }
    fn frame(&mut self, events: Vec<Event>) -> Vec<Node> {
        self.input(RawInput {
            events,
            ..Default::default()
        })
    }
    fn input(&mut self, input: RawInput) -> Vec<Node> {
        self.s.scene = SceneRecorder::on();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            ..input
        };
        // Docker's state is not on screen, whatever it is.
        self.s.env = Some(runner::EnvStatus::Ready);
        let out = self.ctx.run(input, |ctx| {
            self.s.closing();
            root::show(ctx, &mut self.s, &mut self.e)
        });
        self.asked = out.viewport_output[&ViewportId::ROOT].commands.clone();
        self.s.scene.take()
    }
    fn close(&mut self) {
        let mut input = RawInput::default();
        let info = input.viewports.get_mut(&ViewportId::ROOT).unwrap();
        info.events.push(ViewportEvent::Close);
        self.input(input);
    }
    fn click(&mut self, id: &str) -> Vec<Node> {
        let nodes = self.frame(vec![]);
        let at = centre(&nodes, id);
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
    fn press(&mut self, key: Key) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }
    }
}
fn find<'a>(nodes: &'a [Node], id: &str) -> Option<&'a Node> {
    nodes.iter().find(|n| n.id == id)
}
fn centre(nodes: &[Node], id: &str) -> Pos2 {
    let r = find(nodes, id).unwrap_or_else(|| panic!("no {id}")).rect;
    pos2(r[0] + r[2] / 2., r[1] + r[3] / 2.)
}

#[test]
fn opening_and_saving_a_file() {
    let mut a = App::new("open");
    assert!(
        !a.s.unsaved(),
        "the program it starts with is nobody's work"
    );
    let path = a.file("two-sum.c", "int main(void) { return 0; }\n");
    a.s.player.toggle_breakpoint(1);
    a.s.open_file(&path);
    assert_eq!((a.s.lang, a.s.file_name().as_str()), (Lang::C, "two-sum.c"));
    assert!(!a.s.unsaved() && a.s.player.breakpoints.is_empty());
    assert_eq!(a.s.settings.recent_files, [path.clone()]);
    // Undo does not lead back to the program before.
    let mut before = a.s.source.clone();
    a.frame(vec![]);
    assert!(
        !a.e.model
            .key(&mut before, cpp_tutor_app::edit::Key::Undo, 1.)
            .changed
    );
    // Save writes it where it is.
    a.s.source.push_str("// more\n");
    assert!(a.s.unsaved());
    a.s.menu("save");
    assert!(!a.s.unsaved() && a.s.file_request.is_none());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), a.s.source);
    // Save As, and a program with no file, ask where.
    a.s.menu("save-as");
    assert_eq!(a.s.file_request.take(), Some(FileRequest::Save));
    // One that cannot be written stays unsaved, and says so.
    a.s.source.push('x');
    let nowhere = a.dir.join("no/such/folder.c");
    assert!(!a.s.save_file(&nowhere));
    assert!(a.s.unsaved() && a.s.path.as_ref() == Some(&path));
    assert!(a.s.error.as_ref().unwrap().contains("Could not save"));
}

#[test]
fn files_that_will_not_open_leave_the_program_alone() {
    let mut a = App::new("bad");
    let source = a.s.source.clone();
    let gone = a.dir.join("gone.cpp");
    a.s.settings.recent_files = vec![gone.clone()];
    a.s.intend(Intent::OpenFile(gone));
    assert!(a.s.error.as_ref().unwrap().contains("not there any more"));
    assert!(a.s.settings.recent_files.is_empty());
    let binary = a.dir.join("a.out");
    std::fs::write(&binary, [0xff, 0xfe, 0x00, 0x80]).unwrap();
    a.s.intend(Intent::OpenFile(binary));
    assert!(a.s.error.as_ref().unwrap().contains("not a text file"));
    assert_eq!((a.s.source.as_str(), &a.s.path), (source.as_str(), &None));
}

#[test]
fn unsaved_changes_are_asked_about_first() {
    let mut a = App::new("ask");
    let mine = a.file("mine.cpp", "int main() {}\n");
    let other = a.file("other.cpp", "int main() { return 1; }\n");
    a.s.open_file(&mine);
    a.s.source.push_str("// new\n");
    let edited = a.s.source.clone();
    for intent in [
        Intent::Open,
        Intent::OpenFile(other.clone()),
        Intent::Example(0),
        Intent::Paste,
        Intent::Quit,
    ] {
        a.s.intend(intent.clone());
        assert_eq!(a.s.ask, Some(intent.clone()));
        let nodes = a.frame(vec![]);
        let title = find(&nodes, "ask.title").unwrap().text.clone().unwrap();
        assert_eq!(title, "Save the changes to mine.cpp?");
        // Nothing else takes keys or the menu meanwhile.
        a.frame(vec![Event::Text("zzz".into())]);
        a.s.menu("open");
        assert_eq!(a.s.ask, Some(intent));
        a.press(Key::Escape);
        assert!(a.s.ask.is_none() && !a.s.quitting && a.s.file_request.is_none());
        assert_eq!(a.s.source, edited, "cancelled: as it was");
    }
    // Save: written first, then on with it.
    a.s.intend(Intent::OpenFile(other.clone()));
    a.click("ask.save");
    assert_eq!(std::fs::read_to_string(&mine).unwrap(), edited);
    assert_eq!(a.s.path.as_ref(), Some(&other));
    // Discard: not written.
    a.s.source.push_str("// thrown away\n");
    a.s.intend(Intent::OpenFile(mine.clone()));
    a.click("ask.discard");
    assert_eq!(a.s.source, edited);
    assert!(!std::fs::read_to_string(&other).unwrap().contains("thrown"));
    // Without a file, where to save comes in between.
    a.s.load_example(&EXAMPLES[0]);
    a.s.source.push(' ');
    a.s.intend(Intent::Quit);
    a.s.answer(Answer::Save);
    assert_eq!(
        a.s.file_request.take(),
        Some(FileRequest::SaveThen(Intent::Quit))
    );
    assert!(!a.s.quitting);
    // Saving that fails does not go on.
    a.s.path = Some(a.dir.join("no/such/file.cpp"));
    a.s.intend(Intent::Quit);
    a.s.answer(Answer::Save);
    assert!(!a.s.quitting && a.s.unsaved());
}

/// Someone else's changes to the file are not lost without a word.
#[test]
fn a_file_changed_elsewhere_is_asked_about() {
    let mut a = App::new("changed");
    let path = a.file("mine.cpp", "int a;\n");
    let on_disk = || std::fs::read_to_string(&path).unwrap();
    a.s.open_file(&path);
    a.s.source = "int mine;\n".into();
    a.file("mine.cpp", "int theirs;\n");
    a.s.menu("save");
    assert_eq!(a.s.ask, Some(Intent::Replace(path.clone(), None)));
    assert_eq!(on_disk(), "int theirs;\n");
    let nodes = a.frame(vec![]);
    let title = find(&nodes, "ask.title").unwrap().text.clone();
    assert_eq!(title.as_deref(), Some("Replace mine.cpp?"));
    // Enter keeps both.
    a.s.answer(Answer::Save);
    assert_eq!(a.s.file_request.take(), Some(FileRequest::Save));
    assert_eq!(on_disk(), "int theirs;\n");
    // On the way out, replacing it goes on to what was wanted.
    a.s.intend(Intent::Quit);
    a.s.answer(Answer::Save);
    assert!(!a.s.quitting);
    a.click("ask.discard");
    assert!(a.s.quitting);
    assert_eq!(on_disk(), "int mine;\n");
    // Once saved it is not foreign, nor is a file that is gone.
    a.s.source.push('x');
    a.s.save();
    assert!(a.s.ask.is_none() && !a.s.unsaved());
    std::fs::remove_file(&path).unwrap();
    a.s.source.push('y');
    a.s.save();
    assert_eq!(on_disk(), a.s.source);
    let left = std::fs::read_dir(&a.dir).unwrap().count();
    assert_eq!(left, 1, "no temporary files");
}

/// A failed run does not hide that a file was not saved.
#[test]
fn the_banner_says_what_went_wrong_last() {
    let mut a = App::new("banner");
    a.s.run = RunState::Failed("Docker died".into());
    a.s.path = Some(a.dir.join("no/such/file.cpp"));
    a.s.source.push(' ');
    a.s.save();
    let shown = |nodes: &[Node], what: &str| {
        let mut texts = nodes.iter().filter_map(|n| n.text.as_deref());
        texts.any(|t| t.contains(what))
    };
    assert!(shown(&a.frame(vec![]), "Could not save"));
}

/// Enter held down since before the question answers nothing.
#[test]
fn a_held_key_is_no_answer() {
    let mut a = App::new("held");
    a.s.source.push(' ');
    // egui tells a repeat by the key being down already.
    let enter = |pressed| Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    a.frame(vec![enter(true)]);
    a.s.intend(Intent::Quit);
    a.frame(vec![enter(true)]);
    assert_eq!(a.s.ask, Some(Intent::Quit));
    a.frame(vec![enter(false)]);
    a.frame(vec![enter(true)]);
    assert!(a.s.ask.is_none());
}

/// What closes the app without asking loses nothing.
#[test]
fn unsaved_work_is_there_at_the_next_start() {
    let dir = App::new("recover");
    let store = dir.dir.join("settings.json");
    let open = || AppState::with_store(&Context::default(), true, Some(store.clone()));
    let mut s = open();
    s.keep_unsaved();
    assert!(!open().unsaved(), "nothing to bring back");
    s.source = "int precious;\n".into();
    s.keep_unsaved();
    let mut s = open();
    assert_eq!(s.source, "int precious;\n");
    assert!(s.unsaved() && s.error.is_some());
    // Thrown away on purpose stays away.
    s.intend(Intent::Quit);
    s.answer(Answer::Discard);
    s.keep_unsaved();
    assert!(!open().unsaved());
}

#[test]
fn closing_the_window_waits_for_an_answer() {
    let mut a = App::new("close");
    a.close();
    assert!(a.asked.is_empty(), "nothing to lose: {:?}", a.asked);
    a.s.source.push(' ');
    a.close();
    assert!(a.asked.contains(&ViewportCommand::CancelClose));
    assert_eq!(a.s.ask, Some(Intent::Quit));
    a.click("ask.cancel");
    assert!(a.s.ask.is_none());
    a.s.menu("quit");
    a.s.answer(Answer::Discard);
    assert!(a.s.quitting);
    a.frame(vec![]);
    assert!(a.asked.contains(&ViewportCommand::Close));
    a.close();
    assert!(!a.asked.contains(&ViewportCommand::CancelClose));
}

#[test]
fn the_start_screen_offers_examples_and_recent_files() {
    let mut a = App::new("start");
    let nodes = a.frame(vec![]);
    let text = |nodes: &[Node], id: &str| find(nodes, id).unwrap().text.clone().unwrap();
    assert_eq!(text(&nodes, "start.open"), "Open file");
    assert_eq!(text(&nodes, "start.paste"), "Paste code");
    assert!(find(&nodes, "start.none").is_some());
    for (i, e) in EXAMPLES.iter().enumerate() {
        assert_eq!(text(&nodes, &format!("start.example[{i}]")), e.name);
        a.click(&format!("start.example[{i}]"));
        assert_eq!(a.s.source, e.source);
        // Not saved work, not a file, and not run, now or ahead of time.
        assert!(!a.s.unsaved() && a.s.path.is_none());
        assert!(matches!(a.s.run, RunState::Idle) && a.s.last_edit.is_none());
    }
    let mine = a.file("mine.c", "int main(void) { return 2; }\n");
    a.s.settings.remember_file(&mine);
    let nodes = a.frame(vec![]);
    assert_eq!(text(&nodes, "start.recent[0]"), "mine.c");
    a.s.source.push(' ');
    a.click("start.recent[0]");
    assert_eq!(a.s.ask, Some(Intent::OpenFile(mine.clone())));
    a.click("ask.discard");
    assert_eq!(a.s.path, Some(mine));
    a.click("start.open");
    // Nobody is here to answer the dialog, so it never opens.
    assert_eq!(a.s.file_request.take(), Some(FileRequest::Open));
}

#[test]
fn everything_on_the_start_screen_fits_a_narrow_window() {
    let mut a = App::new("narrow");
    a.size = vec2(740., 480.);
    let nodes = a.frame(vec![]);
    for n in nodes.iter().filter(|n| n.id.starts_with("start.")) {
        assert!(n.rect[0] + n.rect[2] <= 740., "{} {:?}", n.id, n.rect);
    }
    // The rest is a scroll away.
    let at = centre(&nodes, "start.examples");
    a.frame(vec![Event::PointerMoved(at)]);
    for _ in 0..3 {
        a.frame(vec![Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0., -900.),
            modifiers: Modifiers::NONE,
        }]);
    }
    assert!(find(&a.frame(vec![]), "start.none").is_some());
}

#[test]
fn pasted_code_replaces_the_program_and_is_unsaved() {
    let mut a = App::new("paste");
    a.click("start.paste");
    a.s.intend(Intent::Paste);
    a.frame(vec![]);
    assert!(a.asked.contains(&ViewportCommand::RequestPaste));
    a.frame(vec![Event::Paste("int main() {\r\n}\r\n".into())]);
    assert_eq!(a.s.source, "int main() {\n}\n", "once, not inserted too");
    assert!(a.s.unsaved() && a.s.path.is_none() && a.s.error.is_none());
    // Later pastes are the editor's own.
    a.frame(vec![Event::Paste("x".into())]);
    assert_ne!(a.s.source, "x");
    // An empty clipboard never answers.
    a.s.answer(Answer::Cancel);
    a.s.saved = a.s.source.clone();
    a.s.intend(Intent::Paste);
    std::thread::sleep(std::time::Duration::from_millis(1600));
    a.frame(vec![]);
    assert!(a.s.error.as_ref().unwrap().contains("no text"));
}

/// Every example runs, prints something and ends well, but for the one that
/// is wrong on purpose.
#[test]
#[ignore = "needs Docker"]
fn the_examples_run() {
    for e in EXAMPLES {
        let rec = runner::record_compat(e.source, Lang::Cpp, "").unwrap();
        assert!(
            rec.compile_error.is_none(),
            "{}: {:?}",
            e.name,
            rec.compile_error
        );
        let s = engine::Session::open(&rec).unwrap();
        let last = s.rows() - 1;
        assert!(s.rows() < 150, "{}: {} steps", e.name, s.rows());
        assert!(!s.stdout_at(last).is_empty(), "{}", e.name);
        assert_eq!(s.label(), None, "{}", e.name);
        let wrong = (0..=last)
            .filter_map(|i| s.error_at(i))
            .find_map(engine::ub::diagnose);
        assert_eq!(
            wrong.is_some(),
            e.name == "A memory error",
            "{}: {wrong:?}",
            e.name
        );
    }
}

/// Windows editors end lines in `\r\n`. The program is plain lines here, and
/// the file keeps its own.
#[test]
fn a_file_keeps_its_line_ends() {
    let mut a = App::new("ends");
    for (name, text, plain) in [
        ("dos.cpp", "int a;\r\nint b;\r\n", "int a;\nint b;\n"),
        ("bom.cpp", "\u{feff}int a;\r\n", "int a;\n"),
        ("unix.cpp", "int a;\n", "int a;\n"),
        ("mixed.cpp", "int a;\r\nint b;\n", "int a;\r\nint b;\n"),
        ("none.cpp", "int a;", "int a;"),
    ] {
        let path = a.file(name, text);
        a.s.open_file(&path);
        assert_eq!(a.s.source, plain, "{name}");
        assert!(!a.s.unsaved());
        a.s.save();
        assert_eq!(a.s.ask, None, "{name}: nobody else changed it");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text, "{name}");
    }
    // An edit is written the way the rest of the file is.
    let path = a.file("dos.cpp", "int a;\r\n");
    a.s.open_file(&path);
    a.s.source.push_str("int b;\n");
    a.s.save();
    let saved = std::fs::read_to_string(&path).unwrap();
    assert_eq!(saved, "int a;\r\nint b;\r\n");
    // Changed elsewhere is still noticed.
    std::fs::write(&path, "int c;\r\n").unwrap();
    a.s.source.push(' ');
    a.s.save();
    assert!(matches!(a.s.ask.take(), Some(Intent::Replace(..))));
    // The next program starts plain.
    a.s.load_example(&EXAMPLES[0]);
    let path = a.dir.join("example.cpp");
    assert!(a.s.save_file(&path));
    assert!(!std::fs::read_to_string(&path).unwrap().contains('\r'));
}

/// Windows and Linux have the menus in the window.
#[test]
fn the_window_menus_run_what_the_menu_bar_does() {
    let mut a = App::new("menus");
    a.s.window_menus = false;
    assert!(find(&a.frame(vec![]), "menu.file").is_none());
    a.s.window_menus = true;
    let nodes = a.frame(vec![]);
    assert!(find(&nodes, "menu.file").is_some() && find(&nodes, "menu.list").is_none());
    let nodes = a.click("menu.file");
    for id in ["open", "save", "save-as", "quit"] {
        assert!(find(&nodes, &format!("menu.item.{id}")).is_some(), "{id}");
    }
    let nodes = a.click("menu.item.open");
    assert_eq!(a.s.file_request.take(), Some(FileRequest::Open));
    assert!(find(&nodes, "menu.list").is_none(), "it closes");
    // From one menu to the next with the pointer, and a tick at the language.
    a.click("menu.file");
    let at = centre(&a.frame(vec![]), "menu.language");
    a.frame(vec![Event::PointerMoved(at)]);
    let nodes = a.frame(vec![]);
    assert!(find(&nodes, "menu.item.lang-c").is_some());
    assert!(find(&nodes, "menu.item.open").is_none());
    a.click("menu.item.lang-c");
    assert_eq!(a.s.lang, Lang::C);
    // Esc and a click elsewhere put it away, and do nothing more.
    a.click("menu.view");
    a.press(Key::Escape);
    assert!(find(&a.frame(vec![]), "menu.list").is_none());
    a.click("menu.view");
    let nodes = a.click("start.hint");
    assert!(find(&nodes, "menu.list").is_none());
}

#[test]
fn ctrl_does_what_command_does_on_a_mac() {
    let mut a = App::new("ctrl");
    a.s.window_menus = true;
    let ctrl = Modifiers {
        ctrl: true,
        command: true,
        ..Modifiers::NONE
    };
    let press = |a: &mut App, key, modifiers| {
        for pressed in [true, false] {
            a.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            }]);
        }
    };
    press(&mut a, Key::O, ctrl);
    assert_eq!(a.s.file_request.take(), Some(FileRequest::Open));
    press(&mut a, Key::S, ctrl | Modifiers::SHIFT);
    assert_eq!(a.s.file_request.take(), Some(FileRequest::Save));
    press(&mut a, Key::K, ctrl);
    assert!(a.s.palette.is_some());
    press(&mut a, Key::K, ctrl);
    assert!(a.s.palette.is_none());
    // AltGr is Ctrl and Alt on Windows, and types characters.
    press(&mut a, Key::Q, ctrl | Modifiers::ALT);
    assert!(!a.s.quitting);
    press(&mut a, Key::Q, ctrl);
    assert!(a.s.quitting);
}
