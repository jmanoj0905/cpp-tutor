//! Dynamic-programming table discovery and views.
mod code;
mod cone;
mod detect;
mod expr;
mod keyed_table;
mod keyed_writes;
mod model;
mod provenance;
mod read_set;
mod statements;
mod writes;

pub(crate) use detect::{merge_tables, tables_among};
pub(crate) use model::source_lines;

pub use cone::{build_cone, build_cone_until, DpCone, DpConeEdges};
pub use detect::{
    collect_tables, promote_to_dp, score_candidate, DpCandidate, DpMode, KeyedInfo,
    MIN_SELF_REF_STEPS, MIN_WRITE_STEPS,
};
pub use expr::{eval_expr, eval_index_expr, ArrayEnv, ArrayValue};
pub use keyed_table::{project_keys, KeyedProjection};
pub use keyed_writes::{
    collect_keyed_writes, collect_keyed_writes_until, project_pairs, KeyedTrack,
};
pub use model::{
    build_dp_view, collect_read_steps, collect_read_steps_until, fill_order, read_counts,
    DpCellView, DpRead, DpTableView, ReadSteps, WriteIndex,
};
pub use provenance::{
    explain_write, pick_winner, split_assignment, split_operands, DpOperand, DpProvenance,
};
pub use read_set::{
    count_subscripts, is_assignment_lhs, match_bracket, resolve_occurrences, subscript_occurrences,
    Coord,
};
pub use statements::{reassemble_statements, statement_at_exec_line};
use writes::returns_own_subscript;
pub use writes::{
    collect_writes, collect_writes_until, is_control_statement, keyed_read, self_ref_before_write,
    subscript_read, DpWrite, ReadMatcher, TrackedTable,
};

use super::Stop;
use crate::session::Session;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

/// Per-candidate logs by the table's cell id.
type Logs<T> = Mutex<HashMap<String, Arc<T>>>;

/// The log of `id`, computed if it is not stored; `None` if that was given
/// up. The lock is not held meanwhile, so a reader of another table never
/// waits. Two threads may compute one log: the first stored wins.
fn log_of<T>(logs: &Logs<T>, id: &str, compute: impl FnOnce() -> Option<T>) -> Option<Arc<T>> {
    let locked = || logs.lock().unwrap_or_else(|e| e.into_inner());
    let known = locked().get(id).cloned();
    if known.is_some() {
        return known;
    }
    let log = Arc::new(compute()?);
    Some(locked().entry(id.to_owned()).or_insert(log).clone())
}

