//! Which variables index which arrays, read from the program's text, and
//! where they point at a step.
use crate::model::{CellRange, Kind, PointerState, VisualMemory};
use crate::Session;

/// `array[var + offset]` at a place in the program.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Use {
    line: u32,
    array: String,
    /// 0 for the first pair of brackets, 1 for the second.
    dim: u8,
    var: String,
    offset: i64,
    /// The loop that declares `var` ([`Loop::id`]); 0 for none.
    of: usize,
}
/// A variable that the head of a `for` declares.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Loop {
    /// The place of its `for` among the program's tokens.
    id: usize,
    var: String,
    /// Its lines, first to last.
    first: u32,
    last: u32,
    /// Its last token.
    end: usize,
}
/// The lines of a function, first to last, and its uses by place.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Function {
    first: u32,
    last: u32,
    uses: Vec<Use>,
    /// Outer ones first.
    loops: Vec<Loop>,
    /// What it declares, parameters included: no global of that name.
    own: Vec<String>,
    /// It goes from `i` to `2 * i + 1`: the arrays it indexes are trees.
    doubles: bool,
}
/// The program's indices, by function.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Indices(Vec<Function>);

/// Variables that point into an array.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marks {
    /// The array's cell.
    pub array: u32,
    /// What stands at which place: `i`, or `i-1` where only that is read.
    /// A row of a table, or an element of a plain array.
    pub first: Vec<(String, usize)>,
    /// The same for the columns of a table.
    pub second: Vec<(String, usize)>,
    /// The row and column that the running line reads or writes, or the last
    /// one before it.
    pub cell: Option<(usize, usize)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Token<'a> {
    text: &'a str,
    line: u32,
}
impl Token<'_> {
    fn word(&self) -> bool {
        self.text
            .starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
    }
}

/// Words, numbers and signs, without comments, strings and directives.
fn tokens(src: &str) -> Vec<Token<'_>> {
    let b = src.as_bytes();
    let (mut i, mut line) = (0, 1);
    let mut out: Vec<Token> = Vec::new();
    let mut fresh = true;
    while i < b.len() {
        let from = i;
        match b[i] {
            b'\n' => {
                line += 1;
                i += 1;
                fresh = true;
                continue;
            }
            c if c.is_ascii_whitespace() => {
                i += 1;
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1
                }
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i < b.len() && !b[i..].starts_with(b"*/") {
                    line += u32::from(b[i] == b'\n');
                    i += 1;
                }
                i += 2;
                continue;
            }
            b'#' if fresh => {
                while i < b.len() && b[i] != b'\n' {
                    if b[i] == b'\\' && b.get(i + 1) == Some(&b'\n') {
                        line += 1;
                        i += 1;
                    }
                    i += 1
                }
                continue;
            }
            q @ (b'"' | b'\'') => {
                i += 1;
                while i < b.len() && b[i] != q && b[i] != b'\n' {
                    i += if b[i] == b'\\' { 2 } else { 1 }
                }
                i = (i + usize::from(b.get(i) == Some(&q))).min(b.len());
                out.push(Token { text: "\"", line });
                fresh = false;
                continue;
            }
            c if c.is_ascii_alphanumeric() || c == b'_' => {
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1
                }
            }
            c if c.is_ascii() => {
                i += 1;
                let two = [
                    "->", "::", ">>", "<<", "==", "<=", ">=", "!=", "+=", "-=", "++", "--",
                ];
                if i < b.len() && b[i].is_ascii() && two.contains(&&src[from..=i]) {
                    i += 1
                }
            }
            _ => {
                while i < b.len() && !b[i].is_ascii() {
                    i += 1
                }
                continue;
            }
        }
        fresh = false;
        out.push(Token {
            text: &src[from..i],
            line,
        });
    }
    out
}

/// Where each token's bracket ends; its own place for any other token.
fn closers(t: &[Token]) -> Vec<usize> {
    let mut close: Vec<usize> = (0..t.len()).collect();
    let mut open: Vec<usize> = Vec::new();
    for (i, x) in t.iter().enumerate() {
        match x.text {
            "(" | "[" | "{" => open.push(i),
            ")" | "]" | "}" => {
                let pair = match x.text {
                    ")" => "(",
                    "]" => "[",
                    _ => "{",
                };
                if let Some(k) = open.iter().rposition(|&o| t[o].text == pair) {
                    close[open[k]] = i;
                    open.truncate(k);
                }
            }
            _ => {}
        }
    }
    close
}

