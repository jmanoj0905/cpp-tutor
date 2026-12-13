use super::model::{array_env, coord_key, env_in};
use super::{
    is_assignment_lhs, reassemble_statements, resolve_occurrences, statement_at_exec_line, Coord,
    DpCandidate,
};
use crate::session::Session;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DpConeEdges {
    pub operands: Vec<Coord>,
    pub dependents: Vec<Coord>,
}
pub type DpCone = HashMap<String, DpConeEdges>;
pub fn build_cone(s: &Session, c: &DpCandidate) -> DpCone {
    let mut cone = DpCone::new();
    if c.keyed.as_ref().is_some_and(|k| !k.projection.numeric) {
        return cone;
    }
    let lines = s.source().lines().map(str::to_owned).collect::<Vec<_>>();
    let statements = reassemble_statements(&lines);
    let mut arena = crate::model::CellArena::default();
    for w in &c.writes {
        if w.step == 0 || w.step >= s.rows() {
            continue;
        }
        let prev = w.step - 1;
        let text = statement_at_exec_line(&lines, &statements, s.row(prev).line);

        let mem = s.model_at(prev, &mut arena);
        let env = env_in(&mem);
        let arrays = array_env(&mem, s, prev);
        arena = mem.into_arena();
        let occ = resolve_occurrences(&text, &c.name, &env, &arrays);
        let mut seen = HashSet::new();
        let mut operands = Vec::new();
        for (i, coord) in occ.into_iter().enumerate() {
            if is_assignment_lhs(&text, &c.name) && i == 0 {
                continue;
            }
            if coord == w.coord || !seen.insert(coord_key(&coord)) {
                continue;
            }
            operands.push(coord)
        }
        let target = coord_key(&w.coord);
        cone.entry(target.clone()).or_default();
        for operand in operands {
            cone.entry(target.clone())
                .or_default()
                .operands
                .push(operand.clone());
            cone.entry(coord_key(&operand))
                .or_default()
                .dependents
                .push(w.coord.clone())
        }
    }
    cone
}
