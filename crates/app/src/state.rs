use crate::{
    files::Intent,
    frames::Frames,
    keymap::Action,
    player::{Elapsed, Player, Until},
    run::*,
    settings::{FontSize, LineNumbers, Settings, ThemeChoice},
};
use eframe::egui::Context;
use engine::analysis::Stop;
use runner::{CancelToken, EnvStatus, Lang, RecordRequest, WallLimit};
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
/// A file dialog asked for by the menu or the palette; the frame loop
/// shows it (it blocks, and tests must never open one).
#[derive(Clone, Debug, PartialEq)]
pub enum FileRequest {
    Open,
    /// Ask where to save.
    Save,
    /// The same, then go on with what was put off for it.
    SaveThen(Intent),
}
#[derive(Default)]
pub struct Palette {
    pub query: String,
    pub selection: usize,
    pub focus: bool,
    /// The row under the pointer, so that only entering a row selects it.
    pub hover: Option<usize>,
    /// Where the pointer was last frame (`None` before the first frame):
    /// only a pointer that moves selects a row.
    pub pointer: Option<Option<eframe::egui::Pos2>>,
}
/// A detached build can finish after the user stops. Dropping the receiver
/// discards its result and never joins a worker on the UI thread. It also
/// tells the build that nobody waits for it any more.
pub struct Background<T> {
    rx: std::sync::mpsc::Receiver<T>,
    stop: Stop,
    value: Option<T>,
    pub failed: bool,
}
impl<T: Send + 'static> Background<T> {
    pub fn start(build: impl FnOnce() -> T + Send + 'static) -> Self {
        Self::stoppable(move |_| Some(build()))
    }
    /// A build that looks at the flag now and then, and gives up with `None`
    /// once it is set.
    pub fn stoppable(build: impl FnOnce(&Stop) -> Option<T> + Send + 'static) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let stop = Stop::default();
        let flag = stop.clone();
        std::thread::spawn(move || {
            if let Some(value) = build(&flag) {
                let _ = tx.send(value);
            }
        });
        Self {
            rx,
            stop,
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
impl<T> Drop for Background<T> {
    fn drop(&mut self) {
        self.stop.set()
    }
}

/// The site's top-level panel tabs (`App.tsx` `tab`): Memory, Call Tree,
/// and Graph when the program is graph-shaped. Shapes, DP tables and the
/// priority-queue tree live inside Memory, as on the site.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum View {
    #[default]
    Memory,
    CallTree,
    Graph,
}
/// The Call Tree tab's `tree | log` sub-tabs (`App.tsx` `treeMode`).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum TreeMode {
    #[default]
    Tree,
    Log,
}
/// What the background pass found that the tabs need.
#[derive(Clone, Copy, Default, Debug)]
pub struct Found {
    /// `graphAvailable`: a confirmed pointer tree, list or trie, or graph
    /// content (a heap, or a matrix or edge list in graph-reading code) at
    /// any step.
    pub graph: bool,
    /// `callTree.hasRecursion`.
    pub recursion: bool,
}
/// `graphAvailable` from `App.tsx`, over the whole trace.
pub fn graph_available(session: &engine::Session) -> bool {
    if !session.as_site() {
        return !session.graph_subject().is_none();
    }
    use engine::analysis::shapes::ShapeKind;
    if session
        .shape_info()
        .confirmed
        .values()
        .any(|k| matches!(k, ShapeKind::Tree | ShapeKind::List | ShapeKind::Trie))
    {
        return true;
    }
    session.graph_history().content()
}
/// What the tabs say about analyses that are not in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Notice {
    Analysing,
    Failed,
}
/// How long analyses run before the tabs mention it: most are done sooner,
/// and a word that only flashes up tells nobody anything.
const NOTICE_AFTER: Duration = Duration::from_millis(300);
#[derive(Default)]
pub struct Panels {
    pub view: View,
    pub tree_mode: TreeMode,
    /// `treeSeen`: the Call Tree tab has been opened this trace, which
    /// clears its recursion dot.
    pub tree_seen: bool,
    pub found: Found,
    pub calls: crate::views::call_tree::State,
    /// The step the shape selection was made on.
    pub shape_step: Option<usize>,
    pub graph: crate::views::graph_panel::State,
    pub work: Option<Background<Found>>,
    /// Brings `has_recursion` once the call tree is built, long before the
    /// rest of `work`.
    pub early: Option<std::sync::mpsc::Receiver<bool>>,
    /// The call tree is built. Before this nothing here may ask the session
    /// for it: that would build it on the UI thread.
    pub calls_ready: bool,
    /// The same for the shapes, the graph history and the DP tables.
    pub ready: bool,
    /// When `analyse` started.
    pub began: Option<Instant>,
}
impl Panels {
    /// Starts the whole-trace analyses, which need the finished run: the
    /// call tree first, as it takes the least. What the user has opened or
    /// dragged stays.
    fn analyse(&mut self, session: std::sync::Arc<engine::Session>) {
        let (early, arrived) = std::sync::mpsc::channel();
        self.early = Some(arrived);
        self.began = Some(Instant::now());
        self.work = Some(Background::stoppable(move |stop| {
            let recursion = session.analyse_calls(stop)?.has_recursion;
            let _ = early.send(recursion);
            session.analyse_rest(stop)?;
            Some(Found {
                graph: graph_available(&session),
                recursion,
            })
        }));
    }
    /// Takes what the analyses have found by now.
    fn poll(&mut self, ctx: &Context) {
        // Asked before `early`: once the work has ended, however it did, a
        // tree it announced is there to take. No later frame may come.
        let found = self.work.as_mut().and_then(|w| w.poll().copied());
        if let Some(recursion) = self.early.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.found.recursion = recursion;
            self.calls_ready = true;
            self.early = None;
        }
        if let Some(found) = found {
            self.found = found;
            self.calls_ready = true;
            self.ready = true;
            self.work = None;
        } else if self.work.as_ref().is_some_and(|w| !w.failed) {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }
    /// What to say about the analyses at `now`, if anything.
    pub fn notice(&self, now: Instant) -> Option<Notice> {
        let work = self.work.as_ref().filter(|_| !self.ready)?;
        if work.failed {
            return Some(Notice::Failed);
        }
        let waited = now.duration_since(self.began?);
        (waited >= NOTICE_AFTER).then_some(Notice::Analysing)
    }
    /// `openTab`: switches the panel; opening Call Tree clears its dot.
    pub fn open(&mut self, view: View) {
        if view == View::Graph && !self.found.graph {
            return;
        }
        self.view = view;
        if view == View::CallTree {
            self.tree_seen = true
        }
    }
    /// The tabs the strip shows, in order.
    pub fn tabs(&self) -> Vec<View> {
        let mut tabs = vec![View::Memory, View::CallTree];
        if self.found.graph {
            tabs.push(View::Graph)
        }
        tabs
    }
    /// Whether Call Tree carries its yellow dot (`tab-dot`).
    pub fn tree_dot(&self) -> bool {
        self.found.recursion && !self.tree_seen
    }
}
/// The settings file, and what it holds. No file under automation: tests and
/// screenshots neither read nor write the user's.
struct Store {
    path: Option<PathBuf>,
    saved: Settings,
    /// The window's size and since when it has had it.
    window: Option<([f32; 2], Instant)>,
}
/// How long a window keeps its size before it is written down.
const SETTLED: Duration = Duration::from_millis(500);
pub struct AppState {
    pub panels: Panels,
    /// Off except under `--dump-scene`.
    pub scene: crate::scene::SceneRecorder,
    /// Changed at will: [`AppState::autosave`] writes what differs.
    pub settings: Settings,
    store: Store,
    pub source: String,
    /// What the program reads while it runs.
    pub stdin: String,
    pub lang: Lang,
    /// The program as its file has it (or as it was before any change).
    pub saved: String,
    pub path: Option<PathBuf>,
    /// How that file ends its lines.
    pub(crate) form: crate::files::Form,
    /// The name to suggest for a program that is no file yet.
    pub suggested: Option<&'static str>,
    /// The editor holds another program than in the last frame.
    pub replaced: bool,
    /// What waits for a decision about unsaved changes.
    pub ask: Option<Intent>,
    /// When the clipboard was asked for.
    pub(crate) pasting: Option<Instant>,
    /// The user is leaving, whatever is unsaved.
    pub quitting: bool,
    /// A place in the source to show: line and column, as the compiler
    /// counts them.
    pub reveal: Option<(u32, Option<u32>)>,
    /// The compiler's own words instead of the list of errors.
    pub raw_errors: bool,
    /// The errors of the last run, while the program is being corrected.
    pub old_errors: Option<std::sync::Arc<runner::CompileError>>,
    /// The values of the code under the pointer.
    pub hover: crate::hover::Hover,
    pub(crate) ctx: Context,
    pub run: RunState,
    pub player: Player,
    pub elapsed: Elapsed,
    pub frames: Frames,
    /// Where a big output wraps, for the run on screen.
    pub output: crate::output_rows::OutputRows,
    pub env: Option<EnvStatus>,
    pub palette: Option<Palette>,
    pub file_request: Option<FileRequest>,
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
    /// The window has the menus: this system has no menu bar of its own.
    pub window_menus: bool,
    /// When the editor last changed; cleared once record-ahead fires.
    pub last_edit: Option<Instant>,
    /// The background recording of the editor's contents (see `run`).
    pub spec: Option<Speculation>,
    /// The in-flight speculative job: its id, cancel token and wall limit.
    spec_job: Option<(u64, CancelToken, WallLimit)>,
    /// An adopted speculation's id and the run generation it became.
    adopted: Option<(u64, u64)>,
    /// The steps a speculation still running has so far.
    spec_live: Option<(u64, std::sync::Arc<engine::Session>)>,
    /// The warm container's recorder image id, once known.
    image: Option<String>,
    generation: Generation,
    token: CancelToken,
    worker: Worker,
}
const SAMPLE_C: &str = r#"#include <stdio.h>