/// The words before a `{` that make it anything but a function's body.
const NOT_A_BODY: [&str; 8] = [
    "struct",
    "class",
    "namespace",
    "union",
    "enum",
    "=",
    ";",
    "}",
];

/// `var`, `var + 1`, `var - 1`.
fn simple(t: &[Token]) -> Option<(String, i64)> {
    let named = |x: &Token| x.word().then(|| x.text.to_owned());
    match t {
        [v] => Some((named(v)?, 0)),
        [v, sign, n] if matches!(sign.text, "+" | "-") => {
            let n: i64 = n.text.parse().ok()?;
            Some((named(v)?, if sign.text == "+" { n } else { -n }))
        }
        // `i++`, `++i`
        [v, s] if matches!(s.text, "++" | "--") => Some((named(v)?, 0)),
        [s, v] if matches!(s.text, "++" | "--") => Some((named(v)?, 0)),
        _ => None,
    }
}

impl Indices {
    pub fn read(src: &str) -> Self {
        let t = tokens(src);
        let close = closers(&t);
        let mut out = Vec::new();
        let mut i = 0;
        while i < t.len() {
            if t[i].text == "{" && close[i] > i {
                // Back to what introduces it.
                let mut k = i;
                let mut call = false;
                let body = loop {
                    let Some(j) = k.checked_sub(1) else {
                        break call;
                    };
                    if NOT_A_BODY.contains(&t[j].text) || t[j].text == "{" {
                        break call && !matches!(t[j].text, "struct" | "class" | "enum" | "=");
                    }
                    call |= t[j].text == ")";
                    k = j;
                };
                if body {
                    let end = close[i];
                    let loops = loops(&t, i..end, &close);
                    let mut f = Function {
                        first: t[k].line,
                        last: t[end].line,
                        uses: uses(&t[i..end], i, &close, &loops),
                        loops,
                        own: declared(&t[k..end]),
                        doubles: doubles(&t[i..end]),
                    };
                    f.uses.sort_by_key(|u| u.line);
                    if !f.uses.is_empty() {
                        out.push(f)
                    }
                    i = end;
                }
            }
            i += 1;
        }
        Indices(out)
    }

    /// Whether the function at `line` walks an array as a binary tree.
    pub(super) fn walks_heap(&self, line: i32) -> bool {
        let f = u32::try_from(line).ok().and_then(|l| self.at(l));
        f.is_some_and(|f| f.doubles)
    }
    fn at(&self, line: u32) -> Option<&Function> {
        self.0.iter().find(|f| (f.first..=f.last).contains(&line))
    }
}

impl Function {
    /// The loop that declares the `var` that is in scope at `line`.
    fn loop_of(&self, var: &str, line: u32) -> usize {
        let around = |l: &&Loop| l.var == var && (l.first..=l.last).contains(&line);
        self.loops.iter().rfind(around).map_or(0, |l| l.id)
    }
}

/// Where the statement at `i` ends.
fn statement_end(t: &[Token], i: usize, close: &[usize]) -> usize {
    let mut i = i;
    while i < t.len() {
        match t[i].text {
            ";" => return i,
            "{" => return close[i],
            "(" | "[" => i = close[i].max(i),
            _ => {}
        }
        i += 1;
    }
    t.len().saturating_sub(1)
}

/// The variables of the loops in `within`.
fn loops(t: &[Token], within: std::ops::Range<usize>, close: &[usize]) -> Vec<Loop> {
    let mut out = Vec::new();
    for i in within {
        if t[i].text != "for" || t.get(i + 1).is_none_or(|x| x.text != "(") {
            continue;
        }
        let head = close[i + 1];
        let end = statement_end(t, head + 1, close);
        // Up to its first value: `int i = 0, n = 5` and `auto &x : all`.
        let mut names = Vec::new();
        for k in i + 3..head {
            let name = t[k].word() && matches!(t[k + 1].text, "=" | ":" | "{");
            let typed = t[k - 1].word() || matches!(t[k - 1].text, "&" | "*" | ">" | "&&");
            let next = !names.is_empty() && t[k - 1].text == ",";
            if name && (typed || next) {
                names.push(t[k].text.to_owned())
            }
            if t[k].text == ";" || t[k].text == ":" {
                break;
            }
        }
        out.extend(names.into_iter().map(|var| Loop {
            id: i,
            var,
            first: t[i].line,
            last: t[end].line,
            end,
        }));
    }
    out
}

