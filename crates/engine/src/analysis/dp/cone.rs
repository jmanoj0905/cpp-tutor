use super::model::{coord_key, ReadLines, Scope};
use super::read_set::coordinates;
use super::{Coord, DpCandidate};
use crate::analysis::Stop;
use crate::session::Session;
use crate::stream::ModelStream;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DpConeEdges {
    pub operands: Vec<Coord>,
    pub dependents: Vec<Coord>,
}
pub type DpCone = HashMap<String, DpConeEdges>;
pub fn build_cone(s: &Session, c: &DpCandidate) -> DpCone {
    build_cone_until(s, c, &Stop::default()).expect("nothing stops it")
}

/// [`build_cone`], or `None` once stopped.
pub fn build_cone_until(s: &Session, c: &DpCandidate, stop: &Stop) -> Option<DpCone> {
    if stop.is_set() {
        return None;
    }
    let mut cone = DpCone::new();
    if c.keyed.as_ref().is_some_and(|k| !k.projection.numeric) {
        return Some(cone);
    }
    let mut code = ReadLines::new(s, &c.name);
    let mut stream = ModelStream::new(s);
    for w in c.writes.iter() {
        // Not every write reaches the stream, which would check.
        if stop.is_set() {
            return None;
        }
        if w.step == 0 || w.step >= s.rows() {
            continue;
        }
        let prev = w.step - 1;
        let (found, lhs) = code.at(s.row(prev).line);
        let mut operands = Vec::new();
        if !found.is_empty() {
            stream.advance_until(prev, stop)?;
            operands = coordinates(found, &Scope(stream.model()));
            if lhs && !operands.is_empty() {
                operands.remove(0);
            }
            let mut seen = HashSet::new();
            operands.retain(|coord| *coord != w.coord && seen.insert(coord.clone()));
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
    Some(cone)
}
