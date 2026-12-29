//! The call tree, the call log, the graph, the legends and the step numbers
//! they show, over recordings kept with the engine's tests: no Docker.
use cpp_tutor_app::{
    run::{RunEvent, RunState},
    scene::SceneRecorder,
    state::{AppState, TreeMode, View},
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
            // Without Docker a banner appears whenever its check is done, and
            // moves what a test is about to click.
            s.env = Some(runner::EnvStatus::Ready);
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

// ---- Call log -------------------------------------------------------------

use cpp_tutor_app::views::{call_log, call_tree};
use engine::analysis::calls::{Call, CallTree};

/// `main` calling `work` over and over, each calling `leaf` twice, and the
/// step count: six steps a round.
fn long_run(rounds: usize) -> (CallTree, usize) {
    let call = |parent, enter, exit, label: String| Call {
        parent,
        enter_step: enter,
        exit_step: exit,
        label,
    };
    let mut calls = vec![call(None, 0, None, "main()".into())];
    for r in 0..rounds {
        let (id, at) = (calls.len(), 1 + r * 6);
        calls.push(call(Some(0), at, Some(at + 4), format!("work({r})")));
        for k in 0..2 {
            let e = at + 1 + 2 * k;
            calls.push(call(Some(id), e, Some(e), format!("leaf({k})")));
        }
    }
    (CallTree::from_calls(calls), 1 + rounds * 6)
}
/// The log, or the tree, alone in a window.
struct Log {
    ctx: Context,
    state: call_tree::State,
    tree: bool,
}
impl Log {
    fn new() -> Log {
        let ctx = Context::default();
        ctx.set_fonts(cpp_tutor_app::theme::fonts());
        Log {
            ctx,
            state: Default::default(),
            tree: false,
        }
    }
    fn frame(&mut self, t: &CallTree, step: usize, events: Vec<Event>, record: bool) -> Vec<Node> {
        let mut rec = if record {
            SceneRecorder::on()
        } else {
            SceneRecorder::off()
        };
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(700., 700.))),
            events,
            ..Default::default()
        };
        let _ = self.ctx.run(input, |ctx| {
            eframe::egui::CentralPanel::default().show(ctx, |ui| {
                if self.tree {
                    call_tree::canvas(ui, t, step, &mut self.state, &mut rec)
                } else {
                    call_log::show(ui, t, step, &mut self.state, &mut rec)
                }
            });
        });
        rec.take()
    }
    fn settle(&mut self, t: &CallTree, step: usize) -> Vec<Node> {
        // Scrolling to a row takes a moment.
        (0..40).fold(vec![], |_, _| self.frame(t, step, vec![], true))
    }
    fn click(&mut self, t: &CallTree, step: usize, id: &str) -> Vec<Node> {
        let at = rect(node(&self.settle(t, step), id)).center();
        self.frame(t, step, vec![Event::PointerMoved(at)], true);
        for pressed in [true, false] {
            let press = Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.frame(t, step, vec![press], true);
        }
        self.settle(t, step)
    }
}

#[test]
fn the_log_follows_the_current_call_and_keeps_the_users_folds() {
    let (t, _) = long_run(2_000);
    let mut log = Log::new();
    // Inside the first leaf of round 1000.
    let (work, step) = (1 + 1000 * 3, 2 + 1000 * 6);
    let nodes = log.settle(&t, step);
    let row = node(&nodes, &format!("log.node[{}]", work + 1));
    assert!(row.fill.is_some(), "the current call is marked");
    assert!(row.rect[1] > 0. && row.rect[1] + row.rect[3] < 700.);
    // The rounds before it folded themselves; the user opens one.
    let earlier = work - 6;
    let leaf = format!("log.node[{}]", earlier + 1);
    assert!(find(&nodes, &leaf).is_none());
    assert_eq!(
        text(&nodes, &format!("log.node[{earlier}].count")),
        "(2 calls inside)"
    );
    let nodes = log.click(&t, step, &format!("log.node[{earlier}].fold"));
    assert!(find(&nodes, &leaf).is_some());
    // It stays open while stepping on, and the log keeps following.
    let nodes = log.settle(&t, step + 1);
    assert!(find(&nodes, &leaf).is_some());
    let nodes = log.settle(&t, step + 6 * 500);
    assert!(find(&nodes, &format!("log.node[{}]", work + 1500 + 1)).is_some());
    // …also when a longer recording of the run takes its place.
    let (longer, _) = long_run(3_000);
    log.settle(&longer, step - 6 * 100);
    let nodes = log.settle(&longer, step);
    assert!(find(&nodes, &leaf).is_some());
    // A fold of a call still running hides what it is in.
    let nodes = log.click(&longer, step, &format!("log.node[{work}].fold"));
    assert!(find(&nodes, &format!("log.node[{}]", work + 1)).is_none());
    let nodes = log.settle(&longer, step + 1);
    assert!(find(&nodes, &format!("log.node[{}]", work + 1)).is_none());
}