/// `int n`: a name that follows another.
fn declared(t: &[Token]) -> Vec<String> {
    let no_type = ["return", "else", "case", "goto", "new", "delete", "throw"];
    t.windows(2)
        .filter(|w| w[0].word() && w[1].word() && !no_type.contains(&w[0].text))
        .map(|w| w[1].text.to_owned())
        .collect()
}

/// `2 * i + 1` or `(i - 1) / 2`.
fn doubles(t: &[Token]) -> bool {
    let is = |at: usize, words: &[&str]| t.get(at).is_some_and(|x| words.contains(&x.text));
    let word = |at: usize| t.get(at).is_some_and(Token::word);
    (0..t.len()).any(|i| {
        let twice = is(i, &["2"]) && is(i + 1, &["*"]) && word(i + 2)
            || word(i) && is(i + 1, &["*"]) && is(i + 2, &["2"]);
        twice && is(i + 3, &["+"]) && is(i + 4, &["1", "2"])
            || is(i, &["("])
                && word(i + 1)
                && is(i + 2, &["-"])
                && is(i + 3, &["1"])
                && is(i + 4, &[")"])
                && is(i + 5, &["/"])
                && is(i + 6, &["2"])
    })
}

/// The uses in `t`, which starts at token `base` of the program.
fn uses(t: &[Token], base: usize, close: &[usize], loops: &[Loop]) -> Vec<Use> {
    let mut out: Vec<Use> = Vec::new();
    let end = |i: usize| close[base + i] - base;
    let of = |var: &str, i: usize| {
        let around = |l: &&Loop| l.var == var && (l.id..=l.end).contains(&(base + i));
        loops.iter().rfind(around).map_or(0, |l| l.id)
    };
    for i in 1..t.len() {
        if t[i].text != "[" || !t[i - 1].word() {
            continue;
        }
        // `int a[n]` declares: its size is no index.
        let declares = i >= 2
            && (t[i - 2].word() && !matches!(t[i - 2].text, "return" | "else" | "case" | "do")
                || t[i - 2].text == ">");
        let (mut at, mut dim) = (i, 0);
        while !declares && dim < 2 && t.get(at).is_some_and(|x| x.text == "[") {
            let to = end(at);
            if to <= at || to >= t.len() {
                break;
            }
            if let Some((var, offset)) = simple(&t[at + 1..to]) {
                out.push(Use {
                    line: t[at].line,
                    array: t[i - 1].text.to_owned(),
                    dim,
                    of: of(&var, at),
                    var,
                    offset,
                })
            }
            at = to + 1;
            dim += 1;
        }
    }
    // `mid = l + (r - l) / 2`: the ends of what is halved point there too.
    let mut ends = Vec::new();
    for i in 1..t.len() {
        if t[i].text != "=" || !t[i - 1].word() {
            continue;
        }
        let stop = t[i..].iter().position(|x| matches!(x.text, ";" | ","));
        let value = &t[i + 1..stop.map_or(t.len(), |n| i + n)];
        let halves = value
            .windows(2)
            .any(|w| matches!((w[0].text, w[1].text), ("/", "2") | (">>", "1")));
        let plain =
            |x: &Token| x.word() || x.text.parse::<i64>().is_ok() || "()+-/>>".contains(x.text);
        if !halves || !value.iter().all(plain) {
            continue;
        }
        let halved = |u: &&Use| u.var == t[i - 1].text && u.offset == 0;
        for u in out.iter().filter(halved) {
            ends.extend(value.iter().filter(|x| x.word()).map(|x| Use {
                line: t[i].line,
                of: of(x.text, i),
                var: x.text.to_owned(),
                ..u.clone()
            }))
        }
    }
    out.extend(ends);
    out
}

/// The variable of the program called `name` in the frame.
fn find(m: &VisualMemory, among: CellRange, name: &str) -> Option<u32> {
    among
        .indices()
        .map(|i| i as u32)
        .rfind(|&i| m.cells.get(m.cells.cell(i).name) == name)
}
fn integer(m: &VisualMemory, i: u32) -> Option<i64> {
    let mut c = m.cells.cell(i);
    if let PointerState::Target(to) = c.pointer {
        if c.is_reference {
            c = m.cells.cell(to)
        }
    }
    (c.kind == Kind::Scalar)
        .then(|| m.cells.get(c.display_value).parse().ok())
        .flatten()
}

