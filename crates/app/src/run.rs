//! Run transitions are independent of Docker and of the window event loop.
use crate::live::{follow, Feed};
use engine::{Session, SessionError};
use runner::{
    CancelToken, EnvStatus, Phase, RecordError, RecordRequest, Recording, WallLimit, WarmContainer,
};
use std::{
    sync::{mpsc, Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

#[derive(Default, Clone)]
pub enum RunState {
    #[default]
    Idle,
    Compiling,
    Recording,
    Indexing,
    /// Still recording, with the steps so far on screen. `stopping`: the
    /// user has asked to keep just those.
    Streaming {
        session: Arc<Session>,
        stopping: bool,
    },
    Ready(Arc<Session>),
    CompileError {
        message: String,
        line: Option<u32>,
    },
    Failed(String),
    Cancelled,
}
impl RunState {
    /// Running with nothing to show yet.
    pub fn busy(&self) -> bool {
        matches!(self, Self::Compiling | Self::Recording | Self::Indexing)
    }
    /// Running with its first steps on screen.
    pub fn live(&self) -> bool {
        matches!(self, Self::Streaming { .. })
    }
    /// Not over yet, whether or not there is something to show.
    pub fn running(&self) -> bool {
        self.busy() || self.live()
    }
    pub fn session(&self) -> Option<&Arc<Session>> {
        match self {
            Self::Ready(s) | Self::Streaming { session: s, .. } => Some(s),
            _ => None,
        }
    }
    pub fn stage(&self) -> &'static str {
        match self {
            Self::Compiling => "Compiling",
            Self::Recording => "Recording",
            Self::Indexing => "Indexing",
            Self::Cancelled => "Cancelled",
            Self::Streaming { .. } => "Recording",
            Self::Ready(_) => "Playback",
            Self::CompileError { .. } => "Compile error",
            Self::Failed(_) => "Run failed",
            Self::Idle => "Editor",
        }
    }
}
pub enum RunEvent {
    Visualize(RecordRequest),
    Esc,
    Progress(Phase),
    /// The steps recorded so far.
    Snapshot(Arc<Session>),
    Recorded(Result<Recording, RecordError>),
    Indexed(Result<Arc<Session>, SessionError>),
    /// The editor has been still for the record-ahead delay. `key` is
    /// `req`'s run key; `cached` whether the run cache already holds it.
    SpeculateDue {
        req: RecordRequest,
        key: String,
        cached: bool,
    },
    /// The editor's contents changed.
    Edited,
    /// The speculative run `id` finished (`ok`: it produced a recording,
    /// a compile error included).
    SpecFinished {
        id: u64,
        ok: bool,
    },
}
#[derive(Debug)]
pub enum Effect {
    StartRecord(RecordRequest),
    Cancel,
    StartIndex(Recording),
    EnterTrace,
    EnterEdit,
    /// Show the first steps of an unfinished run.
    EnterLive,
    /// The unfinished run has more steps.
    Extend,
    /// The run on screen is complete.
    FinishLive,
    /// End the recording and keep its steps.
    StopRecording,
    /// Say what went wrong without leaving the steps on screen.
    Report(String),
    /// Record `req` in the background as speculation `id`.
    StartSpeculate(u64, RecordRequest),
    CancelSpeculate(u64),
    /// Make speculation `id` the user's run: lift its wall limit and show
    /// its progress and result as a normal run's.
    Adopt(u64),
}

/// The one background recording of the editor's contents, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Speculation {
    pub key: String,
    pub id: u64,
    /// Finished (recorded, failed or adopted): never adopted again, and
    /// its key never speculated again.
    pub done: bool,
}

/// The wall limit of a speculative run (lifted if Visualize adopts it).
pub const SPECULATIVE_WALL: Duration = Duration::from_secs(15);

/// Whether the editor has been still for `delay` since `last_edit`.
pub fn due(last_edit: Instant, now: Instant, delay: Duration) -> bool {
    now.saturating_duration_since(last_edit) >= delay
}

/// Speculation only runs while editing: not during a run or playback.
pub fn speculation_allowed(run: &RunState) -> bool {
    matches!(
        run,
        RunState::Idle | RunState::CompileError { .. } | RunState::Failed(_) | RunState::Cancelled
    )
}

