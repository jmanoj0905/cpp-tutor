//! Frozen full-decode scans used only by `analysis_oracle`.
use engine::{
    analysis::dp::*,
    model::{Cell, Kind, VisualMemory},
    Session,
};
use std::collections::{HashMap, HashSet};

pub fn build_dp_view(s: &Session, candidate: &DpCandidate, step: usize) -> DpTableView {
    let mut last = HashMap::new();
    let mut current_write = None;
    let mut max_write_step = 0;
    for w in candidate.writes.iter() {
        if w.step > step {
            break;
        }
        last.insert(coord_key(&w.coord), w.step);
        max_write_step = w.step;
        if w.step == step {
            current_write = Some(w.coord.clone())
        }
    }
    let mut arena = engine::model::CellArena::default();
    let mem = s.model_at(step, &mut arena);
    let table = find_cell(&mem, &candidate.cell_id);
    let pairs = table.map(|c| project_pairs(c, &mem)).unwrap_or_default();
    let key_at = candidate
        .keyed
        .as_ref()
        .map(|k| {
            k.projection
                .coord_of_key
                .iter()
                .map(|(key, c)| (coord_key(c), key.clone()))
                .collect::<HashMap<_, _>>()
        })
        .unwrap_or_default();
    let mut cells = Vec::new();
    let (rows, cols) = if candidate.dims.len() == 2 {
        (candidate.dims[0], candidate.dims[1])
    } else {
        (1, candidate.dims.first().copied().unwrap_or(0))
    };
    for r in 0..rows {
        for c in 0..cols {
            let coord = if candidate.dims.len() == 2 {
                vec![r as i64, c as i64]
            } else {
                vec![c as i64]
            };
            let ck = coord_key(&coord);
            if candidate.keyed.is_some() {
                let key = key_at.get(&ck);
                cells.push(DpCellView {
                    coord: coord.clone(),
                    id: format!(
                        "{}#{}",
                        candidate.cell_id,
                        key.cloned().unwrap_or(ck.clone())
                    ),
                    value: key.and_then(|k| pairs.get(k)).cloned().unwrap_or_default(),
                    write_step: last.get(&ck).copied(),
                    label: candidate
                        .keyed
                        .as_ref()
                        .and_then(|k| k.projection.label_at.get(&ck).cloned()),
                })
            } else {
                let leaf = table.and_then(|t| leaf_at(t, &coord, &mem));
                cells.push(DpCellView {
                    coord: coord.clone(),
                    id: leaf
                        .map(|x| mem.cells.get(x.id).to_owned())
                        .unwrap_or_else(|| format!("{}[{}]", candidate.cell_id, coord_key(&coord))),
                    value: leaf
                        .map(|x| mem.cells.get(x.display_value).to_owned())
                        .unwrap_or_else(|| "?".into()),
                    write_step: last.get(&ck).copied(),
                    label: None,
                })
            }
        }
    }
    let use_prev = current_write.is_some() && step > 0;
    let read_step = if use_prev { step - 1 } else { step };
    let row = s.row(read_step);
    let lines = source_lines(s);
    let statements = reassemble_statements(&lines);
    let line_text = statement_at_exec_line(&lines, &statements, row.line);

    let mut read_arena = engine::model::CellArena::default();
    let previous = use_prev.then(|| s.model_at(read_step, &mut read_arena));
    let read_mem = previous.as_ref().unwrap_or(&mem);
    let env = env_in(read_mem);
    let arrays = array_env(read_mem, s, read_step);
    let mut reads = if candidate
        .keyed
        .as_ref()
        .is_some_and(|k| !k.projection.numeric)
    {
        vec![]
    } else {
        resolve_occurrences(&line_text, &candidate.name, &env, &arrays)
    };
    if is_assignment_lhs(&line_text, &candidate.name) && !reads.is_empty() {
        reads.remove(0);
    }
    if let Some(ref cw) = current_write {
        if let Some(i) = reads.iter().position(|c| c == cw) {
            reads.remove(i);
        }
    }
    if current_write.is_none() {
        if let Some(next) = candidate.writes.iter().find(|w| w.step == step + 1) {
            if let Some(i) = reads.iter().position(|c| c == &next.coord) {
                reads.remove(i);
            }
        }
    }
    let read_views = reads
        .into_iter()
        .map(|coord| DpRead {
            hit: last.contains_key(&coord_key(&coord)),
            coord,
        })
        .collect();
    DpTableView {
        candidate: candidate.clone(),
        cells,
        current_write,
        reads: read_views,
        max_write_step,
        step,
        keyed: candidate.keyed.is_some(),
    }
}

