use crate::{
    frames::Frames,
    keymap::Action,
    player::{Elapsed, Player},
    run::*,
    settings::{FontSize, LineNumbers, Settings},
};
use eframe::egui::Context;
use runner::{CancelToken, EnvStatus, Lang, RecordRequest};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Generation(u64, bool);
impl Generation {
    pub fn begin(&mut self) -> u64 {
        self.0 += 1;
        self.1 = true;
        self.0
    }
    pub fn accepts(&self, n: u64) -> bool {
        self.1 && self.0 == n
    }
    pub fn cancel(&mut self) {
        self.1 = false
    }
}
#[derive(Default)]
pub struct Palette {
    pub query: String,
    pub selection: usize,
    pub focus: bool,
}
/// A detached build can finish after the user stops. Dropping the receiver
/// discards its result and never joins a worker on the UI thread.
pub struct Background<T> {
    rx: std::sync::mpsc::Receiver<T>,
    value: Option<T>,
    pub failed: bool,
}
impl<T: Send + 'static> Background<T> {
    pub fn start(build: impl FnOnce() -> T + Send + 'static) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(build());
        });
        Self {
            rx,
            value: None,
            failed: false,
        }
    }
    pub fn poll(&mut self) -> Option<&T> {
        if self.value.is_none() {
            match self.rx.try_recv() {
                Ok(v) => self.value = Some(v),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.failed = true,
                Err(_) => {}
            }
        }
        self.value.as_ref()
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum View {
    #[default]
    Memory,
    Calls,
    Log,
    Shapes,
    Graph,
    Dp,
    Heap,
}
#[derive(Default)]
pub struct Panels {
    pub stdout_fraction: Option<f32>,
    pub view: View,
    pub calls: crate::views::call_tree::State,
    pub shapes: crate::views::shape_panel::State,
    pub heap: Option<String>,
    pub dp: crate::views::dp_panel::State,
    pub graph: crate::views::graph_panel::State,
    pub work: Option<Background<()>>,
    pub ready: bool,
}
impl Panels {
    fn start(session: std::sync::Arc<engine::Session>) -> Self {
        Self {
            work: Some(Background::start(move || {
                session.call_tree();
                session.shape_info();
                session.graph_history();
                let dp = session.dp();
                for c in dp.dp_candidates() {
                    dp.read_steps(&session, c);
                    dp.cone(&session, c);
                }
            })),
            ..Self::default()
        }
    }
}
pub struct AppState {
    pub panels: Panels,
    pub chips: crate::views::dp_panel::ChipStore,
    pub settings: Settings,
    pub source: String,
    pub lang: Lang,
    pub path: Option<PathBuf>,
    pub run: RunState,
    pub player: Player,
    pub elapsed: Elapsed,
    pub frames: Frames,
    pub env: Option<EnvStatus>,
    pub palette: Option<Palette>,
    pub help: bool,
    pub focus: bool,
    pub error: Option<String>,
    pub cold: bool,
    pub recorded: Option<Instant>,
    /// When the worker finished opening the session (index + first model).
    pub indexed: Option<Instant>,
    pub started: Option<Instant>,
    pub rendered: bool,
    pub automated: bool,
    generation: Generation,
    token: CancelToken,
    worker: Worker,
}
const SAMPLE: &str = r#"#include <iostream>

int main() {
    int value = 7;
    int* pointer = &value;
    *pointer += 5;
    std::cout << value << '\n';
    return 0;
}
"#;
impl AppState {
    pub fn new(ctx: &Context, automated: bool) -> Self {
        let settings = if automated {
            Settings::default()
        } else {
            Settings::path()
                .as_deref()
                .map(Settings::load)
                .unwrap_or_default()
        };
        let worker = Worker::new(ctx.clone());
        let _ = worker.tx.send(Job::Check);
        Self {
            panels: Panels::default(),
            chips: crate::views::dp_panel::ChipStore::open(automated),
            settings,
            worker,
            source: SAMPLE.into(),
            lang: Lang::Cpp,
            path: None,
            run: RunState::Idle,
            player: Player::default(),
            elapsed: Elapsed::default(),
            frames: Frames::default(),
            env: None,
            palette: None,
            help: false,
            focus: true,
            error: None,
            cold: false,
            recorded: None,
            indexed: None,
            started: None,
            rendered: false,
            automated,
            generation: Generation::default(),
            token: CancelToken::new(),
        }
    }
    pub fn persist(&mut self) {
        if !self.automated {
            if let Some(p) = Settings::path() {
                if let Err(e) = self.settings.save(&p) {
                    self.error = Some(format!("Could not save settings · {e}"))
                }
            }
        }
    }
    pub fn retry(&mut self) {
        self.env = None;
        let _ = self.worker.tx.send(Job::Check);
    }
    pub fn trace(&self) -> bool {
        matches!(self.run, RunState::Ready(_))
    }
    pub fn editable(&self) -> bool {
        !self.trace() && !self.run.busy()
    }
    pub fn poll(&mut self, ctx: &Context) {
        while let Ok(reply) = self.worker.rx.try_recv() {
            match reply {
                Reply::Environment(status) => self.env = Some(status),
                Reply::Event(id, event, t) if self.generation.accepts(id) => {
                    if matches!(event, RunEvent::Recorded(_)) {
                        self.recorded = Some(t)
                    }
                    if matches!(event, RunEvent::Indexed(_)) {
                        self.indexed = Some(t)
                    }
                    self.dispatch(event);
                }
                _ => {}
            }
        }
        if let Some(work) = self.panels.work.as_mut() {
            if work.poll().is_some() {
                self.panels.ready = true;
                self.panels.work = None;
            } else if !work.failed {
                ctx.request_repaint_after(Duration::from_millis(16));
            }
        }
        if self.run.busy() {
            ctx.request_repaint_after(Duration::from_millis(60))
        }
    }
    pub fn dispatch(&mut self, event: RunEvent) {
        let (s, effects) = reduce(&self.run, event);
        self.run = s;
        for effect in effects {
            match effect {
                Effect::Cancel => {
                    self.token.cancel();
                    self.generation.cancel()
                }
                Effect::StartRecord(req) => {
                    self.error = None;
                    self.recorded = None;
                    self.indexed = None;
                    self.focus = false;
                    self.frames = Frames::default();
                    let t = Instant::now();
                    self.started = Some(t);
                    self.elapsed.start(t);
                    self.token = CancelToken::new();
                    let _ = self.worker.tx.send(Job::Record(
                        self.generation.begin(),
                        self.token.clone(),
                        req,
                        self.cold,
                    ));
                }
                Effect::StartIndex(r) => {
                    let _ = self.worker.tx.send(Job::Index(
                        self.generation.0,
                        self.token.clone(),
                        r,
                        self.cold,
                    ));
                }
                Effect::EnterTrace => {
                    self.elapsed.stop(Instant::now());
                    self.generation.cancel();
                    let s = self.run.session().unwrap();
                    self.panels = Panels::start(s.clone());
                    self.player.set_trace((0..s.rows()).map(|i| s.row(i).line));
                }
                Effect::EnterEdit => {
                    self.elapsed.stop(Instant::now());
                    self.generation.cancel();
                    self.panels = Panels::default();
                    self.player.set_trace(std::iter::empty());
                    self.frames = Frames::default();
                    self.focus = true;
                    if matches!(self.run, RunState::Failed(_)) {
                        self.retry()
                    }
                }
            }
        }
    }
    pub fn act(&mut self, a: Action) {
        use Action::*;
        match a {
            Visualize if !self.source.trim().is_empty() => {
                self.dispatch(RunEvent::Visualize(RecordRequest {
                    src: self.source.clone(),
                    lang: self.lang,
                    stdin: String::new(),
                }))
            }
            Stop => self.dispatch(RunEvent::Esc),
            TogglePalette if self.palette.is_none() => {
                self.palette = Some(Palette {
                    focus: true,
                    ..Default::default()
                })
            }
            TogglePalette | ClosePalette => {
                self.palette = None;
                self.focus = self.editable() && !self.help;
            }
            ToggleHelp | CloseHelp => {
                self.help = !self.help;
                self.focus = self.editable() && !self.help;
            }
            ToggleTree => {
                self.panels.view = if self.panels.view == View::Calls {
                    View::Memory
                } else {
                    View::Calls
                }
            }
            CloseHeap => self.panels.heap = None,
            Prev => self.player.prev(),
            Next | NextHit => self.player.next_breakpoint(),
            First => self.player.first(),
            Last => self.player.last(),
            PrevHit => self.player.prev_breakpoint(),
            _ => {}
        }
    }
    pub fn command(&mut self, id: &str, jump: Option<usize>) {
        self.act(Action::ClosePalette);
        if let Some(n) = jump {
            self.player.goto(n);
            return;
        }
        self.settings.remember(id);
        match id {
            "font-S" => self.settings.font_size = FontSize::S,
            "font-M" => self.settings.font_size = FontSize::M,
            "font-L" => self.settings.font_size = FontSize::L,
            "ln-rel" => self.settings.line_numbers = LineNumbers::Relative,
            "ln-abs" => self.settings.line_numbers = LineNumbers::Absolute,
            "clear-bp" => self.player.clear(),
            "show-memory" => self.panels.view = View::Memory,
            "toggle-tree" => self.act(Action::ToggleTree),
            "show-graph" => self.panels.view = View::Graph,
            "show-shapes" => self.panels.view = View::Shapes,
            "show-heap" => self.panels.view = View::Heap,
            "show-dp" => self.panels.view = View::Dp,
            "call-log" => self.panels.view = View::Log,
            "help" => self.act(Action::ToggleHelp),
            "visualize" => self.act(Action::Visualize),
            "stop" => self.act(Action::Stop),
            "first" => self.act(Action::First),
            "last" => self.act(Action::Last),
            "prev" => self.act(Action::Prev),
            "next" => self.act(Action::Next),
            "prev-hit" => self.act(Action::PrevHit),
            "next-hit" => self.act(Action::NextHit),
            _ => {}
        }
        self.persist()
    }
}
impl Drop for AppState {
    fn drop(&mut self) {
        self.token.cancel()
    }
}
