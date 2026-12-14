//! Test modes drive the same worker, code pane and memory painter as an
//! interactive run. Screenshots come from the application's wgpu render target.
use crate::grid::Grid;
use cpp_tutor_app::{keymap::Action, run::RunState, state::AppState};
use eframe::{egui::*, egui_wgpu};
use runner::{EnvStatus, Lang};
use std::{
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
        view: cpp_tutor_app::state::View,
        step: usize,
        out: PathBuf,
    },
    Bench(usize),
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
    submitted: bool,
    target: Option<Instant>,
    /// `--bench --record-ahead`: type each fixture, idle 1 s, then Visualize.
    ahead: bool,
    /// When the current fixture was typed (record-ahead bench).
    typed: Option<Instant>,
    /// `--record-ahead-delay <ms>`: the bench's record-ahead delay.
    delay: Option<u32>,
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
        } else if has("--shot") {
            Mode::Shot {
                view: {
                    use cpp_tutor_app::state::View::*;
                    match arg("--view").as_deref().unwrap_or("memory") {
                        "memory" => Memory,
                        "calls" => Calls,
                        "log" => Log,
                        "shapes" => Shapes,
                        "graph" => Graph,
                        "heap" => Heap,
                        "dp" => Dp,
                        name => panic!("unknown view {name}"),
                    }
                },
                file: arg("--shot").expect("fixture name"),
                step: arg("--step")
                    .map(|n| n.parse::<usize>().expect("step number"))
                    .unwrap_or(1),
                out: arg("--out").expect("--out filename.png").into(),
            }
        } else {
            Mode::Normal
        };
        Self {
            mode,
            start,
            settle: 0,
            samples: Default::default(),
            failed: Default::default(),
            submitted: false,
            target: None,
            ahead: has("--record-ahead"),
            typed: None,
            delay: arg("--record-ahead-delay").map(|n| n.parse().expect("delay in ms")),
        }
    }
    pub fn window_size(&self) -> [f32; 2] {
        if matches!(self.mode, Mode::Shot { .. } | Mode::Grid(_))
            || std::env::args().any(|a| a == "--large-window")
        {
            [1440., 900.]
        } else {
            [1280., 800.]
        }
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
        if !self.active() {
            return false;
        }
        if self.start.elapsed() > Duration::from_secs(240) {
            return self.fail(ctx, "timed out");
        }
        if matches!(self.mode, Mode::Launch | Mode::Grid(_)) || (s.env.is_some() && !s.run.busy()) {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if let Mode::Grid(grid) = &mut self.mode {
            grid.draw(ctx);
            return true;
        }
        if matches!(self.mode, Mode::Launch) {
            if let Some((ms, _, _)) = self.samples.lock().unwrap().first() {
                eprintln!("LAUNCH_MS {ms:.2}");
                self.mode = Mode::Finished;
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
            None => return false,
            Some(st) => return self.fail(ctx, st.message()),
        }
        if !self.submitted {
            let name = match &self.mode {
                Mode::Shot { file, .. } => file,
                Mode::Bench(i) => FIXTURES[*i],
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
            s.source = match std::fs::read_to_string(&path) {
                Ok(src) => src,
                Err(e) => return self.fail(ctx, &format!("{} {e}", path.display())),
            };
            s.lang = Lang::from_path(&path);
            s.cold = matches!(self.mode, Mode::Bench(_));
            s.act(Action::Visualize);
            self.submitted = true;
            return false;
        }
        if s.run.busy() {
            return false;
        }
        match &mut self.mode {
            Mode::Shot {
                step, out, view, ..
            } => {
                if s.trace() {
                    if *step == 0 || *step > s.player.len {
                        return self.fail(ctx, "requested step outside trace");
                    }
                    s.panels.view = *view;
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
                    let png = image::imageops::resize(
                        &rgba,
                        1440,
                        900,
                        image::imageops::FilterType::Lanczos3,
                    );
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
                            FIXTURES[*i],data.len(),since(record),
                            (first-record).as_secs_f64()*1000.,sorted[p95],sorted.last().unwrap(),rss_mb(),prep[p95]);
                        eprintln!(
                            "STAGES {} indexed_ms={indexed:.2} first_paint_ms={:.2}",
                            FIXTURES[*i], since(first));
                        data.clear();
                        *i += 1;
                        s.act(Action::Stop);
                        self.submitted = false;
                        if *i == FIXTURES.len() {
                            self.mode = Mode::Finished;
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
    pub fn after(&mut self, ctx: &Context, s: &AppState, t: Instant) {
        if !s.rendered {
            return;
        }
        let since = match self.mode {
            Mode::Launch => self.start,
            Mode::Shot { .. } if self.submitted && !s.run.busy() => {
                // A slow recording may still be populating the analysis panels.
                // Start the settling frames once their contents are available.
                if s.trace() && !s.panels.ready {
                    ctx.request_repaint();
                    return;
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