#[test]
fn a_frame_of_the_log_does_not_depend_on_the_number_of_calls() {
    let (t, steps) = long_run(400_000);
    let mut log = Log::new();
    log.frame(&t, 0, vec![], false);
    for id in (1..1_200_000).step_by(90_000) {
        log.state.collapsed.insert(id, id % 2 == 0);
    }
    let start = Instant::now();
    for k in 0..200 {
        log.frame(&t, k * 7919 * 101 % steps, vec![], false);
    }
    // Walking 1.2 million calls 200 times takes several seconds.
    let took = start.elapsed();
    assert!(took.as_millis() < 1_000, "200 frames took {took:?}");
}

/// `true` and `false` for bool, nothing for void, `?` for a value the
/// recording does not have: the tree, the log and the detail agree.
#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn results_read_the_same_in_the_tree_the_log_and_the_detail() {
    let src = include_str!("data/results.cpp");
    let rec = runner::record_compat(src, runner::Lang::Cpp, "").unwrap();
    let s = Arc::new(Session::open(&rec).unwrap());
    let tree = s.call_tree();
    let find_call = |name: &str| {
        let n = tree.nodes.iter().find(|n| n.func_name == name).unwrap();
        n.id
    };
    let (even, add) = (find_call("is_even"), find_call("add"));
    let (average, biggest) = (find_call("average"), find_call("biggest"));
    let last = s.rows() - 1;
    let mut app = App::new(s.clone(), View::CallTree);
    // Room for every call of the tree.
    app.size.x = 2_800.;
    for (mode, id) in [(TreeMode::Tree, "tree"), (TreeMode::Log, "log")] {
        app.s.panels.tree_mode = mode;
        let nodes = app.at(last);
        let label = |n: usize| text(&nodes, &format!("{id}.node[{n}].label")).to_owned();
        assert_eq!(label(even), "is_even(3) → false");
        assert_eq!(label(add), "add(3, false)");
        assert_eq!(label(average), "average(24, 3) → ?");
        assert!(label(biggest).contains(") → 0x"), "{}", label(biggest));
    }
    for (call, want) in [(even, "false"), (add, "nothing"), (average, "?")] {
        app.s.panels.calls.select(call);
        let nodes = app.settle();
        assert_eq!(text(&nodes, "detail.row[returns].value"), want);
    }
    app.s.panels.calls.select(biggest);
    let nodes = app.settle();
    let shown = text(&nodes, "detail.row[v].value");
    assert!(
        shown.starts_with("0x") && shown == shown.to_lowercase(),
        "{shown}"
    );
}

// ---- Call tree ------------------------------------------------------------

/// The boxes of the tree, without what is written in them.
fn boxes(nodes: &[Node]) -> Vec<&Node> {
    let all = nodes.iter().filter(|n| n.id.starts_with("tree.node["));
    all.filter(|n| n.id.ends_with(']')).collect()
}

#[test]
fn the_call_tree_opens_whole_and_fit_brings_it_back() {
    let s = fib();
    let mut app = App::new(s.clone(), View::CallTree);
    let whole = |nodes: &[Node]| {
        let canvas = rect(node(nodes, "tree.canvas"));
        let all = boxes(nodes);
        all.len() == s.call_tree().nodes.len() && all.iter().all(|n| canvas.contains_rect(rect(n)))
    };
    let nodes = app.at(0);
    assert!(whole(&nodes));
    let zoom = app.s.panels.calls.camera.zoom;
    assert!((0.75..=1.).contains(&zoom), "{zoom}");
    // It stays whole when the pane changes and while stepping.
    app.size = vec2(1300., 700.);
    assert!(whole(&app.at(40)));
    // What the user did is kept, whatever happens to the pane.
    app.click("tree.zoom.in");
    let mine = app.s.panels.calls.camera.zoom;
    app.size = vec2(1440., 900.);
    app.at(41);
    assert_eq!(app.s.panels.calls.camera.zoom, mine);
    assert!(!whole(&app.click("tree.zoom.in")));
    let nodes = app.click("tree.zoom.fit");
    assert_eq!(text(&nodes, "tree.zoom.fit"), "Fit");
    assert!(whole(&nodes));
    assert_eq!(app.s.player.index, 41, "a click never moves the step");
}

