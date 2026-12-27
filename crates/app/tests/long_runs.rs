//! The window on programs at the raised limits, without a real window: how
//! soon the first step shows, and what a frame costs while the program
//! still records, and afterwards in every view. Then the analyses: when they
//! are in, and how soon they end once nobody waits for them.
use cpp_tutor_app::{
    keymap::Action,
    live::{follow, Feed},
    state::{AppState, TreeMode, View},
    views::{editor_pane::Editor, root},
};
use eframe::egui::{pos2, vec2, Context, RawInput, Rect};
use runner::{CancelToken, Lang, Limits, RecordRequest, WallLimit, WarmContainer};
use std::{
    sync::{Arc, Mutex, MutexGuard, OnceLock, Weak},
    time::{Duration, Instant},
};

/// The tests take turns: side by side they would time each other.
fn alone() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}
fn programs() -> Vec<(&'static str, String)> {
    let scale = |name| {
        let file = format!(
            "{}/../../tests/scale/{name}.cpp",
            env!("CARGO_MANIFEST_DIR")
        );
        (name, std::fs::read_to_string(file).unwrap())
    };
    let mut all: Vec<_> = [
        "sort1000", "bfs50", "edit100", "rows200k", "runaway", "fib22",
    ]
    .into_iter()
    .map(scale)
    .collect();
    // Never a cached run.
    for (_, src) in &mut all {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap();
        src.push_str(&format!("// {}\n", now.as_nanos()));
    }
    all
}
fn ms(t: Duration) -> f64 {
    t.as_secs_f64() * 1e3
}
fn rss() -> u64 {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .unwrap();
    String::from_utf8(out.stdout)
        .unwrap()
        .trim()
        .parse::<u64>()
        .unwrap()
        / 1024
}

/// Longest from Visualize until everything is analysed.
const ANALYSED: [(&str, Duration); 2] = [
    ("runaway", Duration::from_secs(2)),
    ("fib22", Duration::from_secs(3)),
];
/// Longest until nothing of a run is left once it is dropped.
const LET_GO: Duration = Duration::from_millis(100);

struct Window {
    ctx: Context,
    s: AppState,
    ed: Editor,
}
impl Window {
    /// Ready to record, at the raised limits.
    fn open() -> Self {
        let ctx = Context::default();
        ctx.set_fonts(cpp_tutor_app::theme::fonts());
        let mut w = Window {
            s: AppState::new(&ctx, true),
            ed: Editor::default(),
            ctx,
        };
        w.s.settings.max_steps = Some(Limits::raised().max_steps);
        w.s.settings.display_cap = Some(Limits::raised().display_cap);
        w.wait("the recorder", |s| s.env.is_some());
        w
    }
    /// Draws until `done`.
    fn wait(&mut self, what: &str, done: impl Fn(&AppState) -> bool) {
        let t = Instant::now();
        while !done(&self.s) {
            assert!(t.elapsed() < Duration::from_secs(60), "{what}");
            assert!(self.s.error.is_none(), "{what}: {:?}", self.s.error);
            self.frame();
            std::thread::sleep(Duration::from_millis(4));
        }
    }
    /// Runs the program and returns once its call tree is in, with the rest
    /// still being analysed.
    fn until_calls(&mut self, name: &str) -> Weak<engine::Session> {
        self.s.act(Action::Visualize);
        assert!(self.s.run.running() && !self.s.panels.calls_ready, "{name}");
        self.wait(name, |s| s.panels.calls_ready);
        assert!(!self.s.panels.ready, "{name}: nothing left to stop");
        Arc::downgrade(self.s.run.session().unwrap())
    }
    /// One frame, and what it cost in ms.
    fn frame(&mut self) -> f64 {
        let t = Instant::now();
        self.s.poll(&self.ctx);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1440., 900.))),
            ..Default::default()
        };
        let (s, ed) = (&mut self.s, &mut self.ed);
        let out = self.ctx.run(input, |ctx| root::show(ctx, s, ed));
        self.ctx.tessellate(out.shapes, out.pixels_per_point);
        ms(t.elapsed())
    }
}