int main(void) {
    int value = 7;
    int *pointer = &value;
    *pointer += 5;
    printf("%d\n", value);
    return 0;
}
"#;
/// What the editor starts with.
pub fn sample(lang: Lang) -> &'static str {
    match lang {
        Lang::C => SAMPLE_C,
        Lang::Cpp => SAMPLE,
    }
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
        let store = if automated { None } else { Settings::path() };
        Self::with_store(ctx, automated, store)
    }
    /// [`new`](Self::new) with its settings in the file at `store`.
    pub fn with_store(ctx: &Context, automated: bool, store: Option<PathBuf>) -> Self {
        // Here rather than in `main`, so every context the views draw in
        // (tests included) has the named weight families they use.
        ctx.set_fonts(crate::theme::fonts());
        // Cmd/Ctrl +, − and 0 step the font size setting (`Action::Font*`),
        // not egui's whole-UI zoom.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let settings = store.as_deref().map(Settings::load).unwrap_or_default();
        let lang = settings.language.into();
        let worker = Worker::new(ctx.clone());
        let _ = worker.tx.send(Job::Check);
        let mut state = Self {
            panels: Panels::default(),
            scene: crate::scene::SceneRecorder::off(),
            store: Store {
                path: store,
                saved: settings.clone(),
                window: None,
            },
            settings,
            worker,
            source: sample(lang).into(),
            stdin: String::new(),
            lang,
            saved: sample(lang).into(),
            path: None,
            form: Default::default(),
            suggested: None,
            replaced: false,
            ask: None,
            pasting: None,
            quitting: false,
            reveal: None,
            raw_errors: false,
            old_errors: None,
            hover: Default::default(),
            ctx: ctx.clone(),
            run: RunState::Idle,
            player: Player::default(),
            elapsed: Elapsed::default(),
            frames: Frames::default(),
            output: Default::default(),
            env: None,
            palette: None,
            file_request: None,
            help: false,
            focus: true,
            error: None,
            cold: false,
            recorded: None,
            indexed: None,
            started: None,
            rendered: false,
            automated,
            window_menus: !crate::keymap::MAC,
            last_edit: None,
            spec: None,
            spec_job: None,
            adopted: None,
            spec_live: None,
            image: None,
            generation: Generation::default(),
            token: CancelToken::new(),
        };
        state.recover();
        state
    }
    /// Notes the window's size, unless it fills the screen.
    pub fn window(&mut self, ctx: &Context) {
        let (size, full) = ctx.input(|i| {
            let v = i.viewport();
            let full = v.fullscreen == Some(true) || v.maximized == Some(true);
            (v.inner_rect.map(|r| [r.width(), r.height()]), full)
        });
        let Some(size) = size.filter(|_| !full) else {
            self.store.window = None;
            return;
        };
        match self.store.window {
            Some((s, since)) if s == size => {
                if since.elapsed() >= SETTLED {
                    self.settings.window = Some(size)
                }
            }
            _ => {
                self.store.window = Some((size, Instant::now()));
                ctx.request_repaint_after(SETTLED)
            }
        }
    }
    pub(crate) fn settings_file(&self) -> Option<&std::path::Path> {
        self.store.path.as_deref()
    }
    /// Writes the settings if they changed. A drag is written when it ends.
    pub fn autosave(&mut self, ctx: &Context) {
        if !ctx.input(|i| i.pointer.any_down()) {
            self.save_settings()
        }
    }
    fn save_settings(&mut self) {
        self.settings.language = self.lang.into();
        if self.settings == self.store.saved {
            return;
        }
        // Also when that fails: said once, not every frame.
        self.store.saved = self.settings.clone();
        if let Some(p) = &self.store.path {
            if let Err(e) = self.settings.save(p) {
                self.error = Some(format!("Could not save settings · {e}"))
            }
        }
    }
    pub fn retry(&mut self) {
        self.env = None;
        let _ = self.worker.tx.send(Job::Check);
    }
    pub fn trace(&self) -> bool {
        self.run.session().is_some()
    }
    /// Whether something is open over the window, which then takes no input.
    pub fn overlay(&self) -> bool {
        self.palette.is_some() || self.help || self.ask.is_some()
    }
    pub fn editable(&self) -> bool {
        !self.trace() && !self.run.busy()
    }
    /// The editor's program, as Visualize and record-ahead run it.
    pub fn request(&self) -> RecordRequest {
        RecordRequest {
            src: self.source.clone(),
            lang: self.lang,
            stdin: self.stdin.clone(),
            limits: self.settings.limits(),
        }
    }
    pub fn poll(&mut self, ctx: &Context) {
        // Before the replies: a run's last snapshot is older than its end.
        let newest = self.worker.newest.lock().unwrap().take();
        match newest {
            Some((Owner::Run(id), s)) if self.generation.accepts(id) => {
                self.dispatch(RunEvent::Snapshot(s))
            }
            Some((Owner::Spec(id), s)) => match self.adopted {
                Some((spec, generation)) if spec == id && self.generation.accepts(generation) => {
                    self.dispatch(RunEvent::Snapshot(s))
                }
                _ if self.spec_job.as_ref().is_some_and(|j| j.0 == id) => {
                    self.spec_live = Some((id, s))
                }
                _ => {}
            },
            _ => {}
        }
        while let Ok(reply) = self.worker.rx.try_recv() {
            match reply {
                Reply::Environment(status) => self.env = Some(status),
                Reply::Image(id) => self.image = Some(id),
                Reply::Spec(id, event, t) => match self.adopted {
                    // An adopted speculation reports as the user's run.
                    Some((spec, generation)) if spec == id => {
                        if self.generation.accepts(generation) {
                            // Adopted just as its short limit fired: record
                            // it for real.
                            if matches!(
                                event,
                                RunEvent::Recorded(Err(runner::RecordError::SpeculativeTimeout))
                            ) {
                                let req = self.request();
                                self.dispatch(RunEvent::Visualize(req))
                            } else {
                                self.run_event(event, t)
                            }
                        }
                    }
                    // Otherwise only its end matters, and it shows nothing.
                    _ => {
                        if let RunEvent::Recorded(result) = event {
                            if self.spec_job.as_ref().is_some_and(|j| j.0 == id) {
                                self.spec_job = None;
                                self.spec_live = None
                            }
                            self.dispatch(RunEvent::SpecFinished {
                                id,
                                ok: result.is_ok(),
                            })
                        }
                    }
                },
                Reply::Event(id, event, t) if self.generation.accepts(id) => {
                    self.run_event(event, t)
                }
                _ => {}
            }
        }
        self.panels.poll(ctx);
        if self.run.busy() {
            ctx.request_repaint_after(Duration::from_millis(60))
        }
    }
    fn run_event(&mut self, event: RunEvent, t: Instant) {
        if matches!(event, RunEvent::Recorded(_)) {
            self.recorded = Some(t)
        }
        if matches!(event, RunEvent::Indexed(_)) {
            self.indexed = Some(t)
        }
        self.dispatch(event);
    }
    /// Notes an edit, for record-ahead's pause timer.
    /// Keeps the list of errors through an edit that made `before` what the
    /// source is now, each at the line it has moved to.
    pub fn keep_errors(&mut self, before: &str) {
        let errors = match &self.run {
            RunState::CompileError(e) => Some(e.clone()),
            _ => self.old_errors.take(),
        };
        let Some(mut errors) = errors else { return };
        let count = |s: &str| s.split('\n').count() as i64;
        let moved = count(&self.source) - count(before);
        if moved != 0 {
            let same = |(a, b): &(&str, &str)| a == b;
            let edited = before.split('\n').zip(self.source.split('\n'));
            let edited = edited.take_while(same).count() as u32 + 1;
            let to = |line: &mut Option<u32>| {
                if let Some(l) = line.as_mut().filter(|l| **l >= edited) {
                    *l = (*l as i64 + moved).max(edited as i64) as u32
                }
            };
            let e = std::sync::Arc::make_mut(&mut errors);
            for d in &mut e.diagnostics {
                to(&mut d.line);
                d.notes.iter_mut().for_each(|n| to(&mut n.line))
            }
        }
        self.old_errors = Some(errors)
    }
    pub fn edited(&mut self) {
        self.last_edit = Some(Instant::now());
        self.dispatch(RunEvent::Edited);
    }
    /// Records the editor's contents in the background once it has been
    /// still for the record-ahead delay. Called every frame; shows nothing.
    pub fn speculate(&mut self, ctx: &Context) {
        let (Some(delay), Some(last), Some(image)) = (
            self.settings.speculation_delay(),
            self.last_edit,
            self.image.clone(),
        ) else {
            return;
        };
        if self.env != Some(EnvStatus::Ready)
            || !speculation_allowed(&self.run)
            || self.source.trim().is_empty()
        {
            return;
        }
        let now = Instant::now();
        if !due(last, now, delay) {
            ctx.request_repaint_after(delay - now.duration_since(last));
            return;
        }
        self.last_edit = None;
        let req = self.request();
        let key = runner::run_key_for(&req, &image);
        let cached = runner::is_cached(&key);
        self.dispatch(RunEvent::SpeculateDue { req, key, cached });
    }
    /// Turns record-ahead off: drops any speculation in flight.
    fn stop_speculating(&mut self) {
        if let Some((_, token, _)) = self.spec_job.take() {
            token.cancel()
        }
        self.spec_live = None;
        // Keep the id (never reused), drop the key.
        self.spec = self.spec.take().map(|s| Speculation {
            key: String::new(),
            done: true,
            ..s
        });
        self.last_edit = None;
    }
    fn begin_run(&mut self) {
        self.old_errors = None;
        self.raw_errors = false;
        self.error = None;
        self.recorded = None;
        self.indexed = None;
        self.focus = false;
        // Ends the last run's analyses: they would slow this one down.
        self.panels = Panels::default();
        self.frames = Frames::default();
        self.output = Default::default();
        let t = Instant::now();
        self.started = Some(t);
        self.elapsed.start(t);
        self.last_edit = None;
    }
    pub fn dispatch(&mut self, event: RunEvent) {
        let image = self.image.clone().unwrap_or_default();
        let shown = self.run.session().cloned();
        let (s, spec, effects) = reduce_with_spec(&self.spec, &self.run, event, &image);
        self.run = s;
        self.spec = spec;
        let mut adopted = None;
        for effect in effects {
            match effect {
                Effect::Cancel => {
                    self.token.cancel();
                    self.generation.cancel()
                }
                Effect::StartRecord(req) => {
                    self.begin_run();
                    self.adopted = None;
                    self.token = CancelToken::new();
                    let _ = self.worker.tx.send(Job::Record(
                        self.generation.begin(),
                        self.token.clone(),
                        req,
                        self.cold,
                    ));
                }
                Effect::StartSpeculate(id, req) => {
                    self.spec_live = None;
                    let token = CancelToken::new();
                    let wall = WallLimit::new(SPECULATIVE_WALL);
                    self.spec_job = Some((id, token.clone(), wall.clone()));
                    let _ = self.worker.tx.send(Job::Speculate(id, token, req, wall));
                }
                Effect::CancelSpeculate(id) => {
                    if let Some((_, token, _)) = self.spec_job.take_if(|j| j.0 == id) {
                        token.cancel()
                    }
                    self.spec_live = None
                }
                Effect::Adopt(id) => {
                    self.begin_run();
                    if let Some((_, token, wall)) = self.spec_job.take_if(|j| j.0 == id) {
                        wall.lift();
                        self.token = token;
                    }
                    self.adopted = Some((id, self.generation.begin()));
                    adopted = self.spec_live.take_if(|l| l.0 == id);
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
                    self.adopted = None;
                    self.elapsed.stop(Instant::now());
                    self.generation.cancel();
                    let s = self.run.session().unwrap();
                    self.panels = Panels::default();
                    self.panels.analyse(s.clone());
                    self.player.set_trace((0..s.rows()).map(|i| s.row(i).line));
                }
                Effect::EnterLive => {
                    let s = self.run.session().unwrap();
                    self.panels = Panels::default();
                    self.player.begin_live((0..s.rows()).map(|i| s.row(i).line));
                }
                Effect::Extend => {
                    let s = self.run.session().unwrap();
                    extend(&mut self.player, s);
                }
                Effect::FinishLive => {
                    self.adopted = None;
                    self.elapsed.stop(Instant::now());
                    self.generation.cancel();
                    let s = self.run.session().unwrap();
                    extend(&mut self.player, s);
                    self.player.finish(s.rows());
                    self.panels.analyse(s.clone());
                }
                Effect::StopRecording => self.token.stop(runner::StopReason::User),
                Effect::Report(message) => self.error = Some(message),
                Effect::EnterEdit => {
                    self.adopted = None;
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
        // Freeing a long run takes longer than a frame may.
        if let Some(old) = shown.filter(|s| s.rows() > 10_000) {
            if !self
                .run
                .session()
                .is_some_and(|s| std::sync::Arc::ptr_eq(s, &old))
            {
                std::thread::spawn(move || drop(old));
            }
        }
        // What the adopted run has recorded is on screen at once.
        if let Some((_, s)) = adopted {
            self.dispatch(RunEvent::Snapshot(s))
        }
    }
    pub fn act(&mut self, a: Action) {
        use Action::*;
        match a {
            Visualize if !self.source.trim().is_empty() => {
                let req = self.request();
                self.dispatch(RunEvent::Visualize(req))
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
            // `toggleTree`: Memory opens Call Tree; any other tab (Call
            // Tree or Graph) returns to Memory.
            ToggleTree => self.panels.open(if self.panels.view == View::Memory {
                View::CallTree
            } else {
                View::Memory
            }),
            FontBigger | FontSmaller | FontReset => {
                let f = self.settings.font_size;
                self.settings.font_size = match a {
                    FontBigger => f.bigger(),
                    FontSmaller => f.smaller(),
                    _ => FontSize::M,
                };
            }
            Prev => self.player.prev(),
            Next => self.player.next(),
            Over | Out => {
                if let Some(session) = self.run.session() {
                    let until = if a == Over { Until::Over } else { Until::Out };
                    let to = landing(session, until, self.player.index);
                    self.player.run(until, to)
                }
            }
            NextHit => self.player.next_breakpoint(),
            First => self.player.first(),
            Last => self.player.last(),
            PrevHit => self.player.prev_breakpoint(),
            _ => {}
        }
    }
    /// Runs a palette command: closes the palette, remembers the command
    /// as recent, then does what it names.
    pub fn command(&mut self, id: &str, jump: Option<usize>) {
        self.act(Action::ClosePalette);
        if let Some(n) = jump {
            self.player.goto(n);
            return;
        }
        self.settings.remember(id);
        self.perform(id);
    }
    /// Runs a menu bar item: the same action as the palette command of that
    /// id, without touching the palette or its recents. `palette` toggles it.
    pub fn menu(&mut self, id: &str) {
        // A question on screen is answered first.
        if self.ask.is_some() {
            return;
        }
        match id {
            "palette" => self.act(Action::TogglePalette),
            "index-marks" => self.settings.index_marks = !self.settings.index_marks,
            "internals" => self.settings.show_internals = !self.settings.show_internals,
            "help" => self.act(Action::ToggleHelp),
            _ => self.perform(id),
        }
    }
    fn perform(&mut self, id: &str) {
        match id {
            "open" => self.intend(Intent::Open),
            "paste" => self.intend(Intent::Paste),
            "save" => self.save(),
            "save-as" => self.file_request = Some(FileRequest::Save),
            "quit" => self.intend(Intent::Quit),
            "lang-c" | "lang-cpp" if self.editable() => {
                let lang = if id == "lang-c" { Lang::C } else { Lang::Cpp };
                if self.lang != lang {
                    // The program it starts with is there in both.
                    if self.source == sample(self.lang) && self.path.is_none() {
                        self.source = sample(lang).into();
                        self.saved = self.source.clone()
                    }
                    self.lang = lang;
                    self.run = RunState::Idle;
                    self.edited();
                }
            }
            "font-bigger" => self.act(Action::FontBigger),
            "font-smaller" => self.act(Action::FontSmaller),
            "font-reset" => self.act(Action::FontReset),
            "font-S" => self.settings.font_size = FontSize::S,
            "font-M" => self.settings.font_size = FontSize::M,
            "font-L" => self.settings.font_size = FontSize::L,
            "ln-rel" => self.settings.line_numbers = LineNumbers::Relative,
            "theme-dark" => self.settings.theme = ThemeChoice::Dark,
            "theme-light" => self.settings.theme = ThemeChoice::Light,
            "theme-system" => self.settings.theme = ThemeChoice::System,
            "ln-abs" => self.settings.line_numbers = LineNumbers::Absolute,
            "clear-bp" => self.player.clear(),
            "show-memory" => self.panels.open(View::Memory),
            "toggle-tree" => self.act(Action::ToggleTree),
            "show-graph" => self.panels.open(View::Graph),
            "call-log" => {
                self.panels.open(View::CallTree);
                self.panels.tree_mode = TreeMode::Log
            }
            "record-ahead" => {
                self.settings.record_ahead = !self.settings.record_ahead;
                if !self.settings.record_ahead {
                    self.stop_speculating()
                }
            }
            "help" => self.act(Action::ToggleHelp),
            "visualize" => self.act(Action::Visualize),
            "stop" => self.act(Action::Stop),
            "first" => self.act(Action::First),
            "last" => self.act(Action::Last),
            "prev" => self.act(Action::Prev),
            "next" => self.act(Action::Next),
            "over" => self.act(Action::Over),
            "out" => self.act(Action::Out),
            "prev-hit" => self.act(Action::PrevHit),
            "next-hit" => self.act(Action::NextHit),
            _ => {}
        }
    }
}
/// Where stepping over or out of the call at `step` lands, as far as it is
/// recorded.
fn landing(session: &engine::Session, until: Until, step: usize) -> Option<usize> {
    match until {
        Until::Over => session.step_over(step),
        Until::Out => session.step_out(step),
        Until::Breakpoint => None,
    }
}
/// The live run on screen has more steps.
fn extend(player: &mut Player, session: &engine::Session) {
    let landed = player
        .waiting()
        .and_then(|until| landing(session, until, player.index));
    let more = (player.len..session.rows()).map(|i| session.row(i).line);
    player.extend_to(more, landed)
}
impl Drop for AppState {
    fn drop(&mut self) {
        self.save_settings();
        self.token.cancel();
        self.stop_speculating()
    }
}
