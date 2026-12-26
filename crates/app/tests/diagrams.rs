//! The call tree, the call log, the graph, the legends and the step numbers
//! they show, over recordings kept with the engine's tests: no Docker.
use cpp_tutor_app::{
    run::{RunEvent, RunState},
    scene::SceneRecorder,
    state::{AppState, View},
    views::{editor_pane::Editor, root},
};
use eframe::egui::{
    pos2, vec2, Context, Event, Modifiers, MouseWheelUnit, PointerButton, Pos2, RawInput, Rect,
    Vec2,
};
use engine::Session;
use layout::scene::Node;
use std::{fs, io::Read, path::Path, sync::Arc, time::Instant};

fn session(name: &str, source: &str) -> Arc<Session> {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("app-diagrams-{}-{n}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let unpack = |ext: &str| {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../engine/tests/data")
            .join(format!("{name}.{ext}.gz"));
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(fs::File::open(path).unwrap())
            .read_to_end(&mut out)
            .unwrap();
        let to = dir.join(format!("run.{ext}"));
        fs::write(&to, out).unwrap();
        to
    };
    let (exe, log) = (unpack("exe"), unpack("tlog"));
    fs::write(dir.join("usercode.cpp"), source).unwrap();
    let s = Session::open(&runner::Recording {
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
    let _ = fs::remove_dir_all(&dir);
    Arc::new(s)
}
fn fib() -> Arc<Session> {
    session(
        "fib",
        include_str!("../../../tests/fixtures/recursion/fib.cpp"),
    )
}

struct App {
    ctx: Context,
    s: AppState,
    e: Editor,
    size: Vec2,
}
impl App {
    fn new(session: Arc<Session>, view: View) -> App {
        let ctx = Context::default();
        let mut s = AppState::new(&ctx, true);
        s.source = session.source().into();
        s.run = RunState::Indexing;
        s.dispatch(RunEvent::Indexed(Ok(session)));
        let mut app = App {
            ctx,
            s,
            e: Editor::default(),
            size: vec2(1440., 900.),
        };
        let t = Instant::now();
        while !app.s.panels.ready {
            app.frame(vec![]);
            assert!(t.elapsed().as_secs() < 60, "analysis never finished");
        }
        app.s.panels.open(view);
        app
    }
    fn frame(&mut self, events: Vec<Event>) -> Vec<Node> {
        self.s.scene = SceneRecorder::on();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), self.size)),
            events,
            ..Default::default()
        };
        let (s, e) = (&mut self.s, &mut self.e);
        let _ = self.ctx.run(input, |ctx| {
            s.poll(ctx);
            root::show(ctx, s, e)
        });
        self.s.scene.take()
    }
    fn settle(&mut self) -> Vec<Node> {
        (0..12).fold(vec![], |_, _| self.frame(vec![]))
    }
    fn at(&mut self, step: usize) -> Vec<Node> {
        self.s.player.goto(step);
        self.settle()
    }
    fn press(&mut self, at: Pos2, pressed: bool) {
        self.frame(vec![Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }
    fn click(&mut self, id: &str) -> Vec<Node> {
        let nodes = self.settle();
        let at = rect(node(&nodes, id)).center();
        self.frame(vec![Event::PointerMoved(at)]);
        self.press(at, true);
        self.press(at, false);
        self.settle()
    }
    #[allow(dead_code)]
    fn wheel(&mut self, id: &str, delta: Vec2) -> Vec<Node> {
        let nodes = self.settle();
        let at = rect(node(&nodes, id)).center();
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta,
            modifiers: Modifiers::NONE,
        }]);
        (0..8).fold(vec![], |_, _| self.settle())
    }
}
fn find<'a>(nodes: &'a [Node], id: &str) -> Option<&'a Node> {
    nodes.iter().find(|n| n.id == id)
}
fn node<'a>(nodes: &'a [Node], id: &str) -> &'a Node {
    find(nodes, id).unwrap_or_else(|| panic!("no {id}"))
}
fn text<'a>(nodes: &'a [Node], id: &str) -> &'a str {
    node(nodes, id).text.as_deref().unwrap()
}
fn rect(n: &Node) -> Rect {
    Rect::from_min_size(pos2(n.rect[0], n.rect[1]), vec2(n.rect[2], n.rect[3]))
}

// ---- One step number ----------------------------------------------------

#[test]
fn the_call_detail_counts_steps_as_the_player_does() {
    let s = fib();
    let call = s.call_tree().nodes[2].clone();
    let mut app = App::new(s, View::CallTree);
    app.at(call.exit_step.unwrap());
    let nodes = app.click("tree.node[2]");
    assert_eq!(
        text(&nodes, "detail.steps"),
        format!(
            "called at step {} · returned at step {}",
            call.enter_step + 1,
            call.exit_step.unwrap() + 1
        )
    );
    let nodes = app.click("detail.row[n].key");
    let shown = text(&nodes, "detail.row[n].expanded");
    let at = engine::analysis::calls::settled_entry_step(app.s.run.session().unwrap(), &call);
    assert!(
        shown.starts_with(&format!("at step {} ", at + 1)),
        "{shown}"
    );
}

#[test]
fn a_memory_error_names_the_players_step() {
    let ctx = Context::default();
    ctx.set_fonts(cpp_tutor_app::theme::fonts());
    let d = cpp_tutor_app::views::ub_pane::diagnose("Invalid read of size 4").unwrap();
    let mut rec = SceneRecorder::on();
    let _ = ctx.run(RawInput::default(), |ctx| {
        eframe::egui::CentralPanel::default().show(ctx, |ui| {
            let r = Rect::from_min_size(pos2(0., 0.), vec2(600., 300.));
            cpp_tutor_app::views::ub_pane::show(ui, r, &d, 3, &mut rec);
        });
    });
    assert_eq!(text(&rec.take(), "ub.step"), "step 4");
}
