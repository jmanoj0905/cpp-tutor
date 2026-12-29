//! Test modes drive the same worker, code pane and memory painter as an
//! interactive run. Screenshots come from the application's wgpu render target.
use crate::grid::Grid;
use cpp_tutor_app::{keymap::Action, run::RunState, state::AppState};
use eframe::{egui::*, egui_wgpu};
use runner::{EnvStatus, Lang};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
const FIXTURES: [&str; 6] = [
    "trie",
    "graph/shortestPathDAG",
    "graph/islands",
    "graph/dijkstra",
    "dp/coin-change",
    "recursion/nqueens",
];
enum Mode {
    Normal,
    Finished,
    Launch,
    Grid(Grid),
    Shot {
        file: String,
        view: (cpp_tutor_app::state::View, cpp_tutor_app::state::TreeMode),
        step: usize,
        out: PathBuf,
        set: Set,
    },
    Bench(usize),
    /// `--drive <dir>`: see [`crate::drive`].
    Drive(crate::drive::Drive),
    /// `--dump-scene <case-id> --out <dir> [--scale 1|2]`.
    Dump {
        case: String,
        out: PathBuf,
        scale: f32,
    },
}
/// What a `--shot` shows besides a program at a step.
struct Set {
    /// `--window <w>x<h>`: the window, and the picture at its own size.
    window: Option<[f32; 2]>,
    /// `--no-run`: the program in the editor, the start screen beside it.
    run: bool,
    /// `--ask`: with a change not saved, about to quit.
    ask: bool,
    /// `--break <line>`, as often as wanted.
    breakpoints: Vec<i32>,
    /// `--hover <line>:<column>`: the pointer on that character.
    hover: Option<(i32, usize)>,
    /// `--stdin <text>`: what the program reads.
    stdin: String,
}
impl Set {
    fn parse(args: &[String]) -> Self {
        let has = |name: &str| args.iter().any(|a| a == name);
        let all = |name: &str| -> Vec<&str> {
            let pairs = args.windows(2).filter(|w| w[0] == name);
            pairs.map(|w| w[1].as_str()).collect()
        };
        Self {
            window: all("--window").first().map(|size| {
                let (w, h) = size.split_once('x').expect("--window <w>x<h>");
                [w, h].map(|n| n.parse().expect("--window <w>x<h>"))
            }),
            stdin: all("--stdin")
                .first()
                .map(|s| s.to_string())
                .unwrap_or_default(),
            run: !has("--no-run"),
            ask: has("--ask"),
            breakpoints: all("--break")
                .iter()
                .map(|n| n.parse().expect("--break <line>"))
                .collect(),
            hover: all("--hover").first().map(|at| {
                let (line, column) = at.split_once(':').expect("--hover <line>:<column>");
                let n = "--hover <line>:<column>";
                (line.parse().expect(n), column.parse().expect(n))
            }),
        }
    }
}
type Samples = Arc<Mutex<Vec<(f64, Instant, f64)>>>;
struct End(Instant, Samples, std::sync::atomic::AtomicU64);
impl egui_wgpu::CallbackTrait for End {
    fn prepare(
        &self,
        _: &wgpu::Device,
        _: &wgpu::Queue,
        _: &egui_wgpu::ScreenDescriptor,
        _: &mut wgpu::CommandEncoder,
        _: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        self.2
            .store(self.0.elapsed().as_nanos() as u64, Ordering::Relaxed);
        vec![]
    }
    fn paint(
        &self,
        _: epaint::PaintCallbackInfo,
        _: &mut wgpu::RenderPass<'static>,
        _: &egui_wgpu::CallbackResources,
    ) {
        self.1.lock().unwrap().push((
            self.0.elapsed().as_secs_f64() * 1000.,
            Instant::now(),
            self.2.load(Ordering::Relaxed) as f64 / 1e6,
        ));
    }
}
pub struct Automation {
    mode: Mode,
    start: Instant,
    settle: u8,
    samples: Samples,
    pub failed: Arc<AtomicBool>,
    /// Set when the run reached `Finished` (its work all done).
    pub done: Arc<AtomicBool>,
    submitted: bool,
    target: Option<Instant>,
    /// `--bench --record-ahead`: type each fixture, idle 1 s, then Visualize.
    ahead: bool,
    /// `--bench-fixture <name|path>` (repeatable) replaces the six.
    fixtures: Vec<String>,
    /// When the current fixture was typed (record-ahead bench).
    typed: Option<Instant>,
    /// `--record-ahead-delay <ms>`: the bench's record-ahead delay.
    delay: Option<u32>,
    /// The case and progress of a `--dump-scene` run.
    dump: Option<Dump>,
    /// Input events to inject, one entry per frame (`raw_input_hook`).
    inject: VecDeque<Vec<Event>>,
    /// The injected pointer is in the window (parked or mid-click), so a
    /// real pointer event must not end it with `PointerGone`.
    parked: bool,
}
/// The source a UI parity case shows: like `capture.cjs`'s `loadFixture`,
/// the fixture JSON's `code` when it has one, else the `.cpp` beside it.
/// (Some JSON `code` lacks the `.cpp`'s trailing newline.)
fn case_source(cpp: &Path) -> std::io::Result<String> {
    let code = std::fs::read_to_string(cpp.with_extension("json"))
        .ok()
        .and_then(|j| serde_json::from_str::<serde_json::Value>(&j).ok())
        .and_then(|v| v["code"].as_str().map(str::to_owned))
        .filter(|c| !c.is_empty());
    match code {
        Some(code) => Ok(code),
        None => std::fs::read_to_string(cpp),
    }
}
fn fixture(name: &str) -> PathBuf {
    if Path::new(name).is_file() {
        return name.into();
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name);
    if path.extension().is_some() {
        path
    } else {
        path.with_extension("cpp")
    }
}
fn rss_mb() -> f64 {
    Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()
        .and_then(|p| String::from_utf8(p.stdout).ok()?.trim().parse::<f64>().ok())
        .unwrap_or_default()
        / 1024.
}
impl Automation {
    pub fn parse(start: Instant) -> Self {
        let args: Vec<_> = std::env::args().collect();
        let arg = |name: &str| args.windows(2).find(|w| w[0] == name).map(|w| w[1].clone());
        let has = |name: &str| args.iter().any(|s| s == name);
        let mode = if has("--launch-probe") {
            Mode::Launch
        } else if has("--bench-grid") {
            Mode::Grid(Grid::default())
        } else if has("--bench") {
            Mode::Bench(0)
        } else if let Some(dir) = arg("--drive") {
            Mode::Drive(crate::drive::Drive::new(&dir))
        } else if let Some(case) = arg("--dump-scene") {
            Mode::Dump {
                case,
                out: arg("--out").expect("--out <dir>").into(),
                scale: match arg("--scale").as_deref().unwrap_or("2") {
                    "1" => 1.,
                    "2" => 2.,
                    s => panic!("--scale must be 1 or 2, not {s}"),
                },
            }
        } else if has("--shot") {
            Mode::Shot {
                view: {
                    use cpp_tutor_app::state::{TreeMode::*, View::*};
                    match arg("--view").as_deref().unwrap_or("memory") {
                        // Shapes, DP tables and the heap tree are in Memory.
                        "memory" | "shapes" | "heap" | "dp" => (Memory, Tree),
                        "calls" => (CallTree, Tree),
                        "log" => (CallTree, Log),
                        "graph" => (Graph, Tree),
                        name => panic!("unknown view {name}"),
                    }
                },
                file: arg("--shot").expect("fixture name"),
                step: arg("--step")
                    .map(|n| n.parse::<usize>().expect("step number"))
                    .unwrap_or(1),
                out: arg("--out").expect("--out filename.png").into(),
                set: Set::parse(&args),
            }
        } else {
            Mode::Normal
        };
        let dump = match &mode {
            Mode::Dump { case, .. } => Some(Dump::new(load_case(case))),
            _ => None,
        };
        Self {
            dump,
            inject: VecDeque::new(),
            parked: false,
            mode,
            start,
            settle: 0,
            samples: Default::default(),
            failed: Default::default(),
            done: Default::default(),
            submitted: false,
            target: None,
            ahead: has("--record-ahead"),
            fixtures: {
                let picked: Vec<String> = args
                    .windows(2)
                    .filter(|w| w[0] == "--bench-fixture")
                    .map(|w| w[1].clone())
                    .collect();
                if picked.is_empty() {
                    FIXTURES.iter().map(|f| f.to_string()).collect()
                } else {
                    picked
                }
            },
            typed: None,
            delay: arg("--record-ahead-delay").map(|n| n.parse().expect("delay in ms")),
        }
    }
    pub fn window_size(&self) -> [f32; 2] {
        if let Some(d) = &self.dump {
            return d.case.window;
        }
        if let Mode::Shot { set, .. } = &self.mode {
            if let Some(size) = set.window {
                return size;
            }
        }
        if matches!(self.mode, Mode::Shot { .. } | Mode::Grid(_))
            || std::env::args().any(|a| a == "--large-window")
        {
            [1440., 900.]
        } else {
            [1280., 800.]
        }
    }
    /// `--theme dark|light`: the colours of a scripted run, light if unsaid.
    pub fn theme(&self) -> cpp_tutor_app::settings::ThemeChoice {
        use cpp_tutor_app::settings::ThemeChoice::*;
        let args: Vec<_> = std::env::args().collect();
        let named = args.windows(2).find(|w| w[0] == "--theme");
        match named.map(|w| w[1].as_str()) {
            None | Some("light") => Light,
            Some("dark") => Dark,
            Some(other) => panic!("--theme must be dark or light, not {other}"),
        }
    }
    /// Whether this is a `--dump-scene` run.
    pub fn dumping(&self) -> bool {
        matches!(self.mode, Mode::Dump { .. })
    }
    pub fn active(&self) -> bool {
        !matches!(self.mode, Mode::Normal)
    }
    fn fail(&self, ctx: &Context, msg: &str) -> bool {
        eprintln!("ERROR {msg}");
        self.failed.store(true, Ordering::Relaxed);
        ctx.send_viewport_cmd(ViewportCommand::Close);
        true
    }
    pub fn before(&mut self, ctx: &Context, s: &mut AppState) -> bool {
        if matches!(self.mode, Mode::Finished) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return true;
        }
        if !self.active() || matches!(self.mode, Mode::Drive(_)) {
            return false;
        }
        if self.start.elapsed() > Duration::from_secs(240) {
            return self.fail(ctx, "timed out");
        }
        if matches!(self.mode, Mode::Launch | Mode::Grid(_))
            || (s.env.is_some() && !s.run.running())
        {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if let Mode::Grid(grid) = &mut self.mode {
            grid.draw(ctx);
            if grid.finished() {
                self.done.store(true, Ordering::Relaxed);
            }
            return true;
        }
        if matches!(self.mode, Mode::Launch) {
            if let Some((ms, _, _)) = self.samples.lock().unwrap().first() {
                eprintln!("LAUNCH_MS {ms:.2}");
                self.mode = Mode::Finished;
                self.done.store(true, Ordering::Relaxed);
                ctx.send_viewport_cmd(ViewportCommand::Close);
                return true;
            }
            return false;
        }
        if let RunState::Failed(msg) = &s.run {
            return self.fail(ctx, msg);
        }
        match &s.env {
            Some(EnvStatus::Ready) => {}
            None | Some(EnvStatus::Downloading { .. }) => return false,
            Some(st) => return self.fail(ctx, &st.message()),
        }
        if let Mode::Dump { scale, .. } = self.mode {
            let d = self.dump.as_mut().unwrap();
            if !d.sized(ctx, scale) {
                return false;
            }
            if !self.submitted {
                s.scene = cpp_tutor_app::scene::SceneRecorder::on();
                s.settings.font_size = d.case.font;
            }
        }
        if !self.submitted {
            let name = match &self.mode {
                Mode::Shot { file, .. } => file,
                Mode::Dump { .. } => &self.dump.as_ref().unwrap().case.fixture,
                Mode::Bench(i) => &self.fixtures[*i],
                _ => unreachable!(),
            };
            let path = fixture(name);
            if self.ahead && matches!(self.mode, Mode::Bench(_)) {
                match self.typed {
                    None => {
                        let src = match std::fs::read_to_string(&path) {
                            Ok(src) => src,
                            Err(e) => return self.fail(ctx, &format!("{} {e}", path.display())),
                        };
                        // A unique comment makes every run a cache miss.
                        let nonce = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_nanos();
                        s.source = format!("{src}\n// record-ahead bench {nonce}\n");
                        s.lang = Lang::from_path(&path);
                        s.cold = false;
                        if let Some(ms) = self.delay {
                            s.settings.record_ahead_delay_ms = ms;
                        }
                        s.edited();
                        self.typed = Some(Instant::now());
                        return false;
                    }
                    Some(t) if t.elapsed() < Duration::from_secs(1) => return false,
                    Some(_) => {
                        self.typed = None;
                        s.act(Action::Visualize);
                        self.submitted = true;
                        return false;
                    }
                }
            }
            // A UI parity case loads the text the web capture loads.
            let read = if matches!(self.mode, Mode::Dump { .. }) {
                case_source(&path)
            } else {
                std::fs::read_to_string(&path)
            };
            s.source = match read {
                Ok(src) => src,
                Err(e) => return self.fail(ctx, &format!("{} {e}", path.display())),
            };
            s.lang = Lang::from_path(&path);
            s.cold = matches!(self.mode, Mode::Bench(_));
            if let Mode::Shot { set, .. } = &self.mode {
                s.path = Some(path);
                s.saved = s.source.clone();
                s.stdin = set.stdin.clone();
                if set.ask {
                    s.source.push('\n');
                    s.intend(cpp_tutor_app::files::Intent::Quit);
                }
                if set.hover.is_some() {
                    s.scene = cpp_tutor_app::scene::SceneRecorder::on();
                }
                if !set.run {
                    self.submitted = true;
                    return false;
                }
            }
            s.act(Action::Visualize);
            self.submitted = true;
            return false;
        }
        if s.run.running() {
            return false;
        }
        match &mut self.mode {
            Mode::Shot {
                step,
                out,
                view,
                set,
                ..
            } => {
                if s.trace() {
                    for line in set.breakpoints.drain(..) {
                        s.player.toggle_breakpoint(line)
                    }
                    if *step == 0 || *step > s.player.len {
                        return self.fail(ctx, "requested step outside trace");
                    }
                    s.panels.open(view.0);
                    s.panels.tree_mode = view.1;
                    if std::env::args().any(|a| a == "--legend") {
                        cpp_tutor_app::views::legend::set_open(ctx, true);
                    }
                    s.player.goto(*step - 1);
                }
                if let Some(img) = ctx.input(|i| {
                    i.events.iter().find_map(|e| {
                        if let Event::Screenshot { image, .. } = e {
                            Some(image.clone())
                        } else {
                            None
                        }
                    })
                }) {
                    let bytes = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                    let rgba =
                        image::RgbaImage::from_raw(img.width() as u32, img.height() as u32, bytes)
                            .unwrap();
                    // Asked for a size, the picture is the screen's pixels.
                    let png = if set.window.is_some() {
                        rgba
                    } else {
                        let filter = image::imageops::FilterType::Lanczos3;
                        image::imageops::resize(&rgba, 1440, 900, filter)
                    };
                    if let Err(e) = png.save(&out) {
                        return self.fail(ctx, &e.to_string());
                    }
                    eprintln!(
                        "SHOT {} {} step={} of {} line={:?} pixels={:?}",
                        out.display(),
                        s.run.stage(),
                        step,
                        s.player.len,
                        s.run.session().map(|t| t.row(s.player.index).line),
                        img.size
                    );
                    self.mode = Mode::Finished;
                    self.done.store(true, Ordering::Relaxed);
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                    return true;
                }
            }
            Mode::Dump { case, out, scale } => {
                let (case, out, scale) = (case.clone(), out.clone(), *scale);
                let d = self.dump.as_mut().unwrap();
                if !d.positioned {
                    match d.case.at {
                        Some(at) => {
                            if !s.trace() {
                                return self.fail(ctx, &format!("{case}: expected a trace"));
                            }
                            // Panels may still be filling; settle once ready.
                            if !s.panels.ready {
                                return false;
                            }
                            let session = s.run.session().unwrap();
                            let Some(row) = session.find_point(at.line, at.event, at.occurrence)
                            else {
                                return self.fail(ctx, &format!("{case}: no point {at:?}"));
                            };
                            s.player.goto(row);
                        }
                        None if s.trace() => {
                            return self.fail(ctx, &format!("{case}: expected no trace"))
                        }
                        None => {}
                    }
                    d.positioned = true;
                    return false;
                }
                let shot = ctx.input(|i| {
                    i.events.iter().find_map(|e| match e {
                        Event::Screenshot { image, .. } => Some(image.clone()),
                        _ => None,
                    })
                });
                if let Some(img) = shot {
                    let Some(nodes) = d.shot.take() else {
                        return self.fail(ctx, "unexpected screenshot");
                    };
                    if nodes != d.last {
                        return self.fail(
                            ctx,
                            &format!("{case}: the scene changed while the screenshot was taken"),
                        );
                    }
                    let bytes = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                    let rgba =
                        image::RgbaImage::from_raw(img.width() as u32, img.height() as u32, bytes)
                            .unwrap();
                    let want = d.case.window.map(|v| (v * scale).round() as usize);
                    if img.size != want {
                        return self.fail(
                            ctx,
                            &format!("{case}: screenshot is {:?}, expected {want:?}", img.size),
                        );
                    }
                    let scene = layout::scene::Scene {
                        case: case.clone(),
                        window: d.case.window,
                        scale,
                        nodes,
                    };
                    let png = out.join(format!("{case}.png"));
                    let json = out.join(format!("{case}.json"));
                    let written = std::fs::create_dir_all(&out)
                        .map_err(|e| e.to_string())
                        .and_then(|_| {
                            image::DynamicImage::ImageRgba8(rgba)
                                .to_rgb8()
                                .save(&png)
                                .map_err(|e| e.to_string())
                        })
                        .and_then(|_| {
                            let text = serde_json::to_string_pretty(&scene).unwrap();
                            std::fs::write(&json, text + "\n").map_err(|e| e.to_string())
                        });
                    if let Err(e) = written {
                        return self.fail(ctx, &e);
                    }
                    eprintln!(
                        "DUMP {} nodes={} step={:?} pixels={:?}",
                        json.display(),
                        scene.nodes.len(),
                        s.trace().then_some(s.player.index + 1),
                        img.size
                    );
                    self.mode = Mode::Finished;
                    self.done.store(true, Ordering::Relaxed);
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                    return true;
                }
            }
            Mode::Bench(i) => {
                if !s.trace() {
                    return self.fail(ctx, "expected a trace");
                }
                let mut data = self.samples.lock().unwrap();
                if data.len() > s.player.index {
                    if data.len() == s.player.len {
                        let first = data[0].1;
                        let record = s.recorded.unwrap();
                        let mut sorted: Vec<_> = data.iter().skip(1).map(|v| v.0).collect();
                        sorted.sort_by(f64::total_cmp);
                        let mut prep: Vec<_> = data.iter().skip(1).map(|v| v.2).collect();
                        prep.sort_by(f64::total_cmp);
                        let p95 = (sorted.len() * 95).div_ceil(100) - 1;
                        let since = |t: Instant| (t - s.started.unwrap()).as_secs_f64() * 1000.;
                        // Step 1's model is built inside the first painted
                        // frame, so `first_paint` includes it; `bench --stages`
                        // times `first_model` on its own.
                        let indexed = s.indexed.map_or(f64::NAN, since);
                        eprintln!(
                            "BENCH {} steps={} recorder_ms={:.2} first_extra_ms={:.2} p95_ms={:.3} max_ms={:.3} rss_mib={:.1} prepare_p95_ms={:.3}",
                            self.fixtures[*i],data.len(),since(record),
                            (first-record).as_secs_f64()*1000.,sorted[p95],sorted.last().unwrap(),rss_mb(),prep[p95]);
                        eprintln!(
                            "STAGES {} indexed_ms={indexed:.2} first_paint_ms={:.2}",
                            self.fixtures[*i],
                            since(first)
                        );
                        data.clear();
                        *i += 1;
                        s.act(Action::Stop);
                        self.submitted = false;
                        if *i == self.fixtures.len() {
                            self.mode = Mode::Finished;
                            self.done.store(true, Ordering::Relaxed);
                            ctx.send_viewport_cmd(ViewportCommand::Close)
                        }
                        return true;
                    }
                    self.target = Some(Instant::now());
                    s.act(Action::Next);
                }
            }
            _ => {}
        }
        false
    }
    pub fn after(&mut self, ctx: &Context, s: &mut AppState, t: Instant) {
        if let Mode::Drive(d) = &mut self.mode {
            return d.after(ctx, s);
        }
        if matches!(self.mode, Mode::Dump { .. }) {
            let nodes = s.scene.take();
            if let Err(e) = self.dump_frame(ctx, s, nodes) {
                self.fail(ctx, &e);
            }
            return;
        }
        if !s.rendered {
            return;
        }
        let since = match self.mode {
            Mode::Launch => self.start,
            Mode::Shot { .. } if self.submitted && !s.run.running() => {
                // A slow recording may still be populating the analysis panels.
                // Start the settling frames once their contents are available.
                if s.trace() && !s.panels.ready {
                    ctx.request_repaint();
                    return;
                }
                if let Mode::Shot { set, .. } = &mut self.mode {
                    let line = set.hover.and_then(|(line, column)| {
                        let id = format!("code.line[{line}]");
                        let nodes = s.scene.take();
                        s.scene = cpp_tutor_app::scene::SceneRecorder::on();
                        let [x, y, _, h] = nodes.iter().find(|n| n.id == id)?.rect;
                        let px = s.settings.font_size.px() + 2.;
                        let x = x + layout::code::LINE_PAD_LEFT + (column as f32 - 0.5) * 0.6 * px;
                        Some(pos2(x, y + h / 2.))
                    });
                    if let Some(at) = line {
                        // The values come a moment later, from beside.
                        self.inject.push_back(vec![Event::PointerMoved(at)]);
                        set.hover = None;
                        self.settle = 0;
                        std::thread::sleep(Duration::from_millis(50));
                        ctx.request_repaint();
                        return;
                    }
                }
                if self.settle < 12 {
                    std::thread::sleep(Duration::from_millis(5));
                }
                if self.settle == 12 {
                    ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()))
                }
                self.settle = self.settle.saturating_add(1);
                return;
            }
            Mode::Bench(_) if s.trace() => self.target.take().unwrap_or(t),
            _ => return,
        };
        let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("timing")));
        painter.add(egui_wgpu::Callback::new_paint_callback(
            ctx.content_rect(),
            End(since, self.samples.clone(), Default::default()),
        ));
    }
}

