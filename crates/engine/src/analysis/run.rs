//! Runs the whole-trace passes away from the UI, several at once. Only whole
//! results are stored: a stopped pass leaves nothing behind.

use super::{calls, dp, graph, shapes, Stop};
use crate::Session;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::OnceLock;
use std::thread;

impl Session {
    /// The call tree, for a background thread. `None`: stopped.
    pub fn analyse_calls(&self, stop: &Stop) -> Option<&calls::CallTree> {
        store(&self.analyses().calls, || {
            calls::build_call_tree_until(self, stop)
        })
    }

    /// Shapes, graph history, DP tables, then each candidate's reads and
    /// cone, for a background thread. `None`: stopped with some of it missing.
    pub fn analyse_rest(&self, stop: &Stop) -> Option<()> {
        let a = self.analyses();
        let lines = dp::source_lines(self);
        let stmts = dp::reassemble_statements(&lines);
        let no_tables = a.dp.get().is_none();
        let (shapes, graph, arrays, keyed) = together(
            || store(&a.shapes, || shapes::confirm_shape_types_until(self, stop)).map(drop),
            || store(&a.graph, || graph::History::build_until(self, stop)).map(drop),
            || no_tables.then(|| dp::collect_writes_until(self, &lines, &stmts, stop)),
            || no_tables.then(|| dp::collect_keyed_writes_until(self, &lines, &stmts, stop)),
        );
        shapes?;
        graph?;
        let dp = store(&a.dp, || {
            let tables = dp::merge_tables(self, &lines, &stmts, arrays??, keyed??);
            Some(dp::DpAnalysis::of(tables))
        })?;
        for c in &dp.candidates {
            dp.read_steps_until(self, c, stop)?;
            dp.cone_until(self, c, stop)?;
        }
        Some(())
    }

    /// Which of calls, shapes, graph and dp are stored.
    #[doc(hidden)]
    pub fn analysed(&self) -> [bool; 4] {
        let a = self.analyses();
        [
            a.calls.get().is_some(),
            a.shapes.get().is_some(),
            a.graph.get().is_some(),
            a.dp.get().is_some(),
        ]
    }
}

/// What `cell` holds, made first if it holds nothing. Unlike `get_or_init`,
/// `make` may give up.
fn store<T>(cell: &OnceLock<T>, make: impl FnOnce() -> Option<T>) -> Option<&T> {
    if cell.get().is_none() {
        // An accessor may have been first: its value is the same.
        let _ = cell.set(make()?);
    }
    cell.get()
}

/// Runs four jobs at once, the last on this thread. All of them end before a
/// panic in any goes on to the caller.
fn together<A: Send, B: Send, C: Send, D: Send>(
    a: impl FnOnce() -> A + Send,
    b: impl FnOnce() -> B + Send,
    c: impl FnOnce() -> C + Send,
    d: impl FnOnce() -> D + Send,
) -> (A, B, C, D) {
    fn value<T>(done: thread::Result<T>) -> T {
        done.unwrap_or_else(|panic| resume_unwind(panic))
    }
    let (a, b, c, d) = thread::scope(|scope| {
        let (a, b, c) = (scope.spawn(a), scope.spawn(b), scope.spawn(c));
        let d = catch_unwind(AssertUnwindSafe(d));
        (a.join(), b.join(), c.join(), d)
    });
    (value(a), value(b), value(c), value(d))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn a_panic_in_any_of_the_four_reaches_the_caller() {
        for bad in 0..4 {
            let finished = AtomicUsize::new(0);
            let job = |i: usize| {
                let finished = &finished;
                move || {
                    if i == bad {
                        panic!("job {i}");
                    }
                    finished.fetch_add(1, Ordering::Relaxed);
                    i
                }
            };
            let got = catch_unwind(AssertUnwindSafe(|| {
                together(job(0), job(1), job(2), job(3))
            }));
            let panic = got.expect_err("the panic was lost");
            assert_eq!(panic.downcast_ref(), Some(&format!("job {bad}")));
            assert_eq!(finished.into_inner(), 3, "the others were not awaited");
        }
    }

    #[test]
    fn the_four_results_keep_their_places() {
        assert_eq!(together(|| 1, || "b", || 'c', || 4.0), (1, "b", 'c', 4.0));
    }

    #[test]
    fn a_call_tree_stopped_half_way_is_not_stored() {
        corpus::recordings(|name, s| {
            assert!(s.analyse_calls(&Stop::after(s.rows() / 2)).is_none());
            assert_eq!(s.analysed(), [false; 4], "{name}");
        });
    }
}