#[test]
fn a_tree_too_big_to_read_opens_on_the_current_call() {
    let (t, _) = long_run(2_000);
    let mut view = Log::new();
    view.tree = true;
    let (leaf, step) = (2 + 1000 * 3, 2 + 1000 * 6);
    let shown = |nodes: &[Node], id: usize| {
        let canvas = rect(node(nodes, "tree.canvas"));
        find(nodes, &format!("tree.node[{id}]")).is_some_and(|n| canvas.contains_rect(rect(n)))
    };
    let nodes = view.settle(&t, step);
    assert!(shown(&nodes, leaf));
    assert_eq!(view.state.camera.zoom, layout::tree::READABLE_ZOOM);
    // Its caller is joined to it.
    assert!(find(&nodes, &format!("tree.edge[{leaf}]")).is_some());
    // Zoomed out as far as it goes, what is written can still be read.
    for _ in 0..12 {
        let nodes = view.click(&t, step, "tree.zoom.out");
        for n in nodes.iter().filter(|n| n.id.ends_with("].label")) {
            assert!(n.font.as_ref().unwrap().size >= 9., "{n:?}");
            let id = n.id.trim_end_matches(".label");
            assert!(rect(node(&nodes, id)).contains_rect(rect(n)), "{n:?}");
        }
    }
    assert!(view.state.camera.zoom < 0.25);
    // Fit cannot show all of it: back to the current call.
    let nodes = view.click(&t, step, "tree.zoom.fit");
    assert!(shown(&nodes, leaf));
    assert_eq!(view.state.camera.zoom, layout::tree::READABLE_ZOOM);
    // Stepping keeps the current call in view.
    let nodes = view.settle(&t, step + 6 * 40);
    assert!(shown(&nodes, leaf + 40 * 3));
}

#[test]
fn a_frame_of_the_tree_does_not_depend_on_the_number_of_calls() {
    let (t, steps) = long_run(100_000);
    let mut view = Log::new();
    view.tree = true;
    // Where the calls go is worked out once.
    view.frame(&t, 0, vec![], false);
    let start = Instant::now();
    for k in 0..200 {
        view.frame(&t, k * 7919 * 101 % steps, vec![], false);
    }
    // Looking at 300,000 calls 200 times takes several times as long.
    let took = start.elapsed();
    assert!(took.as_millis() < 300, "200 frames took {took:?}");
}

// ---- Graph ----------------------------------------------------------------

fn dag() -> Arc<Session> {
    session(
        "shortestPathDAG",
        include_str!("../../../tests/fixtures/graph/shortestPathDAG.cpp"),
    )
}
/// The last step whose graph shows distances.
fn dag_step(s: &Session) -> usize {
    let has = |i: &usize| {
        engine::analysis::graph::graph_at(s, *i)
            .is_some_and(|g| g.dist.len() == 6 && g.edges.len() == 7)
    };
    (0..s.rows()).rev().find(has).unwrap()
}

#[test]
fn graph_weights_and_distances_are_named_and_kept_apart() {
    let s = dag();
    let step = dag_step(&s);
    let mut app = App::new(s.clone(), View::Graph);
    let nodes = app.at(step);
    assert_eq!(text(&nodes, "graph.node[0].dist"), "dist 0");
    let circles: Vec<_> = (0..6)
        .map(|i| rect(node(&nodes, &format!("graph.node[{i}]"))))
        .collect();
    let notes: Vec<_> = nodes
        .iter()
        .filter(|n| {
            n.id.starts_with("graph.node[") && (n.id.ends_with(".dist") || n.id.ends_with(".order"))
        })
        .map(rect)
        .collect();
    assert!(notes.len() >= 6);
    let weights: Vec<_> = (0..7)
        .map(|i| rect(node(&nodes, &format!("graph.edge[{i}].weight"))))
        .collect();
    let apart = |a: &Rect, b: &Rect| !a.shrink(0.5).intersects(b.shrink(0.5));
    for (i, w) in weights.iter().enumerate() {
        assert!(circles.iter().all(|c| apart(w, c)), "weight {i}");
        assert!(notes.iter().all(|c| apart(w, c)), "weight {i}");
        assert!(weights[i + 1..].iter().all(|c| apart(w, c)), "weight {i}");
    }
    for (i, n) in notes.iter().enumerate() {
        assert!(circles.iter().all(|c| apart(n, c)), "note {i}");
        assert!(notes[i + 1..].iter().all(|c| apart(n, c)), "note {i}");
    }
    // A click inspects; it never moves the step.
    app.click("graph.node[2]");
    assert_eq!(app.s.player.index, step);
}