/// A run of elements: an array's cell, and where in it a pointer starts.
fn elements(m: &VisualMemory, i: u32, parent: &impl Fn(u32) -> Option<u32>) -> Option<(u32, i64)> {
    let holds = |i: u32| {
        let c = m.cells.cell(i);
        let kind = c.container_kind.map_or("", |k| m.cells.get(k));
        c.children.is_some_and(|r| r.len > 0)
            && c.placeholders != Some(true)
            && (matches!(kind, "vector" | "array" | "deque" | "string")
                || c.kind == Kind::Array && kind.is_empty())
    };
    if holds(i) {
        return Some((i, 0));
    }
    let PointerState::Target(to) = m.cells.cell(i).pointer else {
        return None;
    };
    if m.cells.cell(i).is_reference || holds(to) {
        return holds(to).then_some((to, 0));
    }
    let array = parent(to).filter(|&a| holds(a))?;
    let start = m.cells.cell(array).children?.start;
    Some((array, i64::from(to - start)))
}

/// Where the running function's variables point, at the step `m` is of.
/// Arrays that it indexes are there without a mark when none is in range.
pub fn marks_at(s: &Session, step: usize, m: &VisualMemory) -> Vec<Marks> {
    match m.frames.len() {
        0 => Vec::new(),
        n => marks(s.indices(), s.row(step).line, m, n - 1),
    }
}