/// One `cases.json` entry.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct CaseFile {
    id: String,
    fixture: String,
    at: Option<AtFile>,
    window: [f32; 2],
    font_size: String,
    #[serde(default)]
    state: Vec<ActionFile>,
}
#[derive(serde::Deserialize)]
struct AtFile {
    line: i32,
    event: String,
    occurrence: usize,
}
#[derive(serde::Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct ActionFile {
    key: Option<String>,
    click: Option<String>,
    drag: Option<DragFile>,
}
/// `{"drag": {"id", "dx", "dy"}}`: press on the node's centre, move by
/// (dx, dy) points, release (a divider drag).
#[derive(serde::Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct DragFile {
    id: String,
    #[serde(default)]
    dx: f32,
    #[serde(default)]
    dy: f32,
}
#[derive(Debug, Clone, Copy)]
struct At {
    line: i32,
    event: engine::steps::Event,
    occurrence: usize,
}
struct Case {
    fixture: String,
    at: Option<At>,
    window: [f32; 2],
    font: cpp_tutor_app::settings::FontSize,
    state: Vec<ActionFile>,
}
fn load_case(id: &str) -> Case {
    let local = Path::new("tests/ui-parity/cases.json");
    let path = if local.is_file() {
        local.to_path_buf()
    } else {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/ui-parity/cases.json")
    };
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let cases: Vec<CaseFile> =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let c = cases
        .into_iter()
        .find(|c| c.id == id)
        .unwrap_or_else(|| panic!("no case {id} in {}", path.display()));
    use cpp_tutor_app::settings::FontSize;
    use engine::steps::Event as E;
    Case {
        fixture: c.fixture,
        at: c.at.map(|a| At {
            line: a.line,
            event: match a.event.as_str() {
                "step_line" => E::StepLine,
                "call" => E::Call,
                "return" => E::Return,
                "exception" => E::Exception,
                e => panic!("{id}: unknown event {e}"),
            },
            occurrence: a.occurrence,
        }),
        window: c.window,
        font: match c.font_size.as_str() {
            "S" => FontSize::S,
            "M" => FontSize::M,
            "L" => FontSize::L,
            f => panic!("{id}: unknown font size {f}"),
        },
        state: c.state,
    }
}
/// Frames to let a dump settle (decodes, scroll-to-line) before the next
/// action or the screenshot.
const DUMP_SETTLE: u8 = 12;
struct Dump {
    case: Case,
    resized: bool,
    positioned: bool,
    /// Frames rendered since the last action.
    frames: u8,
    /// The next `state` action.
    action: usize,
    /// The nodes of the frame the screenshot was requested in.
    shot: Option<Vec<layout::scene::Node>>,
    /// The nodes of the last rendered frame.
    last: Vec<layout::scene::Node>,
}
impl Dump {
    fn new(case: Case) -> Self {
        Dump {
            case,
            resized: false,
            positioned: false,
            frames: 0,
            action: 0,
            shot: None,
            last: vec![],
        }
    }
    /// Brings the window to the case's size in points at `scale` pixels per
    /// point. A scale other than the display's is a zoom factor, and the
    /// window is resized so that its points stay the case's.
    fn sized(&mut self, ctx: &Context, scale: f32) -> bool {
        let native = ctx.native_pixels_per_point().unwrap_or(1.);
        if (ctx.pixels_per_point() - scale).abs() > 1e-3 {
            ctx.set_zoom_factor(scale / native);
            ctx.request_repaint();
            return false;
        }
        let want = Vec2::from(self.case.window);
        if (ctx.content_rect().size() - want).length() > 0.01 {
            if !self.resized {
                ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(want));
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(want));
                self.resized = true;
            }
            ctx.request_repaint();
            return false;
        }
        true
    }
}
pub fn chord(spec: &str) -> Result<(Key, Modifiers), String> {
    let mut m = Modifiers::NONE;
    let parts: Vec<&str> = spec.split('+').collect();
    let (key, mods) = parts.split_last().ok_or("empty key")?;
    for p in mods {
        match p.to_ascii_lowercase().as_str() {
            "mod" | "meta" | "cmd" => {
                m.mac_cmd = true;
                m.command = true
            }
            "ctrl" | "control" => m.ctrl = true,
            "shift" => m.shift = true,
            "alt" | "option" => m.alt = true,
            other => return Err(format!("unknown modifier {other} in {spec}")),
        }
    }
    let key = Key::from_name(key)
        .or_else(|| Key::from_name(&key.to_ascii_uppercase()))
        .ok_or_else(|| format!("unknown key {key} in {spec}"))?;
    Ok((key, m))
}
impl Automation {
    /// Feeds queued input to egui's raw input, one frame's worth per frame.
    pub fn raw_input(&mut self, raw: &mut RawInput) {
        if let Mode::Drive(d) = &mut self.mode {
            raw.events.retain(|e| !is_user_input(e));
            raw.modifiers = Modifiers::NONE;
            raw.events.extend(d.input().into_iter().flatten());
            return;
        }
        if matches!(self.mode, Mode::Dump { .. } | Mode::Shot { .. }) {
            // A dump sees only its own input: real pointer, key and text
            // events (a mouse moving over the window) would add hover state.
            let before = raw.events.len();
            raw.events.retain(|e| !is_user_input(e));
            raw.modifiers = Modifiers::NONE;
            if raw.events.len() != before && self.inject.is_empty() && !self.parked {
                raw.events.push(Event::PointerGone)
            }
        }
        if let Some(events) = self.inject.pop_front() {
            self.parked |= events.iter().any(|e| matches!(e, Event::PointerMoved(_)));
            raw.events.extend(events)
        }
    }
    /// After each dump frame: settle, apply the case's state actions, then
    /// request the screenshot and keep the frame's nodes beside it.
    fn dump_frame(
        &mut self,
        ctx: &Context,
        s: &mut AppState,
        nodes: Vec<layout::scene::Node>,
    ) -> Result<(), String> {
        let d = self.dump.as_mut().unwrap();
        if !d.positioned || !s.rendered || s.run.running() {
            return Ok(());
        }
        ctx.request_repaint();
        if !self.inject.is_empty() {
            d.frames = 0;
            d.last = nodes;
            return Ok(());
        }
        d.frames = d.frames.saturating_add(1);
        if d.frames < DUMP_SETTLE {
            d.last = nodes;
            return Ok(());
        }
        if let Some(action) = d.case.state.get(d.action).cloned() {
            d.action += 1;
            d.frames = 0;
            match (action.key, action.click, action.drag) {
                (Some(spec), None, None) => {
                    let (key, modifiers) = chord(&spec)?;
                    let event = |pressed| Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers,
                    };
                    self.inject.push_back(vec![event(true)]);
                    self.inject.push_back(vec![event(false)]);
                }
                (None, Some(id), None) => {
                    let Some(node) = nodes.iter().find(|n| n.id == id) else {
                        return Err(format!("no node {id} to click"));
                    };
                    let [x, y, w, h] = node.rect;
                    let pos = pos2(x + w / 2., y + h / 2.);
                    let button = |pressed| Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    };
                    self.inject.push_back(vec![Event::PointerMoved(pos)]);
                    self.inject.push_back(vec![button(true)]);
                    self.inject.push_back(vec![button(false)]);
                    // Park the pointer where nothing has a hover style.
                    self.inject.push_back(vec![Event::PointerMoved(Pos2::ZERO)]);
                }
                (None, None, Some(drag)) => {
                    let Some(node) = nodes.iter().find(|n| n.id == drag.id) else {
                        return Err(format!("no node {} to drag", drag.id));
                    };
                    let [x, y, w, h] = node.rect;
                    let from = pos2(x + w / 2., y + h / 2.);
                    let button = |pos, pressed| Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    };
                    self.inject.push_back(vec![Event::PointerMoved(from)]);
                    self.inject.push_back(vec![button(from, true)]);
                    let mut to = from;
                    for i in 1..=10 {
                        to = from + vec2(drag.dx, drag.dy) * (i as f32 / 10.);
                        self.inject.push_back(vec![Event::PointerMoved(to)]);
                    }
                    self.inject.push_back(vec![button(to, false)]);
                    self.inject.push_back(vec![Event::PointerMoved(Pos2::ZERO)]);
                }
                _ => return Err("a state action is exactly one of {key}, {click} or {drag}".into()),
            }
            d.last = nodes;
            return Ok(());
        }
        if d.shot.is_none() {
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
            d.shot = Some(nodes.clone());
        }
        d.last = nodes;
        Ok(())
    }
}