// ---- Legend ---------------------------------------------------------------

use cpp_tutor_app::{theme::Theme, views::legend};

/// What the open legend says, line by line.
fn legend_lines(nodes: &[Node]) -> Vec<String> {
    (0..)
        .map_while(|i| find(nodes, &format!("legend.row[{i}].text")))
        .map(|n| n.text.clone().unwrap())
        .collect()
}

#[test]
fn every_view_opens_its_own_legend() {
    let s = dag();
    let step = dag_step(&s);
    let mut app = App::new(s, View::Memory);
    let nodes = app.at(step);
    assert_eq!(text(&nodes, "tabs.legend"), "Legend");
    assert!(find(&nodes, "legend").is_none());
    app.click("tabs.legend");
    let mut seen: Vec<Vec<String>> = Vec::new();
    for (view, mode) in [
        (View::Memory, TreeMode::Tree),
        (View::CallTree, TreeMode::Tree),
        (View::CallTree, TreeMode::Log),
        (View::Graph, TreeMode::Tree),
    ] {
        app.s.panels.open(view);
        app.s.panels.tree_mode = mode;
        let nodes = app.settle();
        let lines = legend_lines(&nodes);
        let table = legend::table(view, mode);
        assert_eq!(lines, table.iter().map(|e| e.text).collect::<Vec<_>>());
        assert!(!seen.contains(&lines));
        seen.push(lines);
        let (all, tabs) = (rect(node(&nodes, "legend")), rect(node(&nodes, "tabs")));
        assert!(all.top() >= tabs.bottom() && all.bottom() <= app.size.y);
        assert!(all.left() >= tabs.left() && all.right() <= tabs.right());
        for n in nodes.iter().filter(|n| n.id.starts_with("legend.")) {
            assert!(all.contains_rect(rect(n)), "{n:?}");
        }
        for i in 0..table.len() {
            let part = |p: &str| rect(node(&nodes, &format!("legend.row[{i}].{p}")));
            assert!(
                part("swatch").right() + 8. <= part("text").left(),
                "row {i}"
            );
        }
        // The buttons of the view stay in reach.
        for id in ["tree.zoom", "tabs.mode", "graph.view"] {
            assert!(find(&nodes, id).is_none_or(|n| !all.intersects(rect(n))));
        }
    }
    let nodes = app.click("legend.close");
    assert!(find(&nodes, "legend").is_none());
    app.click("tabs.legend");
    let nodes = app.click("tabs.legend");
    assert!(find(&nodes, "legend").is_none());
    assert_eq!(app.s.player.index, step);
}

/// What is under the legend does not take its clicks.
#[test]
fn a_click_on_the_legend_stays_on_the_legend() {
    let s = fib();
    let mut app = App::new(s, View::CallTree);
    app.at(40);
    app.click("tabs.legend");
    app.s.panels.tree_mode = TreeMode::Log;
    app.click("legend.row[1].text");
    assert_eq!(app.s.panels.calls.selected, None);
}

/// The legend shows what the view draws: the same fill, line and opacity.
#[test]
fn the_legend_looks_like_the_view() {
    let s = fib();
    let mut app = App::new(s.clone(), View::CallTree);
    let tree = s.call_tree();
    use engine::analysis::calls::NodeState::*;
    let holds = |step, want| (0..tree.nodes.len()).find(|&i| tree.state(i, step) == want);
    let step = (0..s.rows())
        .find(|&i| {
            [OnStack, Returned, Future]
                .iter()
                .all(|w| holds(i, *w).is_some())
        })
        .unwrap();
    app.at(step);
    let nodes = app.click("tabs.legend");
    let look = |id: &str| {
        let n = node(&nodes, id);
        (n.fill.clone(), n.border.clone(), n.opacity)
    };
    let row = |text: &str| {
        let lines = legend_lines(&nodes);
        let i = lines.iter().position(|l| l.starts_with(text));
        format!(
            "legend.row[{}].swatch",
            i.unwrap_or_else(|| panic!("no {text}: {lines:?}"))
        )
    };
    let call = |want| format!("tree.node[{}]", holds(step, want).unwrap());
    for (state, text) in [
        (Current, "running now"),
        (OnStack, "waiting"),
        (Returned, "returned"),
        (Future, "not called yet"),
    ] {
        assert_eq!(look(&call(state)), look(&row(text)), "{text}");
    }
}