/// What a cancelled speculation leaves behind: its id, so ids never
/// repeat (replies are routed by id), and no key, so the same source can
/// be speculated again.
fn cancelled(s: &Speculation) -> Option<Speculation> {
    Some(Speculation {
        key: String::new(),
        id: s.id,
        done: true,
    })
}

/// The speculation half of a transition. `image` is the recorder image id,
/// for keying a Visualize request; pure.
pub fn reduce_spec(
    spec: &Option<Speculation>,
    run: &RunState,
    event: &RunEvent,
    image: &str,
) -> (Option<Speculation>, Vec<Effect>) {
    use Effect::*;
    match event {
        RunEvent::SpeculateDue { req, key, cached } => {
            if !speculation_allowed(run) || *cached || spec.as_ref().is_some_and(|s| s.key == *key)
            {
                return (spec.clone(), vec![]);
            }
            let mut fx = vec![];
            if let Some(s) = spec.as_ref().filter(|s| !s.done) {
                fx.push(CancelSpeculate(s.id));
            }
            let id = spec.as_ref().map_or(1, |s| s.id + 1);
            fx.push(StartSpeculate(id, req.clone()));
            (
                Some(Speculation {
                    key: key.clone(),
                    id,
                    done: false,
                }),
                fx,
            )
        }
        // A new edit makes an unfinished speculation stale.
        RunEvent::Edited => match spec {
            Some(s) if !s.done => (cancelled(s), vec![CancelSpeculate(s.id)]),
            _ => (spec.clone(), vec![]),
        },
        RunEvent::SpecFinished { id, .. } => match spec {
            // A failed speculation is also done: Visualize records the key
            // for real (and shows any failure there), and the same source
            // isn't retried in the background.
            Some(s) if s.id == *id => (
                Some(Speculation {
                    done: true,
                    ..s.clone()
                }),
                vec![],
            ),
            _ => (spec.clone(), vec![]),
        },
        RunEvent::Visualize(req) => match spec {
            Some(s) if !s.done && s.key == runner::run_key_for(req, image) => (
                Some(Speculation {
                    done: true,
                    ..s.clone()
                }),
                vec![Adopt(s.id)],
            ),
            Some(s) if !s.done => (cancelled(s), vec![CancelSpeculate(s.id)]),
            _ => (spec.clone(), vec![]),
        },
        _ => (spec.clone(), vec![]),
    }
}

