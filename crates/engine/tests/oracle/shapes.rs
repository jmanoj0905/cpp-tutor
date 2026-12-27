//! Frozen full-decode scan used only by `analysis_oracle`.
use engine::{
    analysis::shapes::{ShapeEdge, ShapeInfo, ShapeKind},
    model::{Addr, Cell, Kind, VisualMemory},
    Session,
};
use std::collections::{HashMap, HashSet};

#[derive(Clone)]
struct MCell {
    id: String,
    name: String,
    kind: Kind,
    addr: Option<String>,
    ty: Option<String>,
    target: Option<String>,
    children: Vec<MCell>,
}

impl MCell {
    fn from(a: &engine::model::CellArena, c: &Cell) -> Self {
        Self {
            id: a.get(c.id).to_owned(),
            name: a.get(c.name).to_owned(),
            kind: c.kind,
            addr: c.address.map(|x| addr(a, x)),
            ty: c.ty.map(|x| a.get(x).to_owned()),
            target: c.target_address.map(|x| addr(a, x)),
            children: c
                .children
                .map(|r| a.cells(r).iter().map(|x| Self::from(a, x)).collect())
                .unwrap_or_default(),
        }
    }
}

fn addr(a: &engine::model::CellArena, x: Addr) -> String {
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
    fn add(a: &engine::model::CellArena, c: &Cell, o: &mut Vec<MCell>) {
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
                    role: Default::default(),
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
                        role: Default::default(),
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

pub fn confirm_shape_types(s: &Session) -> ShapeInfo {
    let mut info = ShapeInfo::default();
    let mut all: HashMap<String, Vec<MCell>> = HashMap::new();
    let mut arena = engine::model::CellArena::default();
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