pub fn collect_read_steps(s: &Session, candidate: &DpCandidate) -> ReadSteps {
    let lines = source_lines(s);
    let statements = reassemble_statements(&lines);
    let mut log = HashMap::new();
    let mut arena = engine::model::CellArena::default();
    for step in 0..s.rows() {
        let row = s.row(step);
        let text = statement_at_exec_line(&lines, &statements, row.line);
        if !text.contains(&candidate.name) {
            continue;
        }
        let mem = s.model_at(step, &mut arena);
        let env = env_in(&mem);
        let arrays = array_env(&mem, s, step);
        arena = mem.into_arena();
        let mut reads = resolve_occurrences(&text, &candidate.name, &env, &arrays);
        if is_assignment_lhs(&text, &candidate.name) && !reads.is_empty() {
            reads.remove(0);
        }
        for coord in reads {
            log.entry(coord_key(&coord))
                .or_insert_with(Vec::new)
                .push(step)
        }
    }
    log
}

fn env_in(mem: &VisualMemory) -> HashMap<String, i64> {
    let Some(frame) = mem.frames.last() else {
        return HashMap::new();
    };
    mem.cells
        .cells(frame.cells)
        .iter()
        .filter_map(|c| {
            mem.cells
                .get(c.display_value)
                .parse()
                .ok()
                .map(|n| (mem.cells.get(c.name).to_owned(), n))
        })
        .collect()
}

fn array_env(mem: &VisualMemory, s: &Session, step: usize) -> ArrayEnv {
    let mut roots = (mem.globals.start..mem.globals.start + mem.globals.len).collect::<Vec<_>>();
    if let Some(f) = mem.frames.last() {
        roots.extend(f.cells.start..f.cells.start + f.cells.len)
    }
    let mut env = HashMap::new();
    for i in roots {
        let c = mem.cells.cell(i);
        if let Some(v) = array_value(c, mem) {
            env.insert(mem.cells.get(c.name).to_owned(), v);
        }
    }
    let _ = (s, step);
    env
}

fn array_value(c: &Cell, m: &VisualMemory) -> Option<ArrayValue> {
    if c.kind != Kind::Array && c.container_kind.is_none_or(|k| m.cells.get(k) != "vector") {
        return None;
    }
    let r = c.children?;
    if r.len == 0 {
        return None;
    }
    Some(ArrayValue::Array(
        m.cells
            .cells(r)
            .iter()
            .map(|k| array_value(k, m).unwrap_or_else(|| mem_scalar(k, m)))
            .collect(),
    ))
}

fn mem_scalar(c: &Cell, m: &VisualMemory) -> ArrayValue {
    m.cells
        .get(c.display_value)
        .parse::<i64>()
        .map(ArrayValue::Scalar)
        .unwrap_or(ArrayValue::Unknown)
}

fn find_cell<'a>(m: &'a VisualMemory, id: &str) -> Option<&'a Cell> {
    all_roots(m)
        .into_iter()
        .find_map(|i| find_recursive(i, m, id))
}

fn find_recursive<'a>(i: u32, m: &'a VisualMemory, id: &str) -> Option<&'a Cell> {
    let c = m.cells.cell(i);
    if m.cells.get(c.id) == id {
        return Some(c);
    }
    c.children
        .and_then(|r| r.indices().find_map(|j| find_recursive(j as u32, m, id)))
}

fn all_roots(m: &VisualMemory) -> Vec<u32> {
    let mut v = (m.globals.start..m.globals.start + m.globals.len).collect::<Vec<_>>();
    for f in &m.frames {
        v.extend(f.cells.start..f.cells.start + f.cells.len)
    }
    v.extend(m.heap.start..m.heap.start + m.heap.len);
    v
}

fn leaf_at<'a>(mut c: &'a Cell, coord: &[i64], m: &'a VisualMemory) -> Option<&'a Cell> {
    for &i in coord {
        c = m.cells.cells(c.children?).get(usize::try_from(i).ok()?)?;
    }
    Some(c)
}

fn coord_key(c: &Coord) -> String {
    c.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

fn source_lines(s: &Session) -> Vec<String> {
    s.source().lines().map(str::to_owned).collect()
}

pub fn build_cone(s: &Session, c: &DpCandidate) -> DpCone {
    let mut cone = DpCone::new();
    if c.keyed.as_ref().is_some_and(|k| !k.projection.numeric) {
        return cone;
    }
    let lines = s.source().lines().map(str::to_owned).collect::<Vec<_>>();
    let statements = reassemble_statements(&lines);
    let mut arena = engine::model::CellArena::default();
    for w in c.writes.iter() {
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
