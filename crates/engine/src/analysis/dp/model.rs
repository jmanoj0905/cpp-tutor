use super::code::Code;
use super::expr::Names;
use super::read_set::coordinates;
use super::{
    is_assignment_lhs, reassemble_statements, statement_at_exec_line, subscript_occurrences, Coord,
    DpCandidate,
};
use crate::analysis::Stop;
use crate::model::{Cell, Kind, VisualMemory};
use crate::session::Session;
use crate::stream::ModelStream;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DpCellView {
    pub coord: Coord,
    pub id: String,
    pub value: String,
    pub write_step: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DpRead {
    pub coord: Coord,
    pub hit: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DpTableView {
    pub candidate: DpCandidate,
    pub cells: Vec<DpCellView>,
    pub current_write: Option<Coord>,
    pub reads: Vec<DpRead>,
    pub max_write_step: usize,
    pub step: usize,
    pub keyed: bool,
}
pub type ReadSteps = HashMap<String, Vec<usize>>;

/// The steps that write each coordinate, ascending.
#[derive(Debug, Default)]
pub struct WriteIndex(HashMap<Coord, Vec<usize>>);
impl WriteIndex {
    pub fn new(candidate: &DpCandidate) -> Self {
        let mut index: HashMap<Coord, Vec<usize>> = HashMap::new();
        for w in candidate.writes.iter() {
            match index.get_mut(&w.coord) {
                Some(steps) => steps.push(w.step),
                None => {
                    index.insert(w.coord.clone(), vec![w.step]);
                }
            }
        }
        WriteIndex(index)
    }
    /// The last write to `coord` by `step`.
    fn last(&self, coord: &Coord, step: usize) -> Option<usize> {
        let steps = self.0.get(coord)?;
        let n = steps.partition_point(|&s| s <= step);
        n.checked_sub(1).map(|i| steps[i])
    }
}

pub fn build_dp_view(s: &Session, candidate: &DpCandidate, step: usize) -> DpTableView {
    view_with(s, candidate, &WriteIndex::new(candidate), step)
}
pub(super) fn view_with(
    s: &Session,
    candidate: &DpCandidate,
    index: &WriteIndex,
    step: usize,
) -> DpTableView {
    // Writes are in step order.
    let made = candidate.writes.partition_point(|w| w.step <= step);
    let latest = made.checked_sub(1).map(|i| &candidate.writes[i]);
    let max_write_step = latest.map_or(0, |w| w.step);
    let current_write = latest.filter(|w| w.step == step).map(|w| w.coord.clone());
    let mut arena = crate::model::CellArena::default();
    let mem = s.model_at(step, &mut arena);
    let table = find_cell(&mem, &candidate.cell_id);
    let pairs = table
        .map(|c| super::project_pairs(c, &mem))
        .unwrap_or_default();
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
                    write_step: index.last(&coord, step),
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
                    write_step: index.last(&coord, step),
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

    let mut reads = if candidate
        .keyed
        .as_ref()
        .is_some_and(|k| !k.projection.numeric)
    {
        vec![]
    } else {
        let mut read_arena = crate::model::CellArena::default();
        let previous = use_prev.then(|| s.model_at(read_step, &mut read_arena));
        let read_mem = previous.as_ref().unwrap_or(&mem);
        coordinates(
            &subscript_occurrences(&line_text, &candidate.name),
            &Scope(read_mem),
        )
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
        if let Some(next) = candidate.writes.get(made).filter(|w| w.step == step + 1) {
            if let Some(i) = reads.iter().position(|c| c == &next.coord) {
                reads.remove(i);
            }
        }
    }
    let read_views = reads
        .into_iter()
        .map(|coord| DpRead {
            hit: index.last(&coord, step).is_some(),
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

/// The reads of one table at each line of the program.
pub(super) struct ReadLines<'a> {
    name: &'a str,
    code: Code,
    lines: HashMap<i32, (Vec<Vec<String>>, bool)>,
}
impl<'a> ReadLines<'a> {
    pub fn new(s: &Session, name: &'a str) -> Self {
        let lines = source_lines(s);
        let statements = reassemble_statements(&lines);
        ReadLines {
            name,
            code: Code::new(&lines, &statements),
            lines: HashMap::new(),
        }
    }
    /// The subscripts of the table in the statement at `line`, and whether
    /// the first is what it assigns to.
    pub fn at(&mut self, line: i32) -> (&[Vec<String>], bool) {
        let (found, lhs) = self.lines.entry(line).or_insert_with(|| {
            let text = self.code.text(line);
            (
                subscript_occurrences(text, self.name),
                is_assignment_lhs(text, self.name),
            )
        });
        (found, *lhs)
    }
}

pub fn collect_read_steps(s: &Session, candidate: &DpCandidate) -> ReadSteps {
    collect_read_steps_until(s, candidate, &Stop::default()).expect("nothing stops it")
}

/// [`collect_read_steps`], or `None` once stopped.
pub fn collect_read_steps_until(
    s: &Session,
    candidate: &DpCandidate,
    stop: &Stop,
) -> Option<ReadSteps> {
    let mut code = ReadLines::new(s, &candidate.name);
    let mut log: ReadSteps = HashMap::new();
    let mut stream = ModelStream::new(s);
    for step in 0..s.rows() {
        // Most rows never reach the stream, which would check.
        if stop.is_set() {
            return None;
        }
        let (found, lhs) = code.at(s.row(step).line);
        if found.is_empty() {
            continue;
        }
        stream.advance_until(step, stop)?;
        let reads = coordinates(found, &Scope(stream.model()));
        for coord in &reads[usize::from(lhs && !reads.is_empty())..] {
            log.entry(coord_key(coord)).or_default().push(step)
        }
    }
    Some(log)
}
pub fn fill_order(cells: &[DpCellView]) -> HashMap<String, usize> {
    let mut steps = cells
        .iter()
        .filter_map(|c| c.write_step)
        .collect::<Vec<_>>();
    steps.sort_unstable();
    steps.dedup();
    let rank: HashMap<_, _> = steps.iter().enumerate().map(|(i, s)| (*s, i + 1)).collect();
    cells
        .iter()
        .filter_map(|c| c.write_step.map(|s| (coord_key(&c.coord), rank[&s])))
        .collect()
}
pub fn read_counts(log: &ReadSteps, step: usize) -> HashMap<String, usize> {
    log.iter()
        .filter_map(|(k, v)| {
            // Steps ascend.
            let n = v.partition_point(|&s| s <= step);
            (n > 0).then(|| (k.clone(), n))
        })
        .collect()
}
pub(super) fn int_env(s: &Session, step: usize) -> HashMap<String, i64> {
    let mut arena = crate::model::CellArena::default();
    let mem = s.model_at(step, &mut arena);
    let Some(frame) = mem.frames.last() else {
        return HashMap::new();
    };
    let ints = mem.cells.cells(frame.cells).iter();
    ints.filter_map(|c| Some((mem.cells.get(c.name).to_owned(), shown_int(c, &mem)?)))
        .collect()
}
fn shown_int(c: &Cell, m: &VisualMemory) -> Option<i64> {
    m.cells.get(c.display_value).parse().ok()
}
/// The names the innermost frame sees, read off a model: its integers, and
/// arrays of it or of the program. The last cell of a name counts.
pub(super) struct Scope<'a>(pub &'a VisualMemory);
impl Scope<'_> {
    fn locals(&self) -> &[Cell] {
        let m = self.0;
        m.frames.last().map_or(&[], |f| m.cells.cells(f.cells))
    }
    fn named(&self, c: &Cell, name: &str) -> bool {
        self.0.cells.get(c.name) == name
    }
    /// The elements of an array that has any.
    fn elements(&self, c: &Cell) -> Option<&[Cell]> {
        let m = self.0;
        if c.kind != Kind::Array && c.container_kind.is_none_or(|k| m.cells.get(k) != "vector") {
            return None;
        }
        Some(m.cells.cells(c.children?)).filter(|xs| !xs.is_empty())
    }
}
impl Names for Scope<'_> {
    fn int(&self, name: &str) -> Option<i64> {
        let mut cells = self.locals().iter().rev().filter(|c| self.named(c, name));
        cells.find_map(|c| shown_int(c, self.0))
    }
    fn element(&self, name: &str, path: &[i64]) -> Option<i64> {
        let m = self.0;
        let globals = m.cells.cells(m.globals).iter();
        let mut c = globals
            .chain(self.locals())
            .rev()
            .find(|c| self.named(c, name) && self.elements(c).is_some())?;
        for &i in path {
            c = self.elements(c)?.get(usize::try_from(i).ok()?)?;
        }
        if self.elements(c).is_some() {
            return None;
        }
        shown_int(c, m)
    }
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
pub(super) fn coord_key(c: &Coord) -> String {
    c.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}
pub(crate) fn source_lines(s: &Session) -> Vec<String> {
    s.source().lines().map(str::to_owned).collect()
}
