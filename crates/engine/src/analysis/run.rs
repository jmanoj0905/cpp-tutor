//! Runs the whole-trace passes away from the UI, several at once. Only whole
//! results are stored: a stopped pass leaves nothing behind.

use super::{calls, dp, graph, shapes, Stop};
use crate::decode::stl::names_map;
use crate::dwarf::TypeId;
use crate::memory::like_runtime_pool;
use crate::store::Event;
use crate::Session;
use std::collections::HashMap;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::OnceLock;
use std::thread;

impl Session {
    /// The call tree, for a background thread. `None`: stopped.
    ///
    /// The accessors ([`call_tree`](Self::call_tree) and the like) build on
    /// demand and cannot be stopped, and this waits for one that is already
    /// building the same value, stopped or not. So whoever runs this must not
    /// ask an accessor for the tree before it is stored.
    pub fn analyse_calls(&self, stop: &Stop) -> Option<&calls::CallTree> {
        store(&self.analyses().calls, || {
            calls::build_call_tree_until(self, stop)
        })
    }

    /// Shapes, graph history, DP tables, then each candidate's reads and
    /// cone, and what the Graph tab is about, for a background thread.
    /// `None`: stopped with some of it missing.
    ///
    /// The accessors ([`shape_info`](Self::shape_info) and the like) build on
    /// demand and cannot be stopped, and this waits for one that is already
    /// building the same value, stopped or not. So whoever runs this must not
    /// ask an accessor for any of these before it is stored.
    pub fn analyse_rest(&self, stop: &Stop) -> Option<()> {
        let a = self.analyses();
        let lines = dp::source_lines(self);
        let stmts = dp::reassemble_statements(&lines);
        let no_tables = a.dp.get().is_none();
        let (shapes, graph, arrays, keyed) = together(
            || store(&a.shapes, || self.find_shapes_until(stop)).map(drop),
            || store(&a.graph, || graph::History::build_until(self, stop)).map(drop),
            || no_tables.then(|| dp::collect_writes_until(self, &lines, &stmts, stop)),
            || no_tables.then(|| self.find_keyed_writes_until(&lines, &stmts, stop)),
        );
        shapes?;
        graph?;
        let dp = store(&a.dp, || {
            let tables = dp::merge_tables(self, &lines, &stmts, arrays??, keyed??);
            let drawn = dp::tables_among(self, &lines, &stmts, &tables);
            Some(dp::DpAnalysis::of(tables, drawn))
        })?;
        for c in &dp.candidates {
            dp.read_steps_until(self, c, stop)?;
            dp.cone_until(self, c, stop)?;
        }
        if !self.as_site() {
            store(&a.subject, || graph::Subject::of_until(self, stop))?;
        }
        Some(())
    }

    /// The shapes, without the pass when it can find nothing: only heap
    /// cells are evidence, and only a type of the program's own is a node.
    pub(crate) fn find_shapes_until(&self, stop: &Stop) -> Option<shapes::ShapeInfo> {
        if self.allocates() && self.defines_a_type() {
            return shapes::confirm_shape_types_until(self, stop);
        }
        (!stop.is_set()).then(Default::default)
    }

    /// The keyed tables, without the pass when it can find nothing.
    pub(crate) fn find_keyed_writes_until(
        &self,
        lines: &[String],
        stmts: &[String],
        stop: &Stop,
    ) -> Option<HashMap<String, dp::KeyedTrack>> {
        if self.names_a_map() {
            return dp::collect_keyed_writes_until(self, lines, stmts, stop);
        }
        (!stop.is_set()).then(HashMap::new)
    }

    /// Whether the program may have made a heap block. Only the library's
    /// pool, from before the first step, does not count. Where the library
    /// is linked its pool is always there, so a block of the program's that
    /// looks the same is a second one. Elsewhere it would be the only one.
    #[doc(hidden)]
    pub fn allocates(&self) -> bool {
        let trace = self.trace();
        let library = self.program().needs_libstdcxx;
        let mut before = trace.events(0).iter().filter_map(|e| match *e {
            Event::Alloc { size, kind, .. } => Some(library && like_runtime_pool(kind, size)),
            _ => None,
        });
        let only_the_pool = before.next().unwrap_or(true) && before.next().is_none();
        !only_the_pool
            || trace
                .allocations_between(0, trace.len())
                .any(|e| matches!(e, Event::Alloc { .. }))
    }

    /// Whether the program's text may define a type.
    #[doc(hidden)]
    pub fn defines_a_type(&self) -> bool {
        self.source()
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .any(|w| matches!(w, "struct" | "class" | "union"))
    }

    /// Whether some type may be shown as a map: the decoder takes a
    /// container's kind from a whole word in its type's name.
    #[doc(hidden)]
    pub fn names_a_map(&self) -> bool {
        let model = &self.program().model;
        (0..model.types().len()).any(|i| names_map(model.type_name(TypeId(i as u32))))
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

    /// What lets `allocates` leave one block out.
    #[test]
    fn the_pool_is_there_exactly_where_the_library_is_linked() {
        let mut linked = 0;
        corpus::recordings(|name, s| {
            let pool = s.trace().events(0).iter().any(
                |e| matches!(*e, Event::Alloc { size, kind, .. } if like_runtime_pool(kind, size)),
            );
            assert_eq!(s.program().needs_libstdcxx, pool, "{name}");
            linked += usize::from(pool);
        });
        assert!(linked > 0, "no recording links the library");
    }

    /// It looks at some of the steps, and each look may be long.
    #[test]
    fn the_search_for_a_graph_can_be_stopped_and_its_result_is_kept() {
        let s = corpus::open("fib");
        s.shape_info();
        assert!(graph::Subject::of_until(&s, &Stop::after(1)).is_none());
        assert!(s.analyse_rest(&Stop::default()).is_some());
        assert_eq!(s.analyses().subject.get().is_some(), !s.as_site());
    }

    /// A pass of `fib` asks at each of its rows whether to stop. A skipped
    /// one asks once.
    #[test]
    fn a_skipped_pass_reads_no_row_and_still_stops() {
        let s = corpus::open("fib");
        assert!(s.rows() > 1);
        let once = || Stop::after(1);
        assert!(shapes::confirm_shape_types_until(&s, &once()).is_none());
        assert!(s.find_shapes_until(&once()).is_some());
        assert!(s.find_shapes_until(&Stop::after(0)).is_none());

        let lines = dp::source_lines(&s);
        let stmts = dp::reassemble_statements(&lines);
        assert!(dp::collect_keyed_writes_until(&s, &lines, &stmts, &once()).is_none());
        let keyed = |stop| s.find_keyed_writes_until(&lines, &stmts, &stop);
        assert!(keyed(once()).is_some_and(|k| k.is_empty()));
        assert!(keyed(Stop::after(0)).is_none());
    }
}
