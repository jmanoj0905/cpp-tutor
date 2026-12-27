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

use crate::session::Session;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Whole-trace DP discovery, with expensive per-candidate logs memoized on demand.
#[derive(Default)]
pub struct DpAnalysis {
    pub tables: HashMap<String, TrackedTable>,
    pub candidates: Vec<DpCandidate>,
    read_steps: Mutex<HashMap<String, Arc<ReadSteps>>>,
    cones: Mutex<HashMap<String, Arc<DpCone>>>,
    promoted: Mutex<HashMap<String, Option<DpCandidate>>>,
    indexes: Mutex<HashMap<String, Arc<WriteIndex>>>,
}
impl DpAnalysis {
    pub fn build(s: &Session) -> Self {
        let tables = collect_tables(s, s.source());
        let mut candidates = tables
            .values()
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
        let mut cache = self.read_steps.lock().unwrap_or_else(|e| e.into_inner());
        cache
            .entry(candidate.cell_id.clone())
            .or_insert_with(|| Arc::new(collect_read_steps(s, candidate)))
            .clone()
    }
    pub fn cone(&self, s: &Session, candidate: &DpCandidate) -> Arc<DpCone> {
        let mut cache = self.cones.lock().unwrap_or_else(|e| e.into_inner());
        cache
            .entry(candidate.cell_id.clone())
            .or_insert_with(|| Arc::new(build_cone(s, candidate)))
            .clone()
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