/// [`reduce`] with speculation: a Visualize that adopts the speculative
/// run goes straight to Recording; otherwise the speculation's effects
/// (a cancel) come before the run's.
pub fn reduce_with_spec(
    spec: &Option<Speculation>,
    run: &RunState,
    event: RunEvent,
    image: &str,
) -> (RunState, Option<Speculation>, Vec<Effect>) {
    let (spec, mut fx) = reduce_spec(spec, run, &event, image);
    if fx.iter().any(|e| matches!(e, Effect::Adopt(_))) {
        if run.running() {
            fx.insert(0, Effect::Cancel);
        }
        return (RunState::Recording, spec, fx);
    }
    let (run, more) = reduce(run, event);
    fx.extend(more);
    (run, spec, fx)
}
pub fn reduce(s: &RunState, event: RunEvent) -> (RunState, Vec<Effect>) {
    use Effect::*;
    use RunEvent::*;
    match event {
        Visualize(req) => {
            let mut v = vec![];
            if s.running() {
                v.push(Cancel)
            }
            v.push(StartRecord(req));
            (RunState::Compiling, v)
        }
        // The first Esc keeps the steps recorded so far; the next one drops
        // them.
        Esc if matches!(
            s,
            RunState::Streaming {
                stopping: false,
                ..
            }
        ) =>
        {
            (
                RunState::Streaming {
                    session: s.session().unwrap().clone(),
                    stopping: true,
                },
                vec![StopRecording],
            )
        }
        Esc if s.running() => (RunState::Cancelled, vec![Cancel, EnterEdit]),
        Esc => (RunState::Idle, vec![EnterEdit]),
        Progress(Phase::Recording) if matches!(s, RunState::Compiling) => {
            (RunState::Recording, vec![])
        }
        Snapshot(session) => match s {
            RunState::Compiling | RunState::Recording if session.rows() > 0 => (
                RunState::Streaming {
                    session,
                    stopping: false,
                },
                vec![EnterLive],
            ),
            RunState::Streaming {
                session: old,
                stopping,
            } if session.revision() > old.revision() => (
                RunState::Streaming {
                    session,
                    stopping: *stopping,
                },
                vec![Extend],
            ),
            _ => (s.clone(), vec![]),
        },
        // The steps on screen stay until the whole log is open, and stay
        // for good if that fails.
        Recorded(Ok(r)) if s.live() => (s.clone(), vec![StartIndex(r)]),
        Recorded(Err(e)) if s.live() => (
            RunState::Ready(s.session().unwrap().clone()),
            vec![FinishLive, Report(e.to_string())],
        ),
        Indexed(result) if s.live() => match result {
            Ok(session) if session.rows() > 0 => (RunState::Ready(session), vec![FinishLive]),
            Ok(_) => (
                RunState::Ready(s.session().unwrap().clone()),
                vec![FinishLive],
            ),
            Err(e) => (
                RunState::Ready(s.session().unwrap().clone()),
                vec![FinishLive, Report(e.to_string())],
            ),
        },
        Recorded(result) if matches!(s, RunState::Compiling | RunState::Recording) => {
            match result {
                Ok(mut r) => {
                    if let Some(e) = r.compile_error.take() {
                        (
                            RunState::CompileError {
                                message: e.message,
                                line: e.line,
                            },
                            vec![EnterEdit],
                        )
                    } else {
                        (RunState::Indexing, vec![StartIndex(r)])
                    }
                }
                Err(RecordError::Cancelled) => (RunState::Cancelled, vec![EnterEdit]),
                Err(e) => (RunState::Failed(e.to_string()), vec![EnterEdit]),
            }
        }
        Indexed(result) if matches!(s, RunState::Indexing) => match result {
            Ok(session) if session.rows() > 0 => (RunState::Ready(session), vec![EnterTrace]),
            Ok(_) => (
                RunState::Failed("This program produced no execution steps.".into()),
                vec![EnterEdit],
            ),
            Err(e) => (RunState::Failed(e.to_string()), vec![EnterEdit]),
        },
        _ => (s.clone(), vec![]),
    }
}
pub fn reads_stdin(src: &str) -> bool {
    src.split(|c: char| !c.is_alphanumeric() && c != '_')
        .any(|s| matches!(s, "cin" | "scanf" | "getchar" | "fgets" | "getline"))
}
pub(crate) enum Job {
    Check,
    Record(u64, CancelToken, RecordRequest, bool),
    Index(u64, CancelToken, Recording, bool),
    /// A speculative run, tagged with its speculation id.
    Speculate(u64, CancelToken, RecordRequest, WallLimit),
}
/// Whose run a snapshot shows: the user's, or a speculation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Owner {
    Run(u64),
    Spec(u64),
}
/// The newest snapshot not taken yet. A slot, not a queue: a window that is
/// not painting must not collect them.
pub(crate) type Newest = Arc<Mutex<Option<(Owner, Arc<Session>)>>>;
pub(crate) enum Reply {
    Environment(EnvStatus),
    /// The warm container's recorder image id (for run keys).
    Image(String),
    Event(u64, RunEvent, Instant),
    /// Progress and the result of speculation `id`.
    Spec(u64, RunEvent, Instant),
}
/// Records `req`, indexing its log as it grows. No snapshot is published
/// after this returns.
fn streamed(
    w: &WarmContainer,
    req: &RecordRequest,
    cancel: &CancelToken,
    progress: &dyn Fn(Phase),
    wall: &WallLimit,
    use_cache: bool,
    publish: impl Fn(Arc<Session>) + Send,
) -> Result<Recording, RecordError> {
    let feed = Feed::default();
    thread::scope(|scope| {
        scope.spawn(|| follow(&feed, &req.src, req.limits, cancel, publish));
        /// Lets the scope end even if the recorder panics.
        struct Close<'a>(&'a Feed);
        impl Drop for Close<'_> {
            fn drop(&mut self) {
                self.0.close()
            }
        }
        let _close = Close(&feed);
        w.record_live(req, cancel, progress, wall, use_cache, &|g| feed.push(g))
    })
}
/// Serializing the jobs also makes restart wait for cancellation cleanup.
pub(crate) struct Worker {
    pub tx: mpsc::Sender<Job>,
    pub rx: mpsc::Receiver<Reply>,
    pub newest: Newest,
    /// Ends a download, which can take minutes, when the app closes.
    quit: CancelToken,
    thread: Option<thread::JoinHandle<()>>,
}
impl Worker {
    pub fn new(ctx: eframe::egui::Context) -> Self {
        let (tx, jobs) = mpsc::channel();
        let (out, rx) = mpsc::channel();
        let newest = Newest::default();
        let slot = newest.clone();
        let quit = CancelToken::new();
        let quitting = quit.clone();
        let thread = thread::spawn(move || {
            let publish = |owner, session| {
                *slot.lock().unwrap() = Some((owner, session));
                ctx.request_repaint()
            };
            let send = |reply| {
                if out.send(reply).is_ok() {
                    ctx.request_repaint()
                }
            };
            // A released app fetches its recorder image the first time.
            let prepare = || {
                let status = runner::preflight();
                if !matches!(status, EnvStatus::ImageMissing { .. })
                    || !runner::can_pull(runner::IMAGE)
                {
                    return status;
                }
                let show =
                    |done, total| send(Reply::Environment(EnvStatus::Downloading { done, total }));
                show(0, 0);
                match runner::pull(runner::IMAGE, &quitting, &show) {
                    Ok(()) => runner::preflight(),
                    Err(why) => EnvStatus::DownloadFailed(why),
                }
            };
            let mut warm = None;
            for job in jobs {
                match job {
                    Job::Check => {
                        let status = prepare();
                        if status == EnvStatus::Ready && warm.is_none() {
                            warm = WarmContainer::start().ok()
                        }
                        if let Some(w) = &warm {
                            send(Reply::Image(w.image_id().to_string()))
                        }
                        send(Reply::Environment(status));
                    }
                    Job::Record(id, cancel, req, cold) => {
                        if cancel.is_cancelled() {
                            continue;
                        }
                        let progress =
                            |p| send(Reply::Event(id, RunEvent::Progress(p), Instant::now()));
                        // Docker may have started since the last check.
                        if warm.is_none() && runner::can_pull(runner::IMAGE) {
                            send(Reply::Environment(prepare()))
                        }
                        let result = (|| {
                            if warm.is_none() {
                                let w = WarmContainer::start()?;
                                send(Reply::Image(w.image_id().to_string()));
                                warm = Some(w)
                            }
                            let w = warm.as_ref().unwrap();
                            let wall = WallLimit::default();
                            streamed(w, &req, &cancel, &progress, &wall, !cold, |s| {
                                publish(Owner::Run(id), s)
                            })
                        })();
                        if result.is_err() {
                            warm = None
                        }
                        if !cancel.is_cancelled() {
                            send(Reply::Event(id, RunEvent::Recorded(result), Instant::now()))
                        }
                    }
                    Job::Speculate(id, cancel, req, wall) => {
                        if cancel.is_cancelled() {
                            continue;
                        }
                        let progress =
                            |p| send(Reply::Spec(id, RunEvent::Progress(p), Instant::now()));
                        let result = (|| {
                            if warm.is_none() {
                                let w = WarmContainer::start()?;
                                send(Reply::Image(w.image_id().to_string()));
                                warm = Some(w)
                            }
                            let w = warm.as_ref().unwrap();
                            streamed(w, &req, &cancel, &progress, &wall, true, |s| {
                                publish(Owner::Spec(id), s)
                            })
                        })();
                        if matches!(
                            result,
                            Err(RecordError::Io(_)
                                | RecordError::Recorder { .. }
                                | RecordError::ImageMissing(_))
                        ) {
                            warm = None
                        }
                        if !cancel.is_cancelled() {
                            send(Reply::Spec(id, RunEvent::Recorded(result), Instant::now()))
                        }
                    }
                    Job::Index(id, cancel, recording, uncached) => {
                        if cancel.is_cancelled() {
                            continue;
                        }
                        let result = Session::open(&recording).map(Arc::new);
                        // Read every row here, not at the first press of Over.
                        if let Ok(s) = &result {
                            s.index_calls()
                        }
                        if uncached {
                            let _ = recording.remove_dir();
                        }
                        if !cancel.is_cancelled() {
                            send(Reply::Event(id, RunEvent::Indexed(result), Instant::now()))
                        }
                    }
                }
            }
        });
        Self {
            tx,
            rx,
            newest,
            quit,
            thread: Some(thread),
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.quit.cancel();
        self.tx = mpsc::channel().0;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
