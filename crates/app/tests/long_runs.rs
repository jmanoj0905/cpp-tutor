//! The window on programs at the raised limits, without a real window: how
//! soon the first step shows, and what a frame costs while the program
//! still records, and afterwards in every view.
use cpp_tutor_app::{
    keymap::Action,
    live::{follow, Feed},
    state::{AppState, TreeMode, View},
    views::{editor_pane::Editor, root},
};
use eframe::egui::{pos2, vec2, Context, RawInput, Rect};
use runner::{CancelToken, Lang, Limits, RecordRequest, WallLimit, WarmContainer};
use std::{
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

/// Never reaches its base case.
const RUNAWAY: &str = "int down(int n) {\n    int next = n + 1;\n    return down(next);\n}\nint main() {\n    return down(0);\n}\n";
/// 57,313 calls.
const FIB: &str = "int fib(int n) {\n    if (n < 2) return n;\n    return fib(n - 1) + fib(n - 2);\n}\nint main() {\n    int r = fib(22);\n    return r > 0 ? 0 : 1;\n}\n";

fn programs() -> Vec<(&'static str, String)> {
    let scale = |name| {
        let file = format!(
            "{}/../../tests/scale/{name}.cpp",
            env!("CARGO_MANIFEST_DIR")
        );
        (name, std::fs::read_to_string(file).unwrap())
    };
    let mut all: Vec<_> = ["sort1000", "bfs50", "edit100", "rows200k"]
        .into_iter()
        .map(scale)
        .collect();
    all.extend([("runaway", RUNAWAY.into()), ("fib22", FIB.into())]);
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

struct Window {
    ctx: Context,
    s: AppState,
    ed: Editor,
}
impl Window {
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
    let ctx = Context::default();
    ctx.set_fonts(cpp_tutor_app::theme::fonts());
    let mut w = Window {
        s: AppState::new(&ctx, true),
        ed: Editor::default(),
        ctx,
    };
    w.s.settings.max_steps = Some(Limits::raised().max_steps);
    w.s.settings.display_cap = Some(Limits::raised().display_cap);
    let t = Instant::now();
    while w.s.env.is_none() {
        assert!(t.elapsed() < Duration::from_secs(60));
        w.frame();
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut slow = Vec::new();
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
        while !w.s.panels.ready {
            assert!(start.elapsed() < Duration::from_secs(240), "{name}");
            live.push(w.frame());
            std::thread::sleep(Duration::from_millis(4));
        }
        let rows = w.s.player.len;
        println!(
            "{name}: {rows} steps, first shown {:.0} ms, recorded {:.0} ms, analysed {:.0} ms",
            first.map_or(f64::NAN, ms),
            ms(recorded),
            ms(start.elapsed()),
        );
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
    assert!(slow.is_empty(), "over budget: {slow:#?}");
}
