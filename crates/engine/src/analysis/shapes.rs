//! Linked-list, tree, and trie shape detection ported from `viz/shapes.ts`.
//! Beyond the site: a list may also point back or down (`lists.rs`), and its
//! nodes keep their places while it is turned around.
pub use super::lists::Role;
use super::lists::{arrange, LineBuilder, Lines, ListRoles};
use crate::analysis::Stop;
use crate::model::{Addr, Cell, CellArena, Kind, VisualMemory};
use crate::session::Session;
use crate::stream::{Change, ModelStream};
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
    /// The lists that point more than one way.
    #[serde(skip)]
    pub roles: HashMap<String, ListRoles>,
    /// Where the nodes of each list type stand.
    #[serde(skip)]
    pub lines: HashMap<String, Lines>,
    /// Nodes are labelled as the site did: with pointers to nothing, and
    /// without the letters of a trie, which it wrote by the lines only.
    #[serde(skip)]
    pub as_site: bool,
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
    #[serde(skip)]
    pub role: Role,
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
    let r = c.children?;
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
    groups(m, None, None)
        .into_iter()
        .map(|g| CandidateGroup {
            kind: g.kind,
            type_name: g.name.to_owned(),
            ids: g.cells.iter().map(|c| c.id.to_owned()).collect(),
            self_names: g.self_names.into_iter().collect(),
            array_count: g.array_count,
        })
        .collect()
}

/// Build trie child edges for a type group in a single snapshot.
pub fn build_trie_edges(m: &VisualMemory, type_name: &str) -> Vec<ShapeEdge> {
    groups(m, None, None)
        .into_iter()
        .find(|g| g.name == type_name && g.kind == ShapeKind::Trie)
        .map(|g| edges(&g, &links(&g)))
        .unwrap_or_default()
}