#[test]
#[ignore = "needs Docker; timings"]
fn the_first_step_shows_within_200_ms_of_the_first_growth() {
    let _turn = alone();
    let warm = WarmContainer::start().unwrap();
    for (name, src) in programs() {
        let req = RecordRequest {
            src,
            lang: Lang::Cpp,
            stdin: String::new(),
            limits: Limits::raised(),
        };
        let (feed, cancel) = (Feed::default(), CancelToken::new());
        let (grew, shown) = (OnceLock::new(), Mutex::new(Vec::new()));
        std::thread::scope(|scope| {
            scope.spawn(|| {
                follow(&feed, &req.src, req.limits, &cancel, |s| {
                    shown.lock().unwrap().push((Instant::now(), s.rows()))
                })
            });
            warm.record_live(&req, &cancel, &|_| {}, &WallLimit::default(), false, &|g| {
                grew.get_or_init(Instant::now);
                feed.push(g)
            })
            .unwrap();
            feed.close();
        });
        let shown = shown.into_inner().unwrap();
        match (grew.get(), shown.first()) {
            (Some(&grew), Some(&(at, rows))) => {
                let took = at - grew;
                println!("{name}: first {rows} rows after {:.0} ms", ms(took));
                assert!(took < Duration::from_millis(200), "{name}: {took:?}");
            }
            _ => println!("{name}: over before it could be shown live"),
        }
    }
}

