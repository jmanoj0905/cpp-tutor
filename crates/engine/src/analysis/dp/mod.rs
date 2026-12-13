//! Dynamic-programming table discovery and views.
mod detect;
mod expr;
mod keyed_table;
mod keyed_writes;
mod read_set;
mod statements;
mod writes;

pub use detect::{
    collect_tables, promote_to_dp, score_candidate, DpCandidate, DpMode, KeyedInfo,
    MIN_SELF_REF_STEPS, MIN_WRITE_STEPS,
};
pub use expr::{eval_expr, eval_index_expr, ArrayEnv, ArrayValue};
pub use keyed_table::{project_keys, KeyedProjection};
pub use keyed_writes::{collect_keyed_writes, project_pairs, KeyedTrack};
pub use read_set::{
    count_subscripts, is_assignment_lhs, match_bracket, resolve_occurrences, subscript_occurrences,
    Coord,
};
pub use statements::{reassemble_statements, statement_at_exec_line};
pub use writes::{
    collect_writes, is_control_statement, keyed_read, self_ref_before_write, subscript_read,
    DpWrite, ReadMatcher, TrackedTable,
};
