//! Linked-list, tree, and trie shape detection ported from `viz/shapes.ts`.
use crate::model::{Addr, Cell, Kind, VisualMemory};
use crate::session::Session;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ShapeKind {
    List,
    Tree,
    Trie,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ShapeInfo {
    pub confirmed: HashMap<String, ShapeKind>,
    pub first_seen: HashMap<String, usize>,
    pub self_names: HashMap<String, HashSet<String>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ShapeEdge {
    #[serde(rename = "fromId")]
    pub from_id: String,
    #[serde(rename = "toId")]
    pub to_id: String,
    pub member: String,
    #[serde(rename = "memberCellId")]
    pub member_cell_id: String,
    pub slot: usize,
    #[serde(rename = "cycleBack", skip_serializing_if = "is_false")]
    pub cycle_back: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}
fn is_false(v: &bool) -> bool {
    !*v
}

#[derive(Debug, Clone, Serialize)]
pub struct ShapeNode {
    pub id: String,
    pub address: String,
    pub label: String,
    #[serde(rename = "payloadIds")]
    pub payload_ids: Vec<String>,
    pub terminal: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ShapeModel {
    pub kind: ShapeKind,
    #[serde(rename = "typeName")]
    pub type_name: String,
    pub nodes: Vec<ShapeNode>,
    pub edges: Vec<ShapeEdge>,
    pub groups: Vec<Vec<String>>,
    pub detached: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateGroup {
    pub kind: ShapeKind,
    pub type_name: String,
    pub ids: Vec<String>,
    pub self_names: Vec<String>,
    pub array_count: usize,
}

/// Directly typed self-pointer members of one decoded struct cell. This
/// low-level helper intentionally does not guess from null generic pointers.
pub fn self_ptr_members(m: &VisualMemory, index: u32) -> Vec<u32> {
    let c = m.cells.cell(index);
    let Some(ty) = c.ty else { return vec![] };
    let own = base(m.cells.get(ty));
    let Some(r) = c.children else { return vec![] };
    m.cells
        .cells(r)
        .iter()
        .enumerate()
        .filter_map(|(i, x)| {
            x.ty.is_some_and(|t| typed_self(own, m.cells.get(t)))
                .then_some(r.start + i as u32)
        })
        .collect()
}

/// Per-cell candidacy for clients that are not yet able to use whole-trace
/// confirmation. Full analysis still groups nodes and considers address proof.
pub fn candidate_kind(m: &VisualMemory, index: u32) -> Option<ShapeKind> {
    let c = m.cells.cell(index);
    if c.kind != Kind::Struct {
        return None;
    }
    let Some(r) = c.children else { return None };
    let ty = c.ty.map(|t| base(m.cells.get(t))).unwrap_or("");
    let children = m.cells.cells(r);
    if children.iter().any(|a| {
        a.kind == Kind::Array
            && a.children.is_some_and(|ar| {
                m.cells
                    .cells(ar)
                    .iter()
                    .any(|e| e.ty.is_some_and(|t| typed_self(ty, m.cells.get(t))))
            })
    }) {
        return Some(ShapeKind::Trie);
    }
    match self_ptr_members(m, index).len() {
        1 => Some(ShapeKind::List),
        2 => Some(ShapeKind::Tree),
        _ => None,
    }
}

/// Visible candidate type groups discovered in one memory snapshot.
pub fn collect_groups(m: &VisualMemory) -> Vec<CandidateGroup> {
    groups(m, None)
        .into_iter()
        .map(|g| CandidateGroup {
            kind: g.kind,
            type_name: g.name,
            ids: g.cells.iter().map(|c| c.id.clone()).collect(),
            self_names: g.self_names.into_iter().collect(),
            array_count: g.array_count,
        })
        .collect()
}

/// Build trie child edges for a type group in a single snapshot.
pub fn build_trie_edges(m: &VisualMemory, type_name: &str) -> Vec<ShapeEdge> {
    groups(m, None)
        .into_iter()
        .find(|g| g.name == type_name && g.kind == ShapeKind::Trie)
        .map(|g| trie_edges(&g))
        .unwrap_or_default()
}

#[derive(Clone)]
struct MCell {
    id: String,
    name: String,
    kind: Kind,
    addr: Option<String>,
    ty: Option<String>,
    value: String,
    target: Option<String>,
    children: Vec<MCell>,
}
impl MCell {
    fn from(a: &crate::model::CellArena, c: &Cell) -> Self {
        Self {
            id: a.get(c.id).to_owned(),
            name: a.get(c.name).to_owned(),
            kind: c.kind,
            addr: c.address.map(|x| addr(a, x)),
            ty: c.ty.map(|x| a.get(x).to_owned()),
            value: a.get(c.display_value).to_owned(),
            target: c.target_address.map(|x| addr(a, x)),
            children: c
                .children
                .map(|r| a.cells(r).iter().map(|x| Self::from(a, x)).collect())
                .unwrap_or_default(),
        }
    }
}
fn addr(a: &crate::model::CellArena, x: Addr) -> String {
    match x {
        Addr::Num(n) => format!("0x{n:X}"),
        Addr::Text(s) => a.get(s).to_owned(),
    }
}
#[derive(Clone)]
struct Group {
    kind: ShapeKind,
    name: String,
    cells: Vec<MCell>,
    self_names: HashSet<String>,
    array_count: usize,
}

fn base(t: &str) -> &str {
    t.strip_prefix("struct ")
        .or_else(|| t.strip_prefix("class "))
        .unwrap_or(t)
        .trim()
}
fn typed_self(own: &str, t: &str) -> bool {
    let t = t.trim();
    let t = t
        .strip_prefix("struct ")
        .or_else(|| t.strip_prefix("class "))
        .unwrap_or(t)
        .trim();
    t.strip_suffix('*').is_some_and(|x| x.trim() == own)
}
fn direct_cells(m: &VisualMemory) -> Vec<MCell> {
    let a = &m.cells;
    let mut out = Vec::new();
    fn add(a: &crate::model::CellArena, c: &Cell, o: &mut Vec<MCell>) {
        let n = MCell::from(a, c);
        if n.kind == Kind::Struct && n.addr.is_some() {
            o.push(n.clone())
        }
        if n.kind == Kind::Array {
            if n.children.len() == 1
                && n.children[0].kind == Kind::Struct
                && n.addr.is_some()
                && n.children[0].addr == n.addr
            {
                let mut x = n.children[0].clone();
                x.id = n.id.clone();
                o.push(x)
            } else {
                for ch in &n.children {
                    if ch.kind == Kind::Struct && ch.addr.is_some() {
                        o.push(ch.clone())
                    }
                }
            }
        }
    }
    for i in m.heap.indices() {
        add(a, a.cell(i as u32), &mut out)
    }
    out
}
fn self_names(cells: &[MCell]) -> HashSet<String> {
    let addrs: HashSet<_> = cells.iter().filter_map(|c| c.addr.as_deref()).collect();
    let own = cells
        .first()
        .and_then(|c| c.ty.as_deref())
        .map(base)
        .unwrap_or("");
    let mut names = HashSet::new();
    for c in cells {
        for m in &c.children {
            if m.ty.as_deref().is_some_and(|t| typed_self(own, t))
                || (m.ty.as_deref() == Some("pointer")
                    && m.target.as_deref().is_some_and(|x| addrs.contains(x)))
            {
                names.insert(m.name.clone());
            }
        }
    }
    names
}
fn groups(
    m: &VisualMemory,
    override_names: Option<&HashMap<String, HashSet<String>>>,
) -> Vec<Group> {
    let mut by: HashMap<String, Vec<MCell>> = HashMap::new();
    for c in direct_cells(m) {
        let n = c.ty.as_deref().map(base).unwrap_or("").to_owned();
        if !n.is_empty() {
            by.entry(n).or_default().push(c)
        }
    }
    let mut out = Vec::new();
    for (name, cells) in by {
        let mut trie = None;
        for c in &cells {
            for a in &c.children {
                if a.kind == Kind::Array
                    && a.children.iter().any(|e| {
                        e.ty.as_deref().is_some_and(|t| typed_self(&name, t))
                            || (e.ty.as_deref() == Some("pointer")
                                && e.target.as_deref().is_some_and(|x| {
                                    cells.iter().any(|n| n.addr.as_deref() == Some(x))
                                }))
                    })
                {
                    trie = Some((a.name.clone(), a.children.len()));
                    break;
                }
            }
            if trie.is_some() {
                break;
            }
        }
        if let Some((arr, count)) = trie {
            out.push(Group {
                kind: ShapeKind::Trie,
                name,
                cells,
                self_names: HashSet::from([arr]),
                array_count: count,
            });
            continue;
        }
        let names = override_names
            .and_then(|m| m.get(&name))
            .cloned()
            .unwrap_or_else(|| self_names(&cells));
        if names.len() == 1 || names.len() == 2 {
            out.push(Group {
                kind: if names.len() == 1 {
                    ShapeKind::List
                } else {
                    ShapeKind::Tree
                },
                name,
                cells,
                self_names: names,
                array_count: 0,
            })
        }
    }
    out
}
fn members<'a>(c: &'a MCell, names: &HashSet<String>) -> Vec<&'a MCell> {
    c.children
        .iter()
        .filter(|m| names.contains(&m.name))
        .collect()
}
fn edges(g: &Group) -> Vec<ShapeEdge> {
    let by: HashMap<_, _> = g
        .cells
        .iter()
        .filter_map(|c| c.addr.as_deref().map(|a| (a, c)))
        .collect();
    let mut out = Vec::new();
    for c in &g.cells {
        for (slot, m) in members(c, &g.self_names).into_iter().enumerate() {
            if let Some(t) = m.target.as_deref().and_then(|a| by.get(a)) {
                out.push(ShapeEdge {
                    from_id: c.id.clone(),
                    to_id: t.id.clone(),
                    member: m.name.clone(),
                    member_cell_id: m.id.clone(),
                    slot,
                    cycle_back: false,
                    label: None,
                })
            }
        }
    }
    out
}
fn trie_edges(g: &Group) -> Vec<ShapeEdge> {
    let by: HashMap<_, _> = g
        .cells
        .iter()
        .filter_map(|c| c.addr.as_deref().map(|a| (a, c)))
        .collect();
    let arr = g.self_names.iter().next().cloned().unwrap_or_default();
    let mut out = Vec::new();
    for c in &g.cells {
        if let Some(a) = c
            .children
            .iter()
            .find(|x| x.name == arr && x.kind == Kind::Array)
        {
            for (i, e) in a.children.iter().enumerate() {
                if let Some(t) = e.target.as_deref().and_then(|x| by.get(x)) {
                    out.push(ShapeEdge {
                        from_id: c.id.clone(),
                        to_id: t.id.clone(),
                        member: format!("{arr}[{i}]"),
                        member_cell_id: e.id.clone(),
                        slot: i,
                        cycle_back: false,
                        label: Some(if g.array_count == 26 {
                            char::from(b'a' + i as u8).to_string()
                        } else {
                            i.to_string()
                        }),
                    })
                }
            }
        }
    }
    out
}
fn degree(cells: &[MCell], es: &[ShapeEdge]) -> HashMap<String, usize> {
    let mut d: HashMap<_, _> = cells.iter().map(|c| (c.id.clone(), 0)).collect();
    for e in es {
        *d.entry(e.to_id.clone()).or_default() += 1
    }
    d
}
fn fingers(m: &VisualMemory, ids: &HashSet<String>) -> HashSet<String> {
    m.links
        .iter()
        .filter(|l| !m.cells.get(l.from_id).starts_with("heap-"))
        .map(|l| m.cells.get(l.to_id).to_owned())
        .filter(|id| ids.contains(id))
        .collect()
}
fn label_node(c: &MCell, g: &Group) -> ShapeNode {
    let payload: Vec<_> = c
        .children
        .iter()
        .filter(|m| !g.self_names.contains(&m.name))
        .collect();
    let mut leaves = Vec::new();
    fn flatten(c: &MCell, o: &mut Vec<String>) {
        if c.children.is_empty() {
            o.push(c.id.clone())
        } else {
            for x in &c.children {
                flatten(x, o)
            }
        }
    }
    for p in &payload {
        flatten(p, &mut leaves)
    }
    let terminal = g.kind == ShapeKind::Trie
        && payload
            .iter()
            .any(|p| p.ty.as_deref() == Some("bool") && p.value == "true");
    let parts: Vec<_> = if g.kind == ShapeKind::Trie {
        payload
            .iter()
            .filter(|p| p.ty.as_deref() != Some("bool"))
            .map(|p| p.value.as_str())
            .collect()
    } else {
        payload.iter().map(|p| p.value.as_str()).collect()
    };
    ShapeNode {
        id: c.id.clone(),
        address: c.addr.clone().unwrap_or_default(),
        label: if parts.is_empty() {
            if g.kind == ShapeKind::Trie {
                String::new()
            } else {
                c.value.clone()
            }
        } else {
            parts.join(", ")
        },
        payload_ids: leaves,
        terminal,
    }
}
fn build_shape(g: &Group, m: &VisualMemory, mut es: Vec<ShapeEdge>) -> ShapeModel {
    let indeg = degree(&g.cells, &es);
    let ids: HashSet<_> = g.cells.iter().map(|c| c.id.clone()).collect();
    let f = fingers(m, &ids);
    let mut groups = Vec::<Vec<String>>::new();
    let mut seen = HashSet::new();
    if g.kind == ShapeKind::List {
        let next: HashMap<_, _> = es
            .iter()
            .map(|e| (e.from_id.clone(), e.to_id.clone()))
            .collect();
        let heads: Vec<_> = g
            .cells
            .iter()
            .filter(|c| indeg.get(&c.id) == Some(&0))
            .map(|c| c.id.clone())
            .collect();
        for h in heads
            .iter()
            .filter(|h| f.contains(*h))
            .chain(heads.iter())
            .chain(g.cells.iter().map(|c| &c.id))
        {
            if seen.contains(h) {
                continue;
            }
            let mut chain = Vec::new();
            let mut cur = Some(h.clone());
            while let Some(id) = cur {
                if !seen.insert(id.clone()) {
                    if let Some(e) = es
                        .iter_mut()
                        .find(|e| e.from_id == *chain.last().unwrap_or(&id) && e.to_id == id)
                    {
                        e.cycle_back = true
                    }
                    break;
                }
                chain.push(id.clone());
                cur = next.get(&id).cloned()
            }
            groups.push(chain)
        }
    } else {
        let mut kids: HashMap<String, Vec<String>> = HashMap::new();
        for e in &es {
            kids.entry(e.from_id.clone())
                .or_default()
                .push(e.to_id.clone())
        }
        for v in kids.values_mut() {
            v.sort_by_key(|id| {
                es.iter()
                    .find(|e| e.to_id == *id)
                    .map(|e| std::cmp::Reverse(e.slot))
                    .unwrap_or(std::cmp::Reverse(0))
            })
        }
        let roots: Vec<_> = g
            .cells
            .iter()
            .filter(|c| indeg.get(&c.id) == Some(&0))
            .map(|c| c.id.clone())
            .collect();
        let mut todo = roots
            .iter()
            .filter(|r| f.contains(*r))
            .chain(roots.iter())
            .cloned()
            .chain(g.cells.iter().map(|c| &c.id).cloned());
        while let Some(root) = todo.next() {
            if !seen.insert(root.clone()) {
                continue;
            }
            let mut order = Vec::new();
            let mut stack = vec![root];
            while let Some(id) = stack.pop() {
                if !seen.insert(id.clone()) && !order.is_empty() {
                    continue;
                }
                order.push(id.clone());
                if let Some(ks) = kids.get(&id) {
                    for k in ks.iter().rev() {
                        if !seen.contains(k) {
                            stack.push(k.clone())
                        }
                    }
                }
            }
            groups.push(order)
        }
    }
    let detached = groups
        .iter()
        .filter(|gr| !gr.iter().any(|id| f.contains(id)))
        .flatten()
        .cloned()
        .collect();
    ShapeModel {
        kind: g.kind,
        type_name: g.name.clone(),
        nodes: g.cells.iter().map(|c| label_node(c, g)).collect(),
        edges: es,
        groups,
        detached,
    }
}

fn confirm(g: &Group) -> bool {
    let es = if g.kind == ShapeKind::Trie {
        trie_edges(g)
    } else {
        edges(g)
    };
    let indeg = degree(&g.cells, &es);
    if g.kind != ShapeKind::List {
        if indeg.values().any(|d| *d > 1) {
            return false;
        }
        let mut todo: Vec<_> = g
            .cells
            .iter()
            .filter(|c| indeg.get(&c.id) == Some(&0))
            .map(|c| c.id.clone())
            .collect();
        let mut seen = HashSet::new();
        while let Some(id) = todo.pop() {
            if !seen.insert(id.clone()) {
                return false;
            }
            todo.extend(
                es.iter()
                    .filter(|e| e.from_id == id)
                    .map(|e| e.to_id.clone()),
            )
        }
        return seen.len() == g.cells.len();
    }
    let mut next: HashMap<String, String> = HashMap::new();
    for e in es {
        next.insert(e.from_id, e.to_id);
    }
    let mut owner = HashMap::<String, usize>::new();
    let mut chain = 0;
    let mut starts: Vec<_> = g
        .cells
        .iter()
        .filter(|c| indeg.get(&c.id) == Some(&0))
        .map(|c| c.id.clone())
        .collect();
    starts.extend(g.cells.iter().map(|c| c.id.clone()));
    for start in starts {
        if owner.contains_key(&start) {
            continue;
        }
        let mut id = Some(start);
        while let Some(x) = id {
            if let Some(old) = owner.get(&x) {
                if *old != chain {
                    return false;
                }
                break;
            }
            owner.insert(x.clone(), chain);
            id = next.get(&x).cloned()
        }
        chain += 1
    }
    true
}

/// One whole-trace pass: first allocations, self-member evidence, and sticky confirmations.
pub fn confirm_shape_types(s: &Session) -> ShapeInfo {
    let mut info = ShapeInfo::default();
    let mut all: HashMap<String, Vec<MCell>> = HashMap::new();
    let mut arena = crate::model::CellArena::default();
    for step in 0..s.rows() {
        let m = s.model_at(step, &mut arena);
        for i in m.heap.indices() {
            let c = m.cells.cell(i as u32);
            if let Some(a) = c.address.map(|x| addr(&m.cells, x)) {
                info.first_seen.entry(a).or_insert(step);
            }
        }
        for c in direct_cells(&m) {
            let t = c.ty.as_deref().map(base).unwrap_or("").to_owned();
            all.entry(t).or_default().push(c)
        }
        arena = m.into_arena();
    }
    for (t, c) in &all {
        let n = self_names(c);
        if n.len() == 1 || n.len() == 2 {
            info.self_names.insert(t.clone(), n);
        }
    }
    if all.is_empty() {
        return info;
    }
    drop(all);
    for step in 0..s.rows() {
        let m = s.model_at(step, &mut arena);
        for g in groups(&m, Some(&info.self_names)) {
            if !info.confirmed.contains_key(&g.name) && confirm(&g) {
                info.confirmed.insert(g.name.clone(), g.kind);
            }
        }
        arena = m.into_arena();
    }
    info
}

/// Build the shape overlay for one visible step using whole-trace confirmation.
pub fn shapes_at(s: &Session, step: usize) -> Vec<ShapeModel> {
    let info = s.shape_info();
    let mut arena = crate::model::CellArena::default();
    let m = s.model_at(step, &mut arena);
    shapes_in(&m, info)
}
pub fn shapes_in(m: &VisualMemory, info: &ShapeInfo) -> Vec<ShapeModel> {
    groups(m, Some(&info.self_names))
        .into_iter()
        .filter(|g| info.confirmed.get(&g.name) == Some(&g.kind))
        .map(|g| {
            let e = if g.kind == ShapeKind::Trie {
                trie_edges(&g)
            } else {
                edges(&g)
            };
            build_shape(&g, m, e)
        })
        .collect()
}