#[test]
fn the_memory_legend_tells_every_state_of_a_pointer() {
    let all: Vec<_> = legend::table(View::Memory, TreeMode::Tree)
        .iter()
        .map(|e| e.text)
        .collect();
    for state in [
        "null",
        "freed",
        "not set yet",
        "valid",
        "one past the end",
        "unknown",
        "changed at this step",
    ] {
        assert!(all.iter().any(|t| t.contains(state)), "{state}: {all:?}");
    }
}

/// The words of the legend are the ones the memory view writes.
#[test]
fn the_memory_legend_speaks_as_the_view_does() {
    use legend::Swatch;
    let all = legend::table(View::Memory, TreeMode::Tree);
    let sample = |s: &str| {
        all.iter().find_map(|e| match e.swatch {
            Swatch::Text(t, c) if t == s => Some(c),
            _ => None,
        })
    };
    assert_eq!(sample("0x0 null"), Some(Theme::ink()));
    assert_eq!(sample("freed"), Some(Theme::red()));
    assert_eq!(sample("unknown"), Some(Theme::red()));
    assert_eq!(sample("not set yet"), Some(Theme::gutter()), "faint");
}

/// Stepping to a line out of sight brings it, and the line that just ran,
/// into sight. A look around at one step is left alone.
#[test]
fn the_code_follows_the_step() {
    let s = dag();
    let mut app = App::new(s.clone(), View::Memory);
    app.size = vec2(740., 260.);
    let seen = |nodes: &[Node], line: i32| {
        let pane = rect(node(nodes, "code"));
        find(nodes, &format!("code.gutter[{line}]")).is_some_and(|n| {
            let r = rect(n);
            r.top() >= pane.top() && r.bottom() <= pane.bottom()
        })
    };
    let lines: Vec<i32> = (0..s.rows()).map(|i| s.row(i).line).collect();
    let far = (1..lines.len())
        .max_by_key(|&i| lines[i].abs_diff(lines[0]))
        .unwrap();
    for step in [far, 0, far] {
        let nodes = app.at(step);
        assert!(seen(&nodes, lines[step]), "step {step}");
        if step > 0 && lines[step].abs_diff(lines[step - 1]) < 4 {
            assert!(seen(&nodes, lines[step - 1]), "before {step}");
        }
    }
    app.wheel("code", vec2(0., 4000.));
    let nodes = app.settle();
    assert!(seen(&nodes, 1) && !seen(&nodes, lines[far]), "stayed put");
}

/// A dragged slider is at another step in every frame. The code is where the
/// last one is.
#[test]
fn the_code_follows_a_dragged_slider() {
    let s = dag();
    let mut app = App::new(s.clone(), View::Memory);
    app.size = vec2(740., 260.);
    let n = s.rows();
    for from in (0..n).step_by(5) {
        for step in [from, from + n / 2, from + n / 3].map(|i| i % n) {
            app.s.player.goto(step);
            app.frame(vec![]);
        }
        let nodes = app.settle();
        let line = s.row(app.s.player.index).line;
        let pane = rect(node(&nodes, "code"));
        let gutter = find(&nodes, &format!("code.gutter[{line}]")).map(rect);
        assert!(
            gutter.is_some_and(|r| r.top() >= pane.top() && r.bottom() <= pane.bottom()),
            "line {line} from {from}: {gutter:?} in {pane:?}"
        );
    }
}