#[test]
#[ignore = "needs Docker; timings"]
fn frames_stay_cheap_on_long_runs() {
    let _turn = alone();
    let mut w = Window::open();
    let (mut slow, mut late) = (Vec::new(), Vec::new());
    for (name, src) in programs() {
        w.s.source = src;
        w.s.act(Action::Visualize);
        let start = Instant::now();
        let (mut first, mut live) = (None, Vec::new());
        while w.s.run.running() {
            assert!(start.elapsed() < Duration::from_secs(180), "{name}");
            let took = w.frame();
            if w.s.trace() {
                if first.is_none() {
                    first = Some(start.elapsed());
                    // Follow the newest step.
                    w.s.act(Action::Last);
                }
                live.push(took);
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        assert!(w.s.trace(), "{name}: {:?}", w.s.error);
        let recorded = start.elapsed();
        let mut calls = None;
        while !w.s.panels.ready {
            assert!(start.elapsed() < Duration::from_secs(240), "{name}");
            live.push(w.frame());
            if w.s.panels.calls_ready {
                calls.get_or_insert_with(|| start.elapsed());
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        let analysed = start.elapsed();
        let calls = calls.unwrap_or(analysed);
        let rows = w.s.player.len;
        println!(
            "{name}: {rows} steps, first shown {:.0} ms, recorded {:.0} ms, \
             call tree {:.0} ms, analysed {:.0} ms",
            first.map_or(f64::NAN, ms),
            ms(recorded),
            ms(calls),
            ms(analysed),
        );
        if name == "runaway" && calls - recorded > Duration::from_secs(1) {
            late.push(format!("{name} call tree {:?}", calls - recorded));
        }
        if ANALYSED
            .iter()
            .any(|&(n, most)| n == name && analysed > most)
        {
            late.push(format!("{name} analysed {analysed:?}"));
        }
        let mut note = |what: &str, mut v: Vec<f64>, budget: f64| {
            v.sort_by(f64::total_cmp);
            let (n, mid, max) = (v.len(), v[v.len() / 2], v[v.len() - 1]);
            println!("    {what}: {mid:.1} / {max:.1} ms a frame ({n})");
            // The recorder and the analyses compete for the processor: a
            // frame or two can lose it.
            if v.len() > 2 && v[v.len() - 3] > budget {
                slow.push(format!("{name} {what} {:.1}", v[v.len() - 3]));
            }
        };
        note("until analysed", live, 16.);
        for (what, view, mode) in [
            ("memory", View::Memory, TreeMode::Tree),
            ("call tree", View::CallTree, TreeMode::Tree),
            ("call log", View::CallTree, TreeMode::Log),
            ("graph", View::Graph, TreeMode::Tree),
        ] {
            if view == View::Graph && !w.s.panels.found.graph {
                continue;
            }
            w.s.panels.open(view);
            w.s.panels.tree_mode = mode;
            let opened = w.frame();
            let mut jumps = Vec::new();
            for k in 0..60 {
                w.s.player.goto((k * 7919 + 13) * 104_729 % rows);
                jumps.push(w.frame());
            }
            let mut steps = Vec::new();
            for _ in 0..60 {
                w.s.act(Action::Next);
                steps.push(w.frame());
            }
            println!("    {what} opens in {opened:.1} ms");
            note(&format!("{what} jump"), jumps, 33.);
            note(&format!("{what} step"), steps, 16.);
        }
        println!("    {} MB", rss());
        assert!(rss() < 1024, "{name}");
    }
    slow.append(&mut late);
    assert!(slow.is_empty(), "over a limit: {slow:#?}");
}

/// The program from `tests/scale`, recorded once and then from the cache.
fn program(name: &str) -> String {
    let mut all = programs().into_iter();
    all.find(|p| p.0 == name).unwrap().1
}

#[test]
#[ignore = "needs Docker; timings"]
fn rerunning_leaves_no_old_analysis() {
    let _turn = alone();
    let mut w = Window::open();
    // Runaway is analysed too soon after its call tree.
    w.s.source = program("edit100");
    let runs: Vec<_> = (0..10).map(|_| w.until_calls("edit100")).collect();
    let last = Instant::now();
    while last.elapsed() < Duration::from_millis(500) {
        w.frame();
        std::thread::sleep(Duration::from_millis(4));
    }
    let left: Vec<_> = (0..10).filter(|&i| runs[i].strong_count() > 0).collect();
    assert_eq!(left, [9], "runs still held");
    // Else an old one could have come to its end by itself.
    assert!(!w.s.panels.ready, "the newest is done already");
    w.wait("the newest", |s| s.panels.ready);
}

#[test]
#[ignore = "needs Docker; timings"]
fn a_run_left_while_analysed_is_let_go_within_100_ms() {
    let _turn = alone();
    let mut w = Window::open();
    let mut late = Vec::new();
    // Deep stacks, and a table whose reads and cone follow the passes.
    for name in ["runaway", "edit100"] {
        w.s.source = program(name);
        w.until_calls(name);
        let t = Instant::now();
        w.wait(name, |s| s.panels.ready);
        let whole = t.elapsed();
        println!("{name}: analysed {:.0} ms after the call tree", ms(whole));
        w.s.act(Action::Stop);
        let mut timed = 0;
        for part in 0..10 {
            let run = w.until_calls(name);
            let t = Instant::now();
            while t.elapsed() < whole * part / 10 {
                w.frame();
                std::thread::sleep(Duration::from_millis(4));
            }
            if w.s.panels.ready {
                println!("    {part}/10: done before it could be left");
                w.s.act(Action::Stop);
                continue;
            }
            let left = Instant::now();
            w.s.act(Action::Stop);
            while run.strong_count() > 0 {
                assert!(left.elapsed() < Duration::from_secs(30), "{name}: held");
                std::thread::sleep(Duration::from_micros(200));
            }
            let took = left.elapsed();
            timed += 1;
            println!("    left at {part}/10: let go after {:.1} ms", ms(took));
            if took > LET_GO {
                late.push(format!("{name} at {part}/10: {took:?}"));
            }
        }
        // Points after the end of the analysis time nothing.
        assert!(timed >= 3, "{name}: timed at {timed} points only");
    }
    assert!(late.is_empty(), "too late: {late:#?}");
}
