//! A single consumer of monotonically growing private log lengths. No
//! published version borrows the file, decoder, or state of the producer.
use crate::analysis::boundaries::CallSteps;
use crate::decode::Inputs;
use crate::frames::{CallSites, FrameWalk};
use crate::output::Output;
use crate::program::{LoadError, LoaderState, Program};
use crate::steps::stream::{EndFacts, RawPoint, StepBuilder};
use crate::{ForwardReplay, IndexError, LogRange, Session, SessionError, Trace, TraceBuilder};
use runner::{Limits, LiveFiles, Recording, StopReason};
use std::{
    os::unix::fs::FileExt,
    sync::{Arc, Mutex},
};
use tracelog::{LogError, LogReader};

#[derive(Debug, Clone, Copy)]
pub struct Advance {
    pub rows: usize,
    pub raw_steps: usize,
    /// A definitive extra display row, never merely reaching the cap.
    pub cap_reached: bool,
}

pub struct LiveSession {
    source: Arc<str>,
    files: Arc<LiveFiles>,
    offset: u64,
    prefix: Vec<u8>,
    loader: Option<LoaderState>,
    state: Option<State>,
    steps: StepBuilder,
    output: Output,
    revision: u64,
    corrupt: bool,
    calls: Arc<Mutex<CallSteps>>,
}

struct State {
    program: Arc<Program>,
    builder: TraceBuilder,
    replay: ForwardReplay,
    sites: CallSites,
    next: usize,
    raw_steps: usize,
}

impl State {
    fn filter(&mut self, t: &Trace, steps: &mut StepBuilder, eof: bool) {
        if self.next == 0 && crate::steps::first_error(t.events(0)).is_some() {
            return;
        }
        // The first error after a STEP belongs to it. Until the next STEP
        // (or EOF) even a complete last record can still gain an error.
        let end = if eof {
            t.len()
        } else {
            t.len().saturating_sub(1)
        };
        // Starts over with each batch: it borrows the program.
        let mut walk = FrameWalk::default();
        while self.next < end && !steps.done() {
            let i = self.next;
            self.sites
                .push(&t.step(i), t.new_saved(i), &self.program.syms);
            let frames = walk.at(
                t,
                &self.program.model,
                &self.program.syms,
                &self.sites,
                i,
                self.replay.advance(t).unwrap(),
            );
            steps.push(RawPoint::new(t, i, frames));
            self.next += 1;
        }
    }
}

impl LiveSession {
    pub fn new(src: Arc<str>, files: Arc<LiveFiles>, limits: Limits) -> Self {
        Self {
            steps: StepBuilder::new(&src, limits),
            files,
            source: src,
            offset: 0,
            prefix: Vec::new(),
            loader: None,
            state: None,
            output: Output::default(),
            revision: 0,
            corrupt: false,
            calls: Arc::default(),
        }
    }

    fn start(&mut self, eof: bool) -> Result<(), SessionError> {
        let reader = match LogReader::new(&self.prefix) {
            Err(LogError::TruncatedHeader) if !eof => return Ok(()),
            other => other.map_err(IndexError::from)?,
        };
        if self.loader.is_none() {
            self.loader = Some(LoaderState::new(&self.files.exe)?);
        }
        let program = match self
            .loader
            .as_mut()
            .unwrap()
            .load(&self.files.exe, &self.prefix, eof)
        {
            Err(LoadError::NeedMoreIps(_)) => return Ok(()),
            other => {
                let mut program = other?;
                program.model.end_declarations(&self.source);
                Arc::new(program)
            }
        };
        self.loader = None;
        let mut builder = TraceBuilder::new(reader.header(), &program.seed.segments());
        if self.steps.limits() != Limits::legacy() {
            builder.keep_saved();
        }
        let replay = builder.snapshot().forward();
        self.state = Some(State {
            program,
            builder,
            replay,
            sites: CallSites::default(),
            next: 0,
            raw_steps: 0,
        });
        let bytes = std::mem::take(&mut self.prefix).into();
        self.feed(LogRange::new(0, bytes))
    }

    fn feed(&mut self, range: LogRange) -> Result<(), SessionError> {
        let state = self.state.as_mut().unwrap();
        match state.builder.feed(range) {
            Ok(stats) => state.raw_steps += stats.steps,
            Err(IndexError::Corrupt(_)) => {
                self.corrupt = true;
                state.raw_steps = state.builder.snapshot().len();
            }
            Err(e) => return Err(e.into()),
        }
        Ok(())
    }

    fn read_to(&mut self, available: u64) -> Result<(), SessionError> {
        while self.offset < available && !self.corrupt {
            let n = (available - self.offset).min(1 << 20) as usize;
            let mut bytes = vec![0; n];
            self.files
                .log
                .read_exact_at(&mut bytes, self.offset)
                .map_err(log_error)?;
            let offset = self.offset;
            self.offset += n as u64;
            if self.state.is_none() {
                self.prefix.extend_from_slice(&bytes);
                self.start(false)?;
            } else {
                self.feed(LogRange::new(offset, bytes.into()))?;
            }
        }
        Ok(())
    }

    pub fn advance(&mut self, available: u64) -> Result<Advance, SessionError> {
        self.read_to(available)?;
        let mut raw_steps = 0;
        if let Some(state) = &mut self.state {
            raw_steps = state.raw_steps;
            if state.next + 1 < raw_steps && !self.steps.done() {
                let t = state.builder.snapshot();
                state.filter(&t, &mut self.steps, false);
                self.output.extend(&t, &self.steps.rows);
            }
        }
        Ok(Advance {
            rows: self.steps.rows.len(),
            raw_steps,
            cap_reached: self.steps.cap_reached(),
        })
    }

    pub fn publish(&mut self) -> Option<Arc<Session>> {
        if self.steps.rows.len() == 0 {
            return None;
        }
        let state = self.state.as_ref()?;
        self.revision += 1;
        let session = Session::new(
            self.source.clone(),
            state.program.clone(),
            state.builder.snapshot(),
            state.sites.clone(),
            self.steps.rows.clone(),
            self.output.clone(),
            None,
            self.revision,
            false,
            self.steps.limits() == Limits::legacy(),
        );
        self.calls.lock().unwrap().extend(&session);
        let _ = session.analyses().steps.set(self.calls.clone());
        Some(Arc::new(session))
    }

    pub fn finish(mut self, rec: &Recording) -> Result<Session, SessionError> {
        if let Some(error) = &rec.compile_error {
            return Err(SessionError::CompileError(error.message.clone()));
        }
        self.read_to(self.files.log.metadata().map_err(log_error)?.len())?;
        if self.state.is_none() {
            self.start(true)?;
        }
        let mut state = self.state.unwrap();
        let trace = state.builder.snapshot();
        state.filter(&trace, &mut self.steps, true);
        drop(trace);
        let trace = state.builder.finish()?;
        let inp = Inputs {
            trace: &trace,
            model: &state.program.model,
            syms: &state.program.syms,
            sites: &state.sites,
        };
        let (rows, label) = self.steps.finish(
            EndFacts::new(
                &trace,
                rec.end_error.as_deref(),
                // A run stopped at the row cap is over the cap again here.
                rec.stopped == Some(StopReason::User),
            ),
            inp,
        );
        self.output.extend(&trace, &rows);
        Ok(Session::new(
            self.source,
            state.program,
            trace,
            state.sites,
            rows,
            self.output,
            label,
            self.revision + 1,
            true,
            rec.limits == Limits::legacy(),
        ))
    }
}

fn log_error(source: std::io::Error) -> SessionError {
    SessionError::Io {
        path: "run.tlog".into(),
        source,
    }
}