/// An address, comparable without formatting it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Place<'a> {
    Num(u64),
    Text(&'a str),
}
impl std::fmt::Display for Place<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Place::Num(n) => write!(f, "0x{n:X}"),
            Place::Text(s) => f.write_str(s),
        }
    }
}
/// A cell read in place. A block holding one struct is that struct under the
/// block's id.
#[derive(Clone, Copy)]
struct MCell<'a> {
    a: &'a CellArena,
    c: &'a Cell,
    id: &'a str,
}
impl<'a> MCell<'a> {
    fn new(a: &'a CellArena, c: &'a Cell) -> Self {
        MCell {
            a,
            c,
            id: a.get(c.id),
        }
    }
    fn place(self, x: Option<Addr>) -> Option<Place<'a>> {
        x.map(|x| match x {
            Addr::Num(n) => Place::Num(n),
            Addr::Text(s) => Place::Text(self.a.get(s)),
        })
    }
    fn name(self) -> &'a str {
        self.a.get(self.c.name)
    }
    fn addr(self) -> Option<Place<'a>> {
        self.place(self.c.address)
    }
    fn target(self) -> Option<Place<'a>> {
        self.place(self.c.target_address)
    }
    fn ty(self) -> Option<&'a str> {
        self.c.ty.map(|t| self.a.get(t))
    }
    fn value(self) -> &'a str {
        self.a.get(self.c.display_value)
    }
    fn children(self) -> impl ExactSizeIterator<Item = MCell<'a>> {
        let kids = self.c.children.map_or(&[][..], |r| self.a.cells(r));
        kids.iter().map(move |c| MCell::new(self.a, c))
    }
}
struct Group<'a> {
    kind: ShapeKind,
    name: &'a str,
    cells: Vec<MCell<'a>>,
    self_names: HashSet<String>,
    array_count: usize,
    roles: Option<&'a ListRoles>,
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
fn direct_cells(m: &VisualMemory) -> Vec<MCell<'_>> {
    let mut out = Vec::new();
    for c in m.cells.cells(m.heap) {
        let n = MCell::new(&m.cells, c);
        let node = |c: MCell| c.c.kind == Kind::Struct && c.c.address.is_some();
        if node(n) {
            out.push(n)
        }
        if c.kind == Kind::Array {
            let mut kids = n.children();
            match kids.len() {
                1 => {
                    let only = kids.next().expect("one child");
                    if node(only) {
                        let same = only.addr() == n.addr();
                        out.push(MCell {
                            id: if same { n.id } else { only.id },
                            ..only
                        })
                    }
                }
                _ => out.extend(kids.filter(|c| node(*c))),
            }
        }
    }
    out
}
/// Members that point to their own type, going by all of `cells`.
fn self_names(own: &str, cells: &[MCell]) -> HashSet<String> {
    let mut seen = Evidence::default();
    for c in cells {
        seen.add(own, *c);
    }
    seen.names()
}
/// What says that a member of a type points to that type: its declared type,
/// or a target that is, at some time, a value of the type.
#[derive(Default)]
struct Evidence {
    places: HashSet<u64>,
    typed: HashSet<String>,
    targets: HashMap<String, HashSet<u64>>,
}
impl Evidence {
    fn add(&mut self, own: &str, c: MCell) {
        if let Some(Addr::Num(n)) = c.c.address {
            self.places.insert(n);
        }
        for m in c.children() {
            let Some(ty) = m.ty() else { continue };
            if typed_self(own, ty) {
                if !self.typed.contains(m.name()) {
                    self.typed.insert(m.name().to_owned());
                }
            } else if let ("pointer", Some(Addr::Num(to))) = (ty, m.c.target_address) {
                if let Some(t) = self.targets.get_mut(m.name()) {
                    t.insert(to);
                } else {
                    self.targets
                        .insert(m.name().to_owned(), HashSet::from([to]));
                }
            }
        }
    }
    fn names(self) -> HashSet<String> {
        let places = self.places;
        let mut names = self.typed;
        names.extend(
            self.targets
                .into_iter()
                .filter(|(_, to)| !to.is_disjoint(&places))
                .map(|(name, _)| name),
        );
        names
    }
}
fn groups<'a>(
    m: &'a VisualMemory,
    override_names: Option<&HashMap<String, HashSet<String>>>,
    roles: Option<&'a HashMap<String, ListRoles>>,
) -> Vec<Group<'a>> {
    let mut by: HashMap<&str, Vec<MCell>> = HashMap::new();
    for c in direct_cells(m) {
        let n = c.ty().map(base).unwrap_or("");
        if !n.is_empty() {
            by.entry(n).or_default().push(c)
        }
    }
    let mut out = Vec::new();
    for (name, cells) in by {
        let mut places = None;
        let mut trie = None;
        for a in cells.iter().flat_map(|c| c.children()) {
            if a.c.kind == Kind::Array
                && a.children().any(|e| {
                    e.ty().is_some_and(|t| typed_self(name, t))
                        || (e.ty() == Some("pointer")
                            && e.target().is_some_and(|x| {
                                places
                                    .get_or_insert_with(|| {
                                        cells.iter().map(|c| c.addr()).collect::<HashSet<_>>()
                                    })
                                    .contains(&Some(x))
                            }))
                })
            {
                trie = Some((a.name().to_owned(), a.children().len()));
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
                roles: None,
            });
            continue;
        }
        let names = override_names
            .and_then(|m| m.get(name))
            .cloned()
            .unwrap_or_else(|| self_names(name, &cells));
        let roles = roles.and_then(|r| r.get(name));
        if names.len() == 1 || names.len() == 2 || roles.is_some() {
            out.push(Group {
                kind: if names.len() == 1 || roles.is_some() {
                    ShapeKind::List
                } else {
                    ShapeKind::Tree
                },
                name,
                cells,
                self_names: names,
                array_count: 0,
                roles,
            })
        }
    }
    out
}
/// An edge between two of a group's cells, by index, with the member cell
/// that makes it.
struct Link<'a> {
    from: usize,
    to: usize,
    slot: usize,
    member: MCell<'a>,
    role: Role,
}
fn links<'a>(g: &Group<'a>) -> Vec<Link<'a>> {
    let by: HashMap<_, _> = g
        .cells
        .iter()
        .enumerate()
        .filter_map(|(i, c)| c.addr().map(|a| (a, i)))
        .collect();
    let mut out = Vec::new();
    for (from, c) in g.cells.iter().enumerate() {
        let mut add = |slot: usize, member: MCell<'a>, role: Role| {
            if let Some(&to) = member.target().and_then(|a| by.get(&a)) {
                out.push(Link {
                    from,
                    to,
                    slot,
                    member,
                    role,
                })
            }
        };
        if g.kind == ShapeKind::Trie {
            let array = c
                .children()
                .find(|x| x.c.kind == Kind::Array && g.self_names.contains(x.name()));
            for (i, e) in array.iter().flat_map(|a| a.children()).enumerate() {
                add(i, e, Role::Next)
            }
        } else {
            let members = c.children().filter(|m| g.self_names.contains(m.name()));
            for (slot, m) in members.enumerate() {
                let role = g.roles.map_or(Role::Next, |r| r.of(m.name()));
                add(slot, m, role)
            }
        }
    }
    out
}
fn edges(g: &Group, links: &[Link]) -> Vec<ShapeEdge> {
    let array = g.self_names.iter().next().map_or("", |s| s.as_str());
    links
        .iter()
        .map(|l| {
            let trie = g.kind == ShapeKind::Trie;
            ShapeEdge {
                from_id: g.cells[l.from].id.to_owned(),
                to_id: g.cells[l.to].id.to_owned(),
                member: if trie {
                    format!("{array}[{}]", l.slot)
                } else {
                    l.member.name().to_owned()
                },
                member_cell_id: l.member.id.to_owned(),
                slot: l.slot,
                cycle_back: false,
                role: l.role,
                label: trie
                    .then(|| {
                        if g.array_count == 26 {
                            char::from(b'a' + l.slot as u8).to_string()
                        } else {
                            l.slot.to_string()
                        }
                    })
                    .or_else(|| (l.role == Role::Down).then(|| l.member.name().to_owned())),
            }
        })
        .collect()
}
fn degree(n: usize, links: &[Link]) -> Vec<usize> {
    let mut d = vec![0; n];
    for l in links.iter().filter(|l| l.role == Role::Next) {
        d[l.to] += 1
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
fn label_node(c: MCell, g: &Group, as_site: bool) -> ShapeNode {
    let payload: Vec<_> = c
        .children()
        .filter(|m| !g.self_names.contains(m.name()))
        .collect();
    let mut leaves = Vec::new();
    fn flatten(c: MCell, o: &mut Vec<String>) {
        if c.children().len() == 0 {
            o.push(c.id.to_owned())
        } else {
            for x in c.children() {
                flatten(x, o)
            }
        }
    }
    for p in &payload {
        flatten(*p, &mut leaves)
    }
    let trie = g.kind == ShapeKind::Trie;
    let terminal = trie
        && payload
            .iter()
            .any(|p| p.ty() == Some("bool") && p.value() == "true");
    let parts: Vec<_> = payload
        .iter()
        .filter(|p| !trie || p.ty() != Some("bool"))
        .filter(|p| as_site || p.ty() != Some("pointer") || p.value() != "0x0")
        .map(|p| p.value())
        .collect();
    ShapeNode {
        id: c.id.to_owned(),
        address: c.addr().map(|a| a.to_string()).unwrap_or_default(),
        label: if parts.is_empty() {
            if trie {
                String::new()
            } else {
                c.value().to_owned()
            }
        } else {
            parts.join(", ")
        },
        payload_ids: leaves,
        terminal,
    }
}
fn build_shape(g: &Group, m: &VisualMemory, info: &ShapeInfo, step: usize) -> ShapeModel {
    let lines = info.lines.get(g.name);
    let n = g.cells.len();
    let links = links(g);
    let mut es = edges(g, &links);
    let indeg = degree(n, &links);
    let ids: HashSet<_> = g.cells.iter().map(|c| c.id.to_owned()).collect();
    let f = fingers(m, &ids);
    let fingered: Vec<bool> = g.cells.iter().map(|c| f.contains(c.id)).collect();
    // Starts: roots something outside points to, the other roots, then
    // whatever only a cycle reaches.
    // A list below another comes after it.
    let mut below = vec![false; n];
    for l in links.iter().filter(|l| l.role == Role::Down) {
        below[l.to] = true
    }
    let mut roots: Vec<usize> = (0..n).filter(|&i| indeg[i] == 0).collect();
    roots.sort_by_key(|&i| below[i]);
    let starts = roots
        .iter()
        .copied()
        .filter(|&i| fingered[i])
        .chain(roots.iter().copied())
        .chain(0..n);
    let mut groups = Vec::<Vec<usize>>::new();
    let mut seen = vec![false; n];
    if g.kind == ShapeKind::List {
        // The last member that points on wins.
        let mut next = vec![None; n];
        for l in links.iter().filter(|l| l.role == Role::Next) {
            next[l.from] = Some(l.to);
        }
        for h in starts {
            if seen[h] {
                continue;
            }
            let mut chain = Vec::new();
            let mut cur = Some(h);
            while let Some(i) = cur {
                if std::mem::replace(&mut seen[i], true) {
                    let from = *chain.last().unwrap_or(&i);
                    if let Some(k) = links
                        .iter()
                        .position(|l| l.from == from && l.to == i && l.role == Role::Next)
                    {
                        es[k].cycle_back = true
                    }
                    break;
                }
                chain.push(i);
                cur = next[i]
            }
            groups.push(chain)
        }
    } else {
        // Children in the order of the slot of the first edge to them, the
        // last on the stack's top.
        let mut slot = vec![None; n];
        let mut kids = vec![Vec::new(); n];
        for l in &links {
            slot[l.to].get_or_insert(l.slot);
            kids[l.from].push(l.to);
        }
        for v in &mut kids {
            v.sort_by_key(|&i| std::cmp::Reverse(slot[i]))
        }
        for root in starts {
            if std::mem::replace(&mut seen[root], true) {
                continue;
            }
            let mut order = Vec::new();
            let mut stack = vec![root];
            while let Some(i) = stack.pop() {
                if std::mem::replace(&mut seen[i], true) && !order.is_empty() {
                    continue;
                }
                order.push(i);
                stack.extend(kids[i].iter().copied().filter(|&k| !seen[k]));
            }
            groups.push(order)
        }
    }
    let mut nodes: Vec<_> = g
        .cells
        .iter()
        .map(|c| label_node(*c, g, info.as_site))
        .collect();
    if g.kind == ShapeKind::Trie && !info.as_site {
        // A node is the letter that leads to it.
        for (l, e) in links.iter().zip(&mut es) {
            let n = &mut nodes[l.to];
            if let Some(letter) = e.label.take() {
                n.label = if n.label.is_empty() {
                    letter
                } else {
                    format!("{letter}: {}", n.label)
                }
            }
        }
    }
    let attached = attached(&groups, &fingered, &links);
    let names =
        |gr: &[usize]| -> Vec<String> { gr.iter().map(|&i| g.cells[i].id.to_owned()).collect() };
    ShapeModel {
        kind: g.kind,
        type_name: g.name.to_owned(),
        nodes,
        edges: es,
        detached: groups
            .iter()
            .zip(attached)
            .filter(|(_, attached)| !attached)
            .flat_map(|(gr, _)| names(gr))
            .collect(),
        groups: match lines.filter(|_| g.kind == ShapeKind::List) {
            Some(lines) => arrange(&groups, |i| g.cells[i].c.address, lines, step),
            None => groups,
        }
        .iter()
        .map(|gr| names(gr))
        .collect(),
    }
}

/// Which groups a variable leads to: into them, or by way of another.
fn attached(groups: &[Vec<usize>], fingered: &[bool], links: &[Link]) -> Vec<bool> {
    let mut group = vec![0; fingered.len()];
    for (k, gr) in groups.iter().enumerate() {
        for &i in gr {
            group[i] = k
        }
    }
    let mut on: Vec<bool> = groups
        .iter()
        .map(|gr| gr.iter().any(|&i| fingered[i]))
        .collect();
    let mut leads = vec![Vec::new(); groups.len()];
    for l in links.iter().filter(|l| l.role != Role::Next) {
        leads[group[l.from]].push(group[l.to])
    }
    let mut todo: Vec<usize> = (0..on.len()).filter(|&k| on[k]).collect();
    while let Some(k) = todo.pop() {
        for &to in &leads[k] {
            if !std::mem::replace(&mut on[to], true) {
                todo.push(to)
            }
        }
    }
    on
}

fn confirm(g: &Group) -> bool {
    let n = g.cells.len();
    let links = links(g);
    let indeg = degree(n, &links);
    let roots = (0..n).filter(|&i| indeg[i] == 0);
    if g.kind != ShapeKind::List {
        if indeg.iter().any(|d| *d > 1) {
            return false;
        }
        let mut kids = vec![Vec::new(); n];
        for l in &links {
            kids[l.from].push(l.to);
        }
        let mut todo: Vec<_> = roots.collect();
        let mut seen = 0;
        while let Some(i) = todo.pop() {
            // No cell has two edges to it, so none is reached twice.
            seen += 1;
            todo.extend(&kids[i]);
        }
        return seen == n;
    }
    let mut next = vec![None; n];
    for l in links.iter().filter(|l| l.role == Role::Next) {
        next[l.from] = Some(l.to);
    }
    let mut owner = vec![None; n];
    for (chain, start) in roots.chain(0..n).enumerate() {
        if owner[start].is_some() {
            continue;
        }
        let mut cur = Some(start);
        while let Some(i) = cur {
            if let Some(old) = owner[i] {
                if old != chain {
                    return false;
                }
                break;
            }
            owner[i] = Some(chain);
            cur = next[i]
        }
    }
    true
}

/// Whole-trace facts: first allocations, self-member evidence, and sticky
/// confirmations. Only rows decoded in full can add to them: a followed row
/// differs in numbers alone.
pub fn confirm_shape_types(s: &Session) -> ShapeInfo {
    confirm_shape_types_until(s, &Stop::default()).expect("nothing stops it")
}

/// [`confirm_shape_types`], or `None` once stopped.
pub fn confirm_shape_types_until(s: &Session, stop: &Stop) -> Option<ShapeInfo> {
    let mut info = ShapeInfo {
        as_site: s.as_site(),
        ..Default::default()
    };
    let mut first_seen: HashMap<u64, usize> = HashMap::new();
    let mut all: HashMap<String, Evidence> = HashMap::new();
    let mut stream = ModelStream::new(s);
    // The rows worth a second look.
    let mut nodes = Vec::new();
    for step in 0..s.rows() {
        if stream.advance_until(step, stop)? != Change::Whole {
            continue;
        }
        let m = stream.model();
        for c in m.cells.cells(m.heap) {
            match c.address {
                Some(Addr::Num(n)) => {
                    first_seen.entry(n).or_insert(step);
                }
                Some(Addr::Text(t)) => {
                    let t = m.cells.get(t).to_owned();
                    info.first_seen.entry(t).or_insert(step);
                }
                None => {}
            }
        }
        let cells = direct_cells(m);
        for c in &cells {
            let t = c.ty().map(base).unwrap_or("");
            if !all.contains_key(t) {
                all.insert(t.to_owned(), Evidence::default());
            }
            all.get_mut(t).expect("just put there").add(t, *c);
        }
        if !cells.is_empty() {
            nodes.push(step);
        }
    }
    let seen = first_seen.into_iter();
    info.first_seen
        .extend(seen.map(|(a, step)| (Place::Num(a).to_string(), step)));
    let types: Vec<String> = all.keys().cloned().collect();
    for (t, e) in all {
        let n = e.names();
        let roles = (!s.as_site()).then(|| ListRoles::by_name(&n)).flatten();
        if n.len() == 1 || n.len() == 2 || roles.is_some() {
            info.self_names.insert(t.clone(), n);
        }
        if let Some(r) = roles {
            info.roles.insert(t, r);
        }
    }
    let mut lines: HashMap<String, LineBuilder> = HashMap::new();
    let mut stream = ModelStream::new(s);
    for step in nodes {
        // Only a list has more to say once it is known to be one.
        let known = |t: &String| info.confirmed.contains_key(t);
        if info.roles.is_empty() && types.iter().all(known) {
            break;
        }
        stream.advance_until(step, stop)?;
        for g in groups(stream.model(), Some(&info.self_names), Some(&info.roles)) {
            if g.kind == ShapeKind::List && !s.as_site() {
                if !lines.contains_key(g.name) {
                    lines.insert(g.name.to_owned(), LineBuilder::default());
                }
                let own = lines.get_mut(g.name).expect("just put there");
                for l in links(&g).iter().filter(|l| l.role == Role::Next) {
                    let at = |i: usize| match g.cells[i].c.address {
                        Some(Addr::Num(a)) => Some(a),
                        _ => None,
                    };
                    if let (Some(from), Some(to)) = (at(l.from), at(l.to)) {
                        own.link(from, to, step)
                    }
                }
            }
            if !info.confirmed.contains_key(g.name) && confirm(&g) {
                info.confirmed.insert(g.name.to_owned(), g.kind);
            }
        }
    }
    info.lines = lines.into_iter().map(|(t, l)| (t, l.finish())).collect();
    Some(info)
}

/// Build the shape overlay for one visible step using whole-trace confirmation.
pub fn shapes_at(s: &Session, step: usize) -> Vec<ShapeModel> {
    let info = s.shape_info();
    let mut arena = crate::model::CellArena::default();
    let m = s.model_at(step, &mut arena);
    shapes_in(&m, info, step)
}
/// `m` is the memory at `step`.
pub fn shapes_in(m: &VisualMemory, info: &ShapeInfo, step: usize) -> Vec<ShapeModel> {
    groups(m, Some(&info.self_names), Some(&info.roles))
        .into_iter()
        .filter(|g| info.confirmed.get(g.name) == Some(&g.kind))
        .map(|g| build_shape(&g, m, info, step))
        .collect()
}
