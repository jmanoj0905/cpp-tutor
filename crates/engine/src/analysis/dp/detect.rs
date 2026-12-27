use super::{
    collect_writes, project_keys, reassemble_statements, split_assignment, statement_at_exec_line,
    subscript_occurrences, DpWrite, KeyedTrack, TrackedTable,
};
use crate::analysis::Stop;
use crate::session::Session;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
pub const MIN_WRITE_STEPS: usize = 2;
pub const MIN_SELF_REF_STEPS: usize = 1;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DpMode {
    BottomUp,
    TopDown,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DpCandidate {
    pub cell_id: String,
    pub name: String,
    pub dims: Vec<usize>,
    pub mode: DpMode,
    /// In step order.
    pub writes: Arc<Vec<DpWrite>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyed: Option<Arc<KeyedInfo>>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyedInfo {
    pub projection: super::KeyedProjection,
    pub key_order: Vec<String>,
}
pub fn collect_tables(s: &Session, code: &str) -> HashMap<String, TrackedTable> {
    let lines = code.lines().map(str::to_owned).collect::<Vec<_>>();
    let stmts = reassemble_statements(&lines);
    let arrays = collect_writes(s, &lines, &stmts);
    let keyed = s
        .find_keyed_writes_until(&lines, &stmts, &Stop::default())
        .expect("nothing stops it");
    merge_tables(s, &lines, &stmts, arrays, keyed)
}
/// One table per id: the arrays, then the keyed tables, which win.
pub(crate) fn merge_tables(
    s: &Session,
    lines: &[String],
    stmts: &[String],
    arrays: HashMap<String, TrackedTable>,
    keyed: HashMap<String, KeyedTrack>,
) -> HashMap<String, TrackedTable> {
    let mut t = arrays;
    let mut seen = HashMap::new();
    for (id, mut k) in keyed {
        let base = &mut k.base;
        base.from_other_key = base.write_steps.iter().any(|w| {
            let line = s.row(w.saturating_sub(1)).line;
            *seen.entry((line, base.name.clone())).or_insert_with(|| {
                reads_other_key(&statement_at_exec_line(lines, stmts, line), &base.name)
            })
        });
        t.insert(id, k.base);
    }
    t
}
/// Whether the statement writes `name[a]` from `name[b]`: `f[i] = f[i-1] +
/// f[i-2]`, not `n[x] = n[x] + 1` or `last[c] = i`.
fn reads_other_key(text: &str, name: &str) -> bool {
    let Some((_, rhs)) = split_assignment(text, name) else {
        return false;
    };
    let read = subscript_occurrences(&rhs, name);
    let all = subscript_occurrences(text, name);
    let Some(written) = all.len().checked_sub(read.len() + 1).map(|i| &all[i]) else {
        return false;
    };
    read.iter().any(|r| r != written)
}
pub fn score_candidate(t: &TrackedTable) -> Option<DpCandidate> {
    if t.write_steps.len() < MIN_WRITE_STEPS
        || t.self_ref_steps.len() < MIN_SELF_REF_STEPS
        || t.self_ref_funcs.len() != 1
    {
        return None;
    }
    // A guarded map update is also how sliding windows remember positions.
    // Require recursive writes, an entry computed from another, or a name
    // that says so in addition to the recurrence evidence above. All maps
    // remain manually promotable.
    if t.keyed && t.write_depths.len() <= 1 && !t.from_other_key {
        let name = t.name.to_ascii_lowercase();
        if !["dp", "memo", "cache"].iter().any(|w| name.contains(w)) {
            return None;
        }
    }
    let mode = if t.write_depths.len() == 1 {
        DpMode::BottomUp
    } else {
        DpMode::TopDown
    };
    let keyed = if t.keyed {
        let projection = project_keys(&t.key_order);
        let writes = t
            .writes
            .iter()
            .map(|w| DpWrite {
                step: w.step,
                coord: t
                    .key_order
                    .get(w.coord[0] as usize)
                    .and_then(|k| projection.coord_of_key.get(k))
                    .cloned()
                    .unwrap_or_else(|| w.coord.clone()),
            })
            .collect();
        Some((projection, writes))
    } else {
        None
    };
    let (dims, writes, keyed) = if let Some((p, w)) = keyed {
        (
            p.dims.clone(),
            w,
            Some(Arc::new(KeyedInfo {
                projection: p,
                key_order: t.key_order.clone(),
            })),
        )
    } else {
        (t.max_dims.clone(), t.writes.clone(), None)
    };
    Some(DpCandidate {
        cell_id: t.cell_id.clone(),
        name: t.name.clone(),
        dims,
        mode,
        writes: Arc::new(writes),
        keyed,
    })
}
pub fn promote_to_dp(tables: &HashMap<String, TrackedTable>, cell_id: &str) -> Option<DpCandidate> {
    let t = tables.get(cell_id)?;
    if t.writes.is_empty() {
        return None;
    }
    let mut c = score_candidate(t).unwrap_or_else(|| {
        let mode = if t.write_depths.len() > 1 {
            DpMode::TopDown
        } else {
            DpMode::BottomUp
        };
        DpCandidate {
            cell_id: t.cell_id.clone(),
            name: t.name.clone(),
            dims: t.max_dims.clone(),
            mode,
            writes: Arc::new(t.writes.clone()),
            keyed: None,
        }
    });
    if t.keyed && c.keyed.is_none() {
        let p = project_keys(&t.key_order);
        c = DpCandidate {
            cell_id: c.cell_id,
            name: c.name,
            dims: p.dims.clone(),
            mode: c.mode,
            writes: Arc::new(
                t.writes
                    .iter()
                    .map(|w| DpWrite {
                        step: w.step,
                        coord: t
                            .key_order
                            .get(w.coord[0] as usize)
                            .and_then(|k| p.coord_of_key.get(k))
                            .cloned()
                            .unwrap_or_else(|| w.coord.clone()),
                    })
                    .collect(),
            ),
            keyed: Some(Arc::new(KeyedInfo {
                projection: p,
                key_order: t.key_order.clone(),
            })),
        };
    }
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus;

    #[test]
    fn a_keyed_table_wins_over_an_array_with_its_id() {
        let table = |id: &str, keyed| TrackedTable {
            cell_id: id.into(),
            keyed,
            ..Default::default()
        };
        let arrays = ["both", "array"].map(|id| (id.to_owned(), table(id, false)));
        let keyed = ["both", "map"].map(|id| {
            let track = KeyedTrack {
                base: table(id, true),
                ..Default::default()
            };
            (id.to_owned(), track)
        });
        let s = corpus::open("fib");
        let merged = merge_tables(&s, &[], &[], arrays.into(), keyed.into());
        assert_eq!(merged.len(), 3);
        assert!(merged["both"].keyed && merged["map"].keyed);
        assert!(!merged["array"].keyed);
    }
}