/// The stack and heap keep their shares for the next program.
#[test]
fn the_heap_divider_is_a_setting() {
    let s = session(
        "pointerlike",
        include_str!("../../engine/tests/data/pointerlike.cpp"),
    );
    let last = s.rows() - 1;
    let mut app = App::new(s, View::Memory);
    let shown = (0..=last).find(|&i| find(&app.at(i), "divider.memory").is_some());
    let nodes = app.at(shown.expect("a step with a heap"));
    let grip = rect(node(&nodes, "divider.memory"));
    let from = pos2(grip.center().x, grip.top() + 40.);
    let to = from - vec2(60., 0.);
    app.frame(vec![Event::PointerMoved(from)]);
    app.press(from, true);
    app.frame(vec![Event::PointerMoved(from - vec2(30., 0.))]);
    app.frame(vec![Event::PointerMoved(to)]);
    app.press(to, false);
    let split = app.s.settings.heap_split.expect("kept");
    assert!(split < 0.5, "{split}");
    app.s.frames = Default::default();
    let nodes = app.settle();
    let kept = rect(node(&nodes, "divider.memory")).center().x;
    assert!((kept - to.x).abs() <= grip.width(), "{kept}");
}

/// At the last step of a program that ended, nothing is next.
#[test]
fn the_last_line_is_the_end() {
    let s = fib();
    let last = s.rows() - 1;
    let ended = s.row(last).event == engine::steps::Event::Return;
    let mut app = App::new(s, View::Memory);
    let tags = |nodes: &[Node]| -> Vec<String> {
        let tags = nodes.iter().filter(|n| n.id.starts_with("code.tag["));
        tags.map(|n| n.text.clone().unwrap()).collect()
    };
    assert!(ended);
    let nodes = app.at(last);
    assert!(tags(&nodes).contains(&"end".into()), "{:?}", tags(&nodes));
    assert!(!tags(&nodes).iter().any(|t| t.contains("next")));
    let nodes = app.at(last - 1);
    assert!(tags(&nodes).iter().any(|t| t.contains("next")));
}

/// Esc closes the legend and leaves the program where it is.
#[test]
fn escape_closes_the_legend_first() {
    let mut app = App::new(fib(), View::Memory);
    app.at(3);
    app.click("tabs.legend");
    let nodes = app.frame(vec![Event::Key {
        key: eframe::egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    drop(nodes);
    let nodes = app.settle();
    assert!(find(&nodes, "legend").is_none());
    assert!(app.s.trace());
    assert_eq!(app.s.player.index, 3);
}

/// With nothing open Esc does nothing: the run is not thrown away.
#[test]
fn escape_keeps_the_run_and_command_e_leaves_it() {
    let mut app = App::new(fib(), View::Memory);
    app.at(3);
    let mut press = |key, modifiers| {
        app.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
        app.settle();
        (app.s.trace(), app.s.player.index)
    };
    let none = Modifiers::NONE;
    assert_eq!(press(eframe::egui::Key::Escape, none), (true, 3));
    assert_eq!(press(eframe::egui::Key::Escape, none), (true, 3));
    let command = Modifiers {
        mac_cmd: true,
        command: true,
        ..none
    };
    assert!(!press(eframe::egui::Key::E, command).0);
}

/// However small Fit makes the boxes, the call that runs has its name, and
/// it covers none of them.
#[test]
fn a_call_too_small_to_read_is_named_below_the_tree() {
    let mut app = App::new(fib(), View::CallTree);
    let last = app.s.player.len - 1;
    app.at(last / 2);
    for _ in 0..12 {
        app.click("tree.zoom.out");
    }
    let nodes = app.settle();
    let hint = node(&nodes, "tree.hint");
    assert!(hint.text.as_deref().unwrap().starts_with("Running: fib("));
    assert!(rect(hint).bottom() > rect(node(&nodes, "tree.canvas")).bottom() - 12.);
    for _ in 0..12 {
        app.click("tree.zoom.in");
    }
    let nodes = app.settle();
    assert!(!boxes(&nodes).is_empty());
    let hint = text(&nodes, "tree.hint");
    assert_eq!(hint, "Drag to see the rest, or press Fit");
}

/// In the narrowest pane the legend is still in the window.
#[test]
fn the_legend_stays_in_the_window() {
    let mut app = App::new(dag(), View::Graph);
    app.size = vec2(740., 480.);
    app.s.settings.split = 0.6;
    app.at(dag_step(&dag()));
    let nodes = app.click("tabs.legend");
    let r = rect(node(&nodes, "legend"));
    assert!(
        r.left() >= 0. && r.right() <= 740. && r.bottom() <= 480.,
        "{r:?}"
    );
}
