//! Run transitions are independent of Docker and of the window event loop.
use engine::{Session, SessionError};
use runner::{CancelToken, EnvStatus, Phase, RecordError, RecordRequest, Recording, WarmContainer};
use std::{
    sync::{mpsc, Arc},
    thread,
    time::Instant,
};

#[derive(Default, Clone)]
pub enum RunState {
    #[default]
    Idle,
    Compiling,
    Recording,
    Indexing,
    Ready(Arc<Session>),
    CompileError {
        message: String,
        line: Option<u32>,
    },
    Failed(String),
    Cancelled,
}
impl RunState {
    pub fn busy(&self) -> bool {
        matches!(self, Self::Compiling | Self::Recording | Self::Indexing)
    }
    pub fn session(&self) -> Option<&Arc<Session>> {
        if let Self::Ready(s) = self {
            Some(s)
        } else {
            None
        }
    }
    pub fn stage(&self) -> &'static str {
        match self {
            Self::Compiling => "Compiling",
            Self::Recording => "Recording",
            Self::Indexing => "Indexing",
            Self::Cancelled => "Cancelled",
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
    Recorded(Result<Recording, RecordError>),
    Indexed(Result<Arc<Session>, SessionError>),
}
pub enum Effect {
    StartRecord(RecordRequest),
    Cancel,
    StartIndex(Recording),
    EnterTrace,
    EnterEdit,
}
pub fn reduce(s: &RunState, event: RunEvent) -> (RunState, Vec<Effect>) {
    use Effect::*;
    use RunEvent::*;
    match event {
        Visualize(req) => {
            let mut v = vec![];
            if s.busy() {
                v.push(Cancel)
            }
            v.push(StartRecord(req));
            (RunState::Compiling, v)
        }
        Esc if s.busy() => (RunState::Cancelled, vec![Cancel, EnterEdit]),
        Esc => (RunState::Idle, vec![EnterEdit]),
        Progress(Phase::Recording) if matches!(s, RunState::Compiling) => {
            (RunState::Recording, vec![])
        }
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
}
pub(crate) enum Reply {
    Environment(EnvStatus),
    Event(u64, RunEvent, Instant),
}
/// Serializing the jobs also makes restart wait for cancellation cleanup.
pub(crate) struct Worker {
    pub tx: mpsc::Sender<Job>,
    pub rx: mpsc::Receiver<Reply>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Worker {
    pub fn new(ctx: eframe::egui::Context) -> Self {
        let (tx, jobs) = mpsc::channel();
        let (out, rx) = mpsc::channel();
        let thread = thread::spawn(move || {
            let send = |reply| {
                if out.send(reply).is_ok() {
                    ctx.request_repaint()
                }
            };
            let mut warm = None;
            for job in jobs {
                match job {
                    Job::Check => {
                        let status = runner::preflight();
                        if status == EnvStatus::Ready && warm.is_none() {
                            warm = WarmContainer::start().ok()
                        }
                        send(Reply::Environment(status));
                    }
                    Job::Record(id, cancel, req, cold) => {
                        if cancel.is_cancelled() {
                            continue;
                        }
                        let progress =
                            |p| send(Reply::Event(id, RunEvent::Progress(p), Instant::now()));
                        let result = (|| {
                            if warm.is_none() {
                                warm = Some(WarmContainer::start()?)
                            }
                            let w = warm.as_ref().unwrap();
                            if cold {
                                w.record_uncached(&req, &cancel, &progress)
                            } else {
                                w.record(&req, &cancel, &progress)
                            }
                        })();
                        if result.is_err() {
                            warm = None
                        }
                        if !cancel.is_cancelled() {
                            send(Reply::Event(id, RunEvent::Recorded(result), Instant::now()))
                        }
                    }
                    Job::Index(id, cancel, recording, uncached) => {
                        if cancel.is_cancelled() {
                            continue;
                        }
                        let result = Session::open(&recording).map(Arc::new);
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
            thread: Some(thread),
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.tx = mpsc::channel().0;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
