//! The engine's side of an unfinished run: turns the growing log into
//! sessions the window can already show. Runs beside the recorder, which
//! never waits for it.
use engine::{LiveSession, Session};
use runner::{CancelToken, Growth, Limits, StopReason};
use std::{
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

/// How often the window is given a newer session at most.
const EVERY: Duration = Duration::from_millis(16);

/// The latest growth of the log. One that the engine has not taken yet is
/// replaced, never queued: the newer one covers it.
#[derive(Default)]
pub struct Feed {
    slot: Mutex<(Option<Growth>, bool)>,
    wake: Condvar,
}
impl Feed {
    pub fn push(&self, growth: Growth) {
        self.slot.lock().unwrap().0 = Some(growth);
        self.wake.notify_one();
    }
    /// The recording is over; the whole log is opened next.
    pub fn close(&self) {
        self.slot.lock().unwrap().1 = true;
        self.wake.notify_one();
    }
    /// The next growth, or `Ok(None)` once `wait` is over. `Err` at the end.
    fn next(&self, wait: Option<Duration>) -> Result<Option<Growth>, ()> {
        let idle = |s: &mut (Option<Growth>, bool)| s.0.is_none() && !s.1;
        let slot = self.slot.lock().unwrap();
        let mut slot = match wait {
            Some(t) => self.wake.wait_timeout_while(slot, t, idle).unwrap().0,
            None => self.wake.wait_while(slot, idle).unwrap(),
        };
        if slot.1 {
            return Err(());
        }
        Ok(slot.0.take())
    }
}

/// Indexes what `feed` brings until it closes, publishing at most every
/// [`EVERY`] and always the last rows seen, however quiet the program goes.
/// Stops the recording once it holds more rows than are shown.
pub fn follow(
    feed: &Feed,
    source: &str,
    limits: Limits,
    cancel: &CancelToken,
    publish: impl Fn(Arc<Session>),
) {
    let mut live: Option<LiveSession> = None;
    let (mut rows, mut shown) = (0, 0);
    let mut last: Option<Instant> = None;
    loop {
        let wait = (rows > shown)
            .then(|| last.map_or(Duration::ZERO, |t| EVERY.saturating_sub(t.elapsed())));
        let Ok(growth) = feed.next(wait) else { return };
        if cancel.is_cancelled() {
            return;
        }
        if let Some(g) = growth {
            let session =
                live.get_or_insert_with(|| LiveSession::new(source.into(), g.files, limits));
            // A log the engine cannot read is reported when it is opened
            // whole; the steps shown so far stay.
            let Ok(now) = session.advance(g.available) else {
                return;
            };
            rows = now.rows;
            if now.cap_reached {
                cancel.stop(StopReason::DisplayCap)
            }
        }
        if rows > shown && last.is_none_or(|t| t.elapsed() >= EVERY) {
            if let Some(s) = live.as_mut().and_then(LiveSession::publish) {
                shown = rows;
                last = Some(Instant::now());
                publish(s)
            }
        }
    }
}
