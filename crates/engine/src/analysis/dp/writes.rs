use super::code::{Code, ControlReads};
use crate::analysis::dp::{count_subscripts, is_assignment_lhs, statement_at_exec_line, Coord};
use crate::analysis::Stop;
use crate::fxhash::{FxHashMap, FxHashSet};
use crate::model::{Addr, Cell, Kind, VisualMemory};
use crate::session::Session;
use crate::stream::{Change, ModelStream, SLOTS};
use serde::{Deserialize, Serialize};
use smallvec::{smallvec, SmallVec};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DpWrite {
    pub step: usize,
    pub coord: Coord,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrackedTable {
    pub cell_id: String,
    pub name: String,
    pub max_dims: Vec<usize>,
    pub writes: Vec<DpWrite>,
    pub write_steps: HashSet<usize>,
    pub self_ref_steps: HashSet<usize>,
    pub write_depths: HashSet<usize>,
    pub write_funcs: HashSet<String>,
    pub self_ref_funcs: HashSet<String>,
    pub keyed: bool,
    /// Some write computes its entry from another entry of the table.
    pub from_other_key: bool,
    pub key_order: Vec<String>,
}
pub type ReadMatcher = fn(&str, &str) -> bool;
pub fn subscript_read(text: &str, name: &str) -> bool {
    count_subscripts(text, name) > 0
}
pub fn keyed_read(text: &str, name: &str) -> bool {
    subscript_read(text, name)
        || ["count", "find"].iter().any(|method| {
            text.contains(&format!("{name}.{method}( "))
                || text.contains(&format!("{name}.{method}("))
        })
}

/// One element of a table in a stream slot's model.
struct Leaf {
    cell: u32,
    /// Its id's index in [`Writes::last`].
    id: u32,
    table: u32,
    coord: SmallVec<[i64; 2]>,
}
/// One table in a stream slot's model.
struct Table {
    id: String,
    name: String,
    dims: Vec<usize>,
    leaves: Range<usize>,
    from: Origin,
}
/// Where the values last compared under a table's id came from. Two scopes
/// can give two arrays one id; the same place means the same values, which
/// the stream keeps track of.
#[derive(Clone, Copy, PartialEq)]
struct Origin {
    address: Option<u64>,
    /// The stream names every element that changes.
    followed: bool,
}
impl Origin {
    /// Whether values compared at `self` say nothing about those here.
    fn differs(self, here: Origin) -> bool {
        self != here || !here.followed || here.address.is_none()
    }
}
/// The tables of one stream slot.
#[derive(Default)]
struct Layout {
    tables: Vec<Table>,
    leaves: Vec<Leaf>,
    /// Cell and leaf, by cell.
    by_cell: Vec<(u32, u32)>,
}

/// The last value of every element ever shown, across slots.
#[derive(Default)]
struct Writes {
    ids: FxHashMap<Box<str>, u32>,
    last: Vec<Option<String>>,
    origins: FxHashMap<String, Origin>,
    /// This step's writes: table and coordinate.
    found: Vec<(u32, SmallVec<[i64; 2]>)>,
}

impl Writes {
    fn compare(&mut self, mem: &VisualMemory, leaf: &Leaf) {
        let value = mem.cells.get(mem.cells.cell(leaf.cell).display_value);
        match &mut self.last[leaf.id as usize] {
            Some(old) if old == value => {}
            Some(old) => {
                old.clear();
                old.push_str(value);
                if value != "<UNINITIALIZED>" {
                    self.found.push((leaf.table, leaf.coord.clone()));
                }
            }
            new => *new = Some(value.to_owned()),
        }
    }

    /// The tables of a newly decoded model.
    fn layout(&mut self, mem: &VisualMemory, numbers: &FxHashSet<u32>) -> Layout {
        let mut l = Layout::default();
        for root in roots(mem) {
            visit_array(root, mem, &mut l);
        }
        // The last of several elements or tables with one id counts.
        let mut owner: FxHashMap<u32, usize> = FxHashMap::default();
        for (i, leaf) in l.leaves.iter_mut().enumerate() {
            let id = mem.cells.get(mem.cells.cell(leaf.cell).id);
            leaf.id = match self.ids.get(id) {
                Some(&k) => k,
                None => {
                    let k = self.last.len() as u32;
                    self.ids.insert(id.into(), k);
                    self.last.push(None);
                    k
                }
            };
            owner.insert(leaf.id, i);
        }
        if owner.len() < l.leaves.len() {
            let mut i = 0;
            let mut kept = 0;
            let mut starts = vec![0; l.leaves.len() + 1];
            l.leaves.retain(|leaf| {
                let keep = owner[&leaf.id] == i;
                kept += usize::from(keep);
                i += 1;
                starts[i] = kept;
                keep
            });
            for t in &mut l.tables {
                t.leaves = starts[t.leaves.start]..starts[t.leaves.end];
            }
        }
        let cells = l.leaves.iter().enumerate();
        l.by_cell = cells.map(|(i, x)| (x.cell, i as u32)).collect();
        l.by_cell.sort_unstable();
        for t in &mut l.tables {
            let mut leaves = l.leaves[t.leaves.clone()].iter();
            t.from.followed = leaves.all(|x| numbers.contains(&x.cell));
        }
        l
    }
}

pub fn collect_writes(
    s: &Session,
    lines: &[String],
    statements: &[String],
) -> HashMap<String, TrackedTable> {
    collect_writes_until(s, lines, statements, &Stop::default()).expect("nothing stops it")
}

/// [`collect_writes`], or `None` once stopped.
pub fn collect_writes_until(
    s: &Session,
    lines: &[String],
    statements: &[String],
    stop: &Stop,
) -> Option<HashMap<String, TrackedTable>> {
    let code = Code::new(lines, statements);
    let mut control = ControlReads::new(&code, subscript_read);
    // Lines that mention a table twice, by line and name.
    let mut twice: HashMap<(i32, String), bool> = HashMap::new();
    let mut tracked: HashMap<String, TrackedTable> = HashMap::new();
    let mut writes = Writes::default();
    let mut layouts: [Layout; SLOTS] = Default::default();
    let mut stream = ModelStream::new(s);
    let mut slot = None;
    for step in 0..s.rows() {
        let touched = match stream.advance_until(step, stop)? {
            Change::Whole => None,
            Change::Values(v) => Some(SmallVec::<[u32; 32]>::from_slice(v)),
        };
        let now = stream.slot();
        if touched.is_none() {
            let numbers = stream.numbers();
            layouts[now] = writes.layout(stream.model(), &numbers);
        }
        let mem = stream.model();
        let l = &layouts[now];
        if touched.is_none() || slot != Some(now) {
            for t in &l.tables {
                let old = writes.origins.get_mut(&t.id);
                let whole = touched.is_none() || old.as_ref().is_none_or(|o| o.differs(t.from));
                match old {
                    Some(o) => *o = t.from,
                    None => {
                        writes.origins.insert(t.id.clone(), t.from);
                    }
                }
                if whole {
                    for leaf in &l.leaves[t.leaves.clone()] {
                        writes.compare(mem, leaf);
                    }
                }
            }
        }
        slot = Some(now);
        for cell in touched.iter().flatten() {
            if let Ok(i) = l.by_cell.binary_search_by_key(cell, |x| x.0) {
                writes.compare(mem, &l.leaves[l.by_cell[i].1 as usize]);
            }
        }
        if writes.found.is_empty() {
            continue;
        }
        let mut found = std::mem::take(&mut writes.found);
        let id = |t: u32| l.tables[t as usize].id.as_str();
        found.sort_by(|a, b| id(a.0).cmp(id(b.0)).then_with(|| a.1.cmp(&b.1)));
        for same in found.chunk_by(|a, b| id(a.0) == id(b.0)) {
            let table = id(same[0].0);
            // The last table with this id names it.
            let Some(Table { name, dims, .. }) = l.tables.iter().rfind(|t| t.id == table) else {
                continue;
            };
            let t = tracked
                .entry(table.to_owned())
                .or_insert_with(|| TrackedTable {
                    cell_id: table.to_owned(),
                    name: name.clone(),
                    ..Default::default()
                });
            t.max_dims = max_dims(&t.max_dims, dims);
            t.writes.extend(same.iter().map(|(_, coord)| DpWrite {
                step,
                coord: coord.to_vec(),
            }));
            t.write_steps.insert(step);
            let write_idx = step.saturating_sub(1);
            let prev = s.row(write_idx);
            let self_ref = *twice
                .entry((prev.line, name.clone()))
                .or_insert_with(|| count_subscripts(code.text(prev.line), name) >= 2)
                || control.before_write(s, write_idx, name);
            if self_ref {
                t.self_ref_steps.insert(step);
            }
            t.write_depths.insert(prev.frames.len());
            if let Some(frame) = prev.frames.last() {
                add(&mut t.write_funcs, &frame.name);
                if self_ref {
                    add(&mut t.self_ref_funcs, &frame.name);
                }
            }
        }
        found.clear();
        writes.found = found;
    }
    Some(tracked)
}
pub(super) fn add(set: &mut HashSet<String>, name: &str) {
    if !set.contains(name) {
        set.insert(name.to_owned());
    }
}

/// Whether the frame running at `write_idx` ran a control statement that
/// reads `name` before it, by walking back. [`ControlReads`] answers the
/// same for a whole trace.
pub fn self_ref_before_write(
    s: &Session,
    write_idx: usize,
    lines: &[String],
    statements: &[String],
    name: &str,
    matcher: ReadMatcher,
) -> bool {
    if write_idx < 1 {
        return false;
    }
    let Some(frame) = s.row(write_idx).frames.last() else {
        return false;
    };
    let id = frame.frame_id;
    for j in (0..write_idx).rev() {
        let row = s.row(j);
        if row
            .frames
            .get(id.depth.into())
            .is_none_or(|f| f.frame_id != id)
        {
            break;
        }
        let Some(top) = row.frames.last() else {
            continue;
        };
        if top.frame_id != id {
            continue;
        }
        let text = statement_at_exec_line(lines, statements, row.line);
        if !is_control_statement(&text) || is_assignment_lhs(&text, name) {
            continue;
        }
        if text.contains("return") {
            if returns_own_subscript(&text, name) {
                return true;
            } else {
                continue;
            }
        }
        if matcher(&text, name) {
            return true;
        }
    }
    false
}
pub fn is_control_statement(text: &str) -> bool {
    let t = text.trim_start();
    ["if", "while", "for", "return"]
        .iter()
        .any(|p| t.starts_with(p))
        || text.contains('?')
}
pub(super) fn returns_own_subscript(text: &str, name: &str) -> bool {
    text.split_once("return")
        .is_some_and(|(_, tail)| tail.trim_start().starts_with(&format!("{name}[")))
}
fn max_dims(a: &[usize], b: &[usize]) -> Vec<usize> {
    (0..a.len().max(b.len()))
        .map(|i| {
            a.get(i)
                .copied()
                .unwrap_or(0)
                .max(b.get(i).copied().unwrap_or(0))
        })
        .collect()
}
fn roots(mem: &VisualMemory) -> Vec<u32> {
    let mut out = mem
        .cells
        .cells(mem.globals)
        .iter()
        .enumerate()
        .map(|(i, _)| mem.globals.start + i as u32)
        .collect::<Vec<_>>();
    for f in &mem.frames {
        out.extend(f.cells.start..f.cells.start + f.cells.len)
    }
    out.extend(mem.heap.start..mem.heap.start + mem.heap.len);
    out
}
fn visit_array(id: u32, mem: &VisualMemory, l: &mut Layout) {
    let c = mem.cells.cell(id);
    if is_array(c, &mem.cells) {
        let first = l.leaves.len();
        if let Some(dims) = register_leaves(c, mem, l) {
            l.tables.push(Table {
                id: mem.cells.get(c.id).to_owned(),
                name: mem.cells.get(c.name).to_owned(),
                dims,
                leaves: first..l.leaves.len(),
                from: Origin {
                    address: match c.address {
                        Some(Addr::Num(n)) => Some(n),
                        _ => None,
                    },
                    followed: false,
                },
            });
        }
        return;
    }
    if let Some(kids) = c.children {
        for child in kids.indices() {
            visit_array(child as u32, mem, l)
        }
    }
}
fn is_array(c: &Cell, a: &crate::model::CellArena) -> bool {
    c.kind == Kind::Array || c.container_kind.is_some_and(|k| a.get(k) == "vector")
}
fn register_leaves(c: &Cell, mem: &VisualMemory, l: &mut Layout) -> Option<Vec<usize>> {
    let table = l.tables.len() as u32;
    let mut leaf = |cell: usize, coord: SmallVec<[i64; 2]>| {
        l.leaves.push(Leaf {
            cell: cell as u32,
            id: 0,
            table,
            coord,
        })
    };
    let childless = |x: &Cell| x.children.is_none_or(|r| r.len == 0);
    let kids = c.children?;
    let xs = mem.cells.cells(kids);
    if xs.is_empty() {
        return None;
    }
    if xs.iter().all(childless) {
        for (i, k) in kids.indices().enumerate() {
            leaf(k, smallvec![i as i64]);
        }
        return Some(vec![xs.len()]);
    }
    if xs.iter().all(|x| {
        is_array(x, &mem.cells)
            && x.children
                .is_some_and(|r| mem.cells.cells(r).iter().all(childless))
    }) {
        let mut cols = 0;
        for (i, row) in xs.iter().enumerate() {
            let row = row.children.unwrap_or_default();
            for (j, k) in row.indices().enumerate() {
                leaf(k, smallvec![i as i64, j as i64]);
            }
            cols = cols.max(row.len as usize);
        }
        return Some(vec![xs.len(), cols]);
    }
    None
}