/// The same for the call frame `frame` of `m`, which is at `line`.
pub(super) fn marks(indices: &Indices, line: i32, m: &VisualMemory, frame: usize) -> Vec<Marks> {
    let Ok(line) = u32::try_from(line) else {
        return Vec::new();
    };
    let here = indices.at(line);
    let Some(frame) = m.frames.get(frame) else {
        return Vec::new();
    };
    let this = find(m, frame.cells, "this").and_then(|i| match m.cells.cell(i).pointer {
        PointerState::Target(to) => m.cells.cell(to).children,
        _ => None,
    });
    let parents = std::cell::OnceCell::new();
    let parent = |i: u32| {
        let of = parents.get_or_init(|| {
            let mut of = vec![None; m.cells.len()];
            for p in 0..m.cells.len() as u32 {
                for k in m.cells.cell(p).children.unwrap_or_default().indices() {
                    of[k] = Some(p)
                }
            }
            of
        });
        of.get(i as usize).copied().flatten()
    };
    let named = |name: &str| {
        find(m, frame.cells, name)
            .or_else(|| find(m, this?, name))
            .or_else(|| find(m, m.globals, name))
    };
    let mut out: Vec<Marks> = Vec::new();
    // The pair of brackets nearest to the running line: its distance.
    let mut near: Vec<u32> = Vec::new();
    // An array and its index that are both global, such as a stack and its
    // top, are marked in every function.
    let all = here.into_iter().chain(&indices.0).enumerate();
    let uses = all.flat_map(|(k, f)| {
        let running = k == 0 && here.is_some();
        f.uses
            .iter()
            .enumerate()
            .map(move |(n, u)| (running, f, n, u))
    });
    for (running, f, n, u) in uses {
        let named = |name: &str| {
            if running {
                return named(name);
            }
            let own = f.own.iter().any(|o| o == name);
            find(m, m.globals, name).filter(|_| !own)
        };
        if !running && named(&u.var).is_none() {
            continue;
        }
        let Some((array, start)) = named(&u.array).and_then(|i| elements(m, i, &parent)) else {
            continue;
        };
        let k = out
            .iter()
            .position(|x| x.array == array)
            .unwrap_or_else(|| {
                out.push(Marks {
                    array,
                    first: vec![],
                    second: vec![],
                    cell: None,
                });
                near.push(u32::MAX);
                out.len() - 1
            });
        // Its loop is over, or a loop inside took the name.
        if running && f.loop_of(&u.var, line) != u.of {
            continue;
        }
        let value = |u: &Use| Some(integer(m, named(&u.var)?)? + u.offset);
        let rows = m.cells.cell(array).children.unwrap_or_default();
        let place = |v: Option<i64>, start: i64, r: CellRange| {
            usize::try_from(v? + start)
                .ok()
                .filter(|&v| v < r.len as usize)
        };
        let row = |v: usize| m.cells.cell(rows.start + v as u32).children;
        let len = match u.dim {
            0 => rows,
            _ => row(0).unwrap_or_default(),
        };
        let Some(at) = place(value(u), if u.dim == 0 { start } else { 0 }, len) else {
            continue;
        };
        if let Some(r) = (running && u.dim == 1)
            .then(|| f.uses.get(n.checked_sub(1)?))
            .flatten()
            .filter(|r| r.dim == 0 && r.array == u.array && r.line == u.line)
        {
            // The cell itself rather than one beside it. Lines after the running one have not been reached; those before
            // it say where it was last.
            let far = if u.line <= line {
                line - u.line
            } else {
                u.line - line + 1000
            };
            let far = far
                + if u.offset != 0 || r.offset != 0 {
                    100_000
                } else {
                    0
                };
            if let Some(r) = place(value(r), start, rows) {
                if far < near[k] {
                    near[k] = far;
                    out[k].cell = Some((r, at));
                }
            }
        }
        // `i` itself, where the function reads there; else what it reads.
        let bare = f.uses.iter().any(|x| {
            (&x.array, x.dim, &x.var, x.of, x.offset) == (&u.array, u.dim, &u.var, u.of, 0)
        });
        if u.offset != 0 && bare {
            continue;
        }
        let name = match u.offset {
            0 => u.var.clone(),
            n => format!("{}{n:+}", u.var),
        };
        let to = if u.dim == 0 {
            &mut out[k].first
        } else {
            &mut out[k].second
        };
        if !to.iter().any(|x| x.0 == name) {
            to.push((name, at))
        }
    }
    // A row that is drawn on its own has its columns marked there.
    for k in 0..out.len() {
        let Some((r, _)) = out[k].cell else { continue };
        let rows = m.cells.cell(out[k].array).children.unwrap_or_default();
        out.push(Marks {
            array: rows.start + r as u32,
            first: out[k].second.clone(),
            second: vec![],
            cell: None,
        })
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(src: &str) -> Vec<String> {
        let show = |u: &Use| format!("{}:{}{}{:+}@{}", u.line, u.array, u.dim, u.offset, u.var);
        let f = Indices::read(src).0;
        f.iter().flat_map(|f| f.uses.iter().map(show)).collect()
    }

    #[test]
    fn brackets_with_a_variable_are_indices() {
        assert_eq!(
            read("int f(int *a, int i) {\n  // a[k]\n  return a[i] + a[i - 1] + a[2 * i];\n}"),
            ["3:a0+0@i", "3:a0-1@i"]
        );
        assert_eq!(
            read("void f() { dp[r][c + 1] = g[r]; s = \"x[y]\"; }"),
            ["1:dp0+0@r", "1:dp1+1@c", "1:g0+0@r"]
        );
    }

    #[test]
    fn a_size_is_no_index() {
        assert!(read("void f(int n) { int a[n]; vector<int> v[n]; }").is_empty());
        assert_eq!(read("int f(int n) { return a[n]; }"), ["1:a0+0@n"]);
    }

    #[test]
    fn the_ends_of_a_search_point_where_its_middle_does() {
        let src = "int f() {\n int m = l + (r - l) / 2;\n if (a[m] == t) return m;\n}";
        assert_eq!(read(src), ["2:a0+0@l", "2:a0+0@r", "2:a0+0@l", "3:a0+0@m"]);
        assert_eq!(read("int f() { m = n - 1; return a[m]; }"), ["1:a0+0@m"]);
    }

    #[test]
    fn methods_and_plain_functions_are_told_apart() {
        let src = "struct S {\n int a[3];\n S() : k(0) { a[k]; }\n int g() const {\n  if (x) { a[i]; }\n  return 0;\n }\n};\nint main() {\n a[j];\n}";
        let f = Indices::read(src);
        let lines: Vec<_> = f.0.iter().map(|f| (f.first, f.last)).collect();
        assert_eq!(lines, [(3, 3), (4, 7), (9, 11)]);
        assert!(f.at(8).is_none());
        assert_eq!(f.at(6).unwrap().uses[0].var, "i");
    }
}
