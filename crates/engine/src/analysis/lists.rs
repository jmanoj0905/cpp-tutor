//! How a list's pointers are used, and where its nodes stand.
//!
//! A node stands by its neighbours of when it was first linked. A list that
//! is turned around keeps its nodes in place, and only its arrows turn.
use crate::model::Addr;
use std::collections::{HashMap, HashSet};

/// What a pointer from one node to another is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Role {
    /// Along the list. Trees and tries have no other.
    #[default]
    Next,
    /// Back to the node before.
    Prev,
    /// To a list below, or anywhere else.
    Down,
}

/// The members of a node that point to nodes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListRoles {
    pub next: String,
    pub prev: Option<String>,
}
impl ListRoles {
    /// `None`: not the names of a list that points more than one way.
    pub(super) fn by_name(names: &HashSet<String>) -> Option<Self> {
        let has = |n: &str, words: &[&str]| {
            let n = n.to_ascii_lowercase();
            words.iter().any(|w| n.contains(w))
        };
        let forward = |n: &&String| has(n, &["next", "nxt", "succ", "forward", "fwd"]);
        let back = |n: &&String| has(n, &["prev", "prv", "pred", "back", "bwd"]);
        let side = |n: &&String| {
            has(n, &["left", "right", "parent"]) || matches!(n.as_str(), "l" | "r" | "lc" | "rc")
        };
        if !(2..=3).contains(&names.len()) || names.iter().any(|n| side(&n)) {
            return None;
        }
        let mut nexts = names.iter().filter(forward);
        let next = nexts.next()?.clone();
        let prev = names.iter().find(back).cloned();
        // One pointer that is neither is still a list; two are not.
        let only = nexts.next().is_none() && (names.len() == 2 || prev.is_some());
        only.then_some(ListRoles { next, prev })
    }
    pub(super) fn of(&self, member: &str) -> Role {
        if member == self.next {
            Role::Next
        } else if self.prev.as_deref() == Some(member) {
            Role::Prev
        } else {
            Role::Down
        }
    }
}

const NEVER: usize = usize::MAX;

/// Lines of nodes, by address.
#[derive(Debug, Clone, Default)]
pub struct Lines {
    /// The line of a node and its place there.
    at: HashMap<u64, (usize, usize)>,
    /// For each place, the step that first linked it to the one after it.
    joined: Vec<Vec<usize>>,
}

#[derive(Default)]
pub(super) struct LineBuilder {
    line: HashMap<u64, usize>,
    lines: Vec<Vec<(u64, usize)>>,
}
impl LineBuilder {
    /// `from` points to `to` at `step`. Steps come in order.
    pub(super) fn link(&mut self, from: u64, to: u64, step: usize) {
        if from == to {
            return;
        }
        let place = |lines: &[Vec<(u64, usize)>], l: usize, a: u64| {
            let of = |x: &(u64, usize)| x.0 == a;
            lines[l].iter().position(of).expect("it is on its line")
        };
        match (self.line.get(&from).copied(), self.line.get(&to).copied()) {
            (None, None) => {
                let l = self.lines.len();
                self.lines.push(vec![(from, step), (to, NEVER)]);
                self.line.insert(from, l);
                self.line.insert(to, l);
            }
            (Some(l), None) => {
                let i = place(&self.lines, l, from);
                self.lines[l][i].1 = step;
                self.lines[l].insert(i + 1, (to, NEVER));
                self.line.insert(to, l);
            }
            (None, Some(l)) => {
                let i = place(&self.lines, l, to);
                self.lines[l].insert(i, (from, step));
                if let Some(before) = i.checked_sub(1) {
                    self.lines[l][before].1 = NEVER
                }
                self.line.insert(from, l);
            }
            (Some(a), Some(b)) if a == b => {
                if let Some(w) = self.lines[a]
                    .windows(2)
                    .position(|w| w[0] == (from, NEVER) && w[1].0 == to)
                {
                    self.lines[a][w].1 = step
                }
            }
            (Some(a), Some(b)) => {
                // The end of one line leads to the start of another.
                if self.lines[a].last().is_some_and(|x| x.0 == from) && self.lines[b][0].0 == to {
                    let rest = std::mem::take(&mut self.lines[b]);
                    self.lines[a].last_mut().expect("not empty").1 = step;
                    self.line.extend(rest.iter().map(|x| (x.0, a)));
                    self.lines[a].extend(rest);
                }
            }
        }
    }
    pub(super) fn finish(self) -> Lines {
        let mut out = Lines::default();
        for (l, line) in self.lines.iter().enumerate() {
            let places = line.iter().enumerate();
            out.at.extend(places.map(|(i, x)| (x.0, (l, i))));
            out.joined.push(line.iter().map(|x| x.1).collect());
        }
        out
    }
}

/// The rows to draw `chains` in. One that runs along its line, either way,
/// goes by the places there, next to what it was linked to before `step`.
/// Any other is a row of its own, in its own order.
pub(super) fn arrange(
    chains: &[Vec<usize>],
    address: impl Fn(usize) -> Option<Addr>,
    lines: &Lines,
    step: usize,
) -> Vec<Vec<usize>> {
    struct Run {
        line: usize,
        first: usize,
        last: usize,
        chain: usize,
        nodes: Vec<usize>,
    }
    let run = |k: usize| -> Option<Run> {
        let places: Option<Vec<_>> = chains[k]
            .iter()
            .map(|&i| match address(i) {
                Some(Addr::Num(a)) => lines.at.get(&a).copied(),
                _ => None,
            })
            .collect();
        let places = places?;
        let line = places.first()?.0;
        let goes = |up: bool| {
            places
                .windows(2)
                .all(|w| w[1].0 == line && (w[0].1 < w[1].1) == up)
        };
        let mut nodes = chains[k].clone();
        let (mut first, mut last) = (places[0].1, places[places.len() - 1].1);
        if goes(false) && nodes.len() > 1 {
            nodes.reverse();
            std::mem::swap(&mut first, &mut last);
        } else if !goes(true) {
            return None;
        }
        Some(Run {
            line,
            first,
            last,
            chain: k,
            nodes,
        })
    };
    let mut rows: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut runs = Vec::new();
    for (k, chain) in chains.iter().enumerate() {
        match run(k) {
            Some(r) => runs.push(r),
            None => rows.push((k, chain.clone())),
        }
    }
    runs.sort_by_key(|r| (r.line, r.first));
    let mut end: Option<(usize, usize)> = None;
    for r in runs {
        let follows = end.is_some_and(|(line, last)| {
            line == r.line
                && last < r.first
                && lines.joined[line][last..r.first].iter().all(|&s| s <= step)
        });
        end = Some((r.line, r.last));
        match rows.last_mut() {
            Some(row) if follows => {
                row.0 = row.0.min(r.chain);
                row.1.extend(r.nodes)
            }
            _ => rows.push((r.chain, r.nodes)),
        }
    }
    rows.sort_by_key(|r| r.0);
    rows.into_iter().map(|r| r.1).collect()
}