/// An event from the user's mouse, trackpad or keyboard.
fn is_user_input(e: &Event) -> bool {
    matches!(
        e,
        Event::PointerMoved(_)
            | Event::MouseMoved(_)
            | Event::PointerButton { .. }
            | Event::PointerGone
            | Event::MouseWheel { .. }
            | Event::Key { .. }
            | Event::Text(_)
            | Event::Ime(_)
            | Event::Copy
            | Event::Cut
            | Event::Paste(_)
            | Event::Zoom(_)
            | Event::Rotate(_)
            | Event::Touch { .. }
    )
}

/// After the event loop returns: an automated run (dump, shot, bench,
/// probe) that neither finished nor reported its own failure was cut short,
/// its window closed or the app quit (say, over a sleep), and must not exit 0.
pub fn interrupted(active: bool, failed: bool, done: bool) -> bool {
    active && !failed && !done
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_unfinished_automated_run_is_interrupted() {
        assert!(interrupted(true, false, false));
        assert!(!interrupted(true, false, true), "finished");
        assert!(!interrupted(true, true, false), "already failed loudly");
        assert!(!interrupted(false, false, false), "a normal session");
    }
    /// A parity dump shows exactly the text the web capture loads: the
    /// fixture JSON's `code` (ub/invalid-read's lacks the `.cpp`'s final
    /// newline), else the `.cpp` (dp/compile-error has no `code`).
    #[test]
    fn case_source_matches_the_web_capture() {
        let ub = case_source(&fixture("ub/invalid-read")).unwrap();
        let cpp = std::fs::read_to_string(fixture("ub/invalid-read")).unwrap();
        assert_eq!((ub.split('\n').count(), format!("{ub}\n")), (6, cpp));
        let ce = fixture("dp/compile-error");
        assert_eq!(
            case_source(&ce).unwrap(),
            std::fs::read_to_string(&ce).unwrap()
        );
    }
}