/// Whole-trace DP discovery, with expensive per-candidate logs memoized on demand.
#[derive(Default)]
pub struct DpAnalysis {
    pub tables: HashMap<String, TrackedTable>,
    /// The ids of the tables that can be drawn as one.
    pub drawn: HashSet<String>,
    pub candidates: Vec<DpCandidate>,
    read_steps: Logs<ReadSteps>,
    cones: Logs<DpCone>,
    promoted: Mutex<HashMap<String, Option<DpCandidate>>>,
    indexes: Mutex<HashMap<String, Arc<WriteIndex>>>,
}
impl DpAnalysis {
    pub fn build(s: &Session) -> Self {
        let lines = source_lines(s);
        let stmts = reassemble_statements(&lines);
        let tables = collect_tables(s, s.source());
        let drawn = tables_among(s, &lines, &stmts, &tables);
        Self::of(tables, drawn)
    }
    /// Scores the tables of a whole trace.
    pub(crate) fn of(tables: HashMap<String, TrackedTable>, drawn: HashSet<String>) -> Self {
        let mut candidates = tables
            .values()
            .filter(|t| drawn.contains(&t.cell_id))
            .filter_map(score_candidate)
            .collect::<Vec<_>>();
        candidates.sort_by(|a, b| {
            a.writes
                .first()
                .map(|w| w.step)
                .cmp(&b.writes.first().map(|w| w.step))
                .then_with(|| a.cell_id.cmp(&b.cell_id))
        });
        Self {
            tables,
            drawn,
            candidates,
            ..Default::default()
        }
    }
    pub fn dp_candidates(&self) -> &[DpCandidate] {
        &self.candidates
    }
    pub fn promote(&self, cell_id: &str) -> Option<DpCandidate> {
        let mut cache = self.promoted.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(known) = cache.get(cell_id) {
            return known.clone();
        }
        let found = promote_to_dp(&self.tables, cell_id);
        if self.tables.contains_key(cell_id) {
            cache.insert(cell_id.to_owned(), found.clone());
        }
        found
    }
    pub fn dp_view(&self, s: &Session, candidate: &DpCandidate, step: usize) -> DpTableView {
        let index = {
            let mut cache = self.indexes.lock().unwrap_or_else(|e| e.into_inner());
            cache
                .entry(candidate.cell_id.clone())
                .or_insert_with(|| Arc::new(WriteIndex::new(candidate)))
                .clone()
        };
        model::view_with(s, candidate, &index, step)
    }
    pub fn read_steps(&self, s: &Session, candidate: &DpCandidate) -> Arc<ReadSteps> {
        self.read_steps_until(s, candidate, &Stop::default())
            .expect("nothing stops it")
    }
    /// [`Self::read_steps`], or `None` once stopped with nothing stored.
    pub(crate) fn read_steps_until(
        &self,
        s: &Session,
        candidate: &DpCandidate,
        stop: &Stop,
    ) -> Option<Arc<ReadSteps>> {
        log_of(&self.read_steps, &candidate.cell_id, || {
            collect_read_steps_until(s, candidate, stop)
        })
    }
    pub fn cone(&self, s: &Session, candidate: &DpCandidate) -> Arc<DpCone> {
        self.cone_until(s, candidate, &Stop::default())
            .expect("nothing stops it")
    }
    /// [`Self::cone`], or `None` once stopped with nothing stored.
    pub(crate) fn cone_until(
        &self,
        s: &Session,
        candidate: &DpCandidate,
        stop: &Stop,
    ) -> Option<Arc<DpCone>> {
        log_of(&self.cones, &candidate.cell_id, || {
            build_cone_until(s, candidate, stop)
        })
    }
}

impl Session {
    pub fn dp(&self) -> &DpAnalysis {
        self.analyses().dp.get_or_init(|| DpAnalysis::build(self))
    }
    /// Integer locals visible in the innermost frame at `step`.
    pub fn int_env(&self, step: usize) -> HashMap<String, i64> {
        model::int_env(self, step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus;

    #[test]
    fn logs_stopped_half_way_are_not_stored() {
        let mut tried = 0;
        corpus::recordings(|name, s| {
            let dp = s.dp();
            for c in &dp.candidates {
                let half = || Stop::after(s.rows() / 2);
                assert!(dp.read_steps_until(s, c, &half()).is_none(), "{name}");
                assert!(dp.read_steps.lock().unwrap().is_empty(), "{name}");
                assert!(dp.cone_until(s, c, &Stop::after(1)).is_none(), "{name}");
                assert!(dp.cones.lock().unwrap().is_empty(), "{name}");
                assert_eq!(*dp.read_steps(s, c), collect_read_steps(s, c), "{name}");
                assert_eq!(*dp.cone(s, c), build_cone(s, c), "{name}");
                dp.read_steps.lock().unwrap().clear();
                dp.cones.lock().unwrap().clear();
                tried += 1;
            }
        });
        assert!(tried > 0, "no candidate to try");
    }

    #[test]
    fn a_log_is_computed_unlocked_and_the_first_stored_wins() {
        let logs = Logs::default();
        let got = log_of(&logs, "a", || {
            assert!(logs.try_lock().is_ok(), "locked while computing");
            // Another thread is done with the same log first.
            log_of(&logs, "a", || Some(1));
            Some(2)
        });
        assert_eq!(got.as_deref(), Some(&1));
        assert_eq!(log_of(&logs, "a", || unreachable!()).as_deref(), Some(&1));
        assert!(log_of(&logs, "b", || None).is_none());
        assert_eq!(logs.lock().unwrap().len(), 1);
    }
}
