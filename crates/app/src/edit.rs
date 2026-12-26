//! The editing behaviour of the site's CodeMirror setup
//! (`legacy-web:frontend/src/CodePanel.tsx`): `closeBrackets`,
//! `bracketMatching`, `indentOnInput` with `lang-cpp`'s indentation,
//! `indentUnit` "  " with `indentWithTab`, `history`, `autocompletion` over
//! `CPP_WORDS` and the document's words, `foldGutter`'s folds and the
//! `defaultKeymap` line commands; plus the browser's find (the site enables
//! no CodeMirror search). Pure text functions over byte offsets, so every
//! rule is testable without a window; `views::code_pane` feeds it keys.
use layout::code::{fold_ranges, FoldRange};

/// `indentUnit.of("  ")`.
pub const UNIT: usize = 2;
/// CodeMirror's default `tabSize`.
const TAB: usize = 4;

/// A selection: `anchor` stays put while `head` moves (byte offsets).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sel {
    pub anchor: usize,
    pub head: usize,
}
impl Sel {
    pub fn cursor(at: usize) -> Self {
        Sel {
            anchor: at,
            head: at,
        }
    }
    pub fn from(&self) -> usize {
        self.anchor.min(self.head)
    }
    pub fn to(&self) -> usize {
        self.anchor.max(self.head)
    }
    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }
}

/// What made a change, for undo grouping: CodeMirror's history joins
/// typing (`input.type`) and deletion (`delete.*`) only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Type,
    Delete,
    Other,
}

/// One replacement of `from..to` by `insert`, and the selection after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub from: usize,
    pub to: usize,
    pub insert: String,
    pub sel: Sel,
    pub kind: Kind,
}
impl Change {
    pub fn apply(&self, src: &mut String) {
        src.replace_range(self.from..self.to, &self.insert)
    }
}

/// A position through a replacement of `from..to` by `len` bytes. `assoc`
/// > 0 moves a position at an insertion point past it.
fn map_pos(p: usize, from: usize, to: usize, len: usize, assoc: i8) -> usize {
    if p < from || (p == from && from == to && assoc < 0) {
        p
    } else if p >= to {
        p - (to - from) + len
    } else {
        from + if assoc > 0 { len } else { 0 }
    }
}

/// Several non-overlapping edits as one change. A cursor maps with
/// `assoc`; a range's start with +1 and its end with -1, as
/// `EditorSelection.map` does.
fn compose(
    src: &str,
    mut edits: Vec<(usize, usize, String)>,
    sel: Sel,
    assoc: i8,
    kind: Kind,
) -> Option<Change> {
    if edits.is_empty() {
        return None;
    }
    edits.sort_by_key(|e| e.0);
    let from = edits[0].0;
    let to = edits.iter().map(|e| e.1).max().unwrap();
    let mut insert = String::new();
    let mut at = from;
    for (f, t, s) in &edits {
        insert.push_str(&src[at..*f]);
        insert.push_str(s);
        at = *t;
    }
    insert.push_str(&src[at..to]);
    let map = |p: usize, a: i8| -> usize {
        let mut off: isize = 0;
        for (f, t, s) in &edits {
            let (f, t) = (*f, *t);
            if p < f || (p == f && f == t && a < 0) {
                break;
            }
            if p >= t {
                off += s.len() as isize - (t - f) as isize;
                continue;
            }
            // Inside a replaced range.
            return (f as isize + off) as usize + if a > 0 { s.len() } else { 0 };
        }
        (p as isize + off) as usize
    };
    let sel = if sel.is_empty() {
        Sel::cursor(map(sel.head, assoc))
    } else {
        let (a, h) = if sel.anchor < sel.head {
            (1, -1)
        } else {
            (-1, 1)
        };
        Sel {
            anchor: map(sel.anchor, a),
            head: map(sel.head, h),
        }
    };
    Some(Change {
        from,
        to,
        insert,
        sel,
        kind,
    })
}

// ---------------------------------------------------------------- lexing

/// What a byte is part of, for bracket matching and indentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Code,
    Comment,
    Str,
    /// A preprocessor line (`#include`, `#define …`).
    Pre,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The string prefixes `lang-cpp`'s `closeBrackets` knows.
const PREFIXES: [&str; 9] = ["L", "u", "U", "u8", "LR", "UR", "uR", "u8R", "R"];

/// Every byte's class, and whether the text ends inside an unterminated
/// string or character literal.
pub fn lex(src: &str) -> (Vec<Class>, bool) {
    let b = src.as_bytes();
    let n = b.len();
    let mut out = vec![Class::Code; n];
    let (mut i, mut bol, mut pre, mut open) = (0, true, false, false);
    while i < n {
        let c = b[i];
        let here = if pre { Class::Pre } else { Class::Code };
        if c == b'\n' {
            out[i] = here;
            pre = pre && i > 0 && b[i - 1] == b'\\';
            bol = true;
            i += 1;
            continue;
        }
        if c == b'/' && i + 1 < n && b[i + 1] == b'/' {
            let end = src[i..].find('\n').map_or(n, |e| i + e);
            out[i..end].fill(Class::Comment);
            i = end;
            continue;
        }
        if c == b'/' && i + 1 < n && b[i + 1] == b'*' {
            let end = src[i + 2..].find("*/").map_or(n, |e| i + 2 + e + 2);
            out[i..end].fill(Class::Comment);
            bol = false;
            i = end;
            continue;
        }
        if c == b' ' || c == b'\t' || c == b'\r' {
            out[i] = here;
            i += 1;
            continue;
        }
        if bol && c == b'#' {
            pre = true;
        }
        bol = false;
        let digit_sep = c == b'\'' && i > 0 && b[i - 1].is_ascii_digit();
        if (c == b'"' || c == b'\'') && !digit_sep {
            // A prefix (`u8"`, `L'`, `R"`) belongs to the literal.
            let mut start = i;
            for p in PREFIXES {
                let s = i.saturating_sub(p.len());
                if i >= p.len()
                    && src.is_char_boundary(s)
                    && &src[s..i] == p
                    && (s == 0 || !src[..s].chars().next_back().is_some_and(is_word))
                {
                    start = start.min(s);
                }
            }
            let raw = c == b'"' && start < i && src[start..i].ends_with('R');
            let end = if raw {
                let delim_end = src[i + 1..].find('(').map(|e| i + 1 + e);
                match delim_end {
                    Some(d) => {
                        let close = format!("){}\"", &src[i + 1..d]);
                        src[d..].find(&close).map(|e| d + e + close.len())
                    }
                    None => None,
                }
            } else {
                let mut j = i + 1;
                let mut end = None;
                while j < n {
                    match b[j] {
                        b'\\' => j += 2,
                        b'\n' => break,
                        x if x == c => {
                            end = Some(j + 1);
                            break;
                        }
                        _ => j += 1,
                    }
                }
                end
            };
            let end = match end {
                Some(e) => e,
                None => {
                    // Unterminated: to the end of the line (or of a raw
                    // string's text).
                    let e = if raw {
                        n
                    } else {
                        src[i..].find('\n').map_or(n, |e| i + e)
                    };
                    if e == n {
                        open = true;
                    }
                    e
                }
            };
            out[start..end].fill(Class::Str);
            i = end;
            continue;
        }
        out[i] = here;
        i += 1;
    }
    (out, open)
}

// -------------------------------------------------------------- brackets

const BRACKETS: &[u8; 6] = b"()[]{}";
/// `(index in BRACKETS, opening)`.
fn bracket(c: u8) -> Option<(usize, bool)> {
    BRACKETS
        .iter()
        .position(|&b| b == c)
        .map(|i| (i, i % 2 == 0))
}
fn closer(open: u8) -> u8 {
    match open {
        b'(' => b')',
        b'[' => b']',
        _ => b'}',
    }
}

/// `bracketMatching`'s marks: the bracket next to the cursor, its partner
/// if one was found, and whether the pair matches (`cm-matchingBracket`
/// versus `cm-nonmatchingBracket`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BracketMarks {
    pub start: usize,
    pub end: Option<usize>,
    pub matched: bool,
}

/// `matchPlainBrackets`: from the bracket before (`dir` < 0) or after the
/// position, counting only brackets of the same class (code, comment,
/// string, preprocessor), up to 10 000 bytes.
fn match_at(src: &str, cls: &[Class], pos: usize, dir: i8) -> Option<BracketMarks> {
    let b = src.as_bytes();
    if (dir < 0 && pos == 0) || (dir > 0 && pos >= b.len()) {
        return None;
    }
    let start = if dir < 0 { pos - 1 } else { pos };
    let (kind, open) = bracket(b[start])?;
    if open != (dir > 0) {
        return None;
    }
    let mut depth = 0;
    let mut j = start as isize;
    let mut distance = 0;
    while j >= 0 && (j as usize) < b.len() && distance <= 10_000 {
        let k = j as usize;
        if cls[k] == cls[start] {
            if let Some((found, o)) = bracket(b[k]) {
                if o == (dir > 0) {
                    depth += 1;
                } else if depth == 1 {
                    return Some(BracketMarks {
                        start,
                        end: Some(k),
                        matched: found / 2 == kind / 2,
                    });
                } else {
                    depth -= 1;
                }
            }
        }
        j += dir as isize;
        distance += 1;
    }
    (distance <= 10_000).then_some(BracketMarks {
        start,
        end: None,
        matched: false,
    })
}

/// The brackets `bracketMatching` marks for a cursor at `at`: a closer
/// before it, an opener before it, an opener after it, a closer after it.
pub fn bracket_marks(src: &str, at: usize) -> Option<BracketMarks> {
    let (cls, _) = lex(src);
    match_at(src, &cls, at, -1)
        .or_else(|| (at > 0).then(|| match_at(src, &cls, at - 1, 1)).flatten())
        .or_else(|| match_at(src, &cls, at, 1))
        .or_else(|| {
            (at < src.len())
                .then(|| match_at(src, &cls, at + 1, -1))
                .flatten()
        })
}

/// The partner of the bracket at byte `at`, skipping brackets in strings
/// and comments.
pub fn matching_bracket(src: &str, at: usize) -> Option<usize> {
    let (cls, _) = lex(src);
    let (_, open) = bracket(*src.as_bytes().get(at)?)?;
    let m = if open {
        match_at(src, &cls, at, 1)
    } else {
        match_at(src, &cls, at + 1, -1)
    };
    m?.end
}

// ----------------------------------------------------------- indentation

fn line_start(src: &str, pos: usize) -> usize {
    src[..pos].rfind('\n').map_or(0, |i| i + 1)
}
fn line_end(src: &str, pos: usize) -> usize {
    src[pos..].find('\n').map_or(src.len(), |i| pos + i)
}
/// The columns of `s`'s leading whitespace.
fn indent_cols(s: &str) -> usize {
    let mut col = 0;
    for c in s.chars() {
        match c {
            ' ' => col += 1,
            '\t' => col += TAB - col % TAB,
            _ => break,
        }
    }
    col
}
fn line_indent(src: &str, pos: usize) -> usize {
    let s = line_start(src, pos);
    indent_cols(&src[s..line_end(src, pos)])
}
/// The column of `pos` on its line.
fn column(src: &str, pos: usize) -> usize {
    let mut col = 0;
    for c in src[line_start(src, pos)..pos].chars() {
        col = if c == '\t' {
            col + TAB - col % TAB
        } else {
            col + 1
        };
    }
    col
}
fn spaces(n: usize) -> String {
    " ".repeat(n)
}

/// An open bracket (or the top level, `open` 0) around a position.
struct Frame {
    open: u8,
    at: usize,
    /// The indentation of the last `case`/`default` label line in this
    /// block (`CaseStatement`).
    case: Option<usize>,
    /// Where the statement in progress at this level starts.
    stmt: Option<usize>,
}

fn frames(src: &str, cls: &[Class], upto: usize) -> Vec<Frame> {
    let b = src.as_bytes();
    let mut st = vec![Frame {
        open: 0,
        at: 0,
        case: None,
        stmt: None,
    }];
    for i in 0..upto {
        let top = st.last_mut().unwrap();
        match cls[i] {
            Class::Comment | Class::Pre => continue,
            Class::Str => {
                top.stmt.get_or_insert(i);
                continue;
            }
            Class::Code => {}
        }
        let c = b[i];
        match c {
            b' ' | b'\t' | b'\n' | b'\r' => {}
            b'{' | b'(' | b'[' => {
                if c != b'{' {
                    top.stmt.get_or_insert(i);
                }
                st.push(Frame {
                    open: c,
                    at: i,
                    case: None,
                    stmt: None,
                });
            }
            b'}' | b')' | b']' => {
                if st.len() > 1 {
                    st.pop();
                }
                if c == b'}' {
                    st.last_mut().unwrap().stmt = None;
                }
            }
            b';' => top.stmt = None,
            b':' => {
                let scope = (i + 1 < b.len() && b[i + 1] == b':') || (i > 0 && b[i - 1] == b':');
                if !scope && (top.open == b'{' || top.open == 0) {
                    if let Some(s) = top.stmt {
                        let t = src[s..i].trim();
                        if t.starts_with("case ")
                            || t.starts_with("case(")
                            || t.starts_with("case'")
                            || t == "default"
                        {
                            top.case = Some(line_indent(src, s));
                            top.stmt = None;
                        } else if !t.is_empty() && t.chars().all(is_word) {
                            // An access specifier or a label.
                            top.stmt = None;
                        }
                    }
                }
            }
            _ => {
                top.stmt.get_or_insert(i);
            }
        }
    }
    st
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stmt {
    If,
    Try,
    Other,
}

/// The words that start a declaration rather than a statement.
const DECL: &[&str] = &[
    "const",
    "static",
    "auto",
    "unsigned",
    "signed",
    "long",
    "short",
    "int",
    "char",
    "bool",
    "float",
    "double",
    "void",
    "struct",
    "class",
    "enum",
    "union",
    "using",
    "typedef",
    "template",
    "namespace",
    "constexpr",
    "inline",
    "virtual",
    "extern",
    "volatile",
    "mutable",
    "register",
    "thread_local",
    "friend",
    "explicit",
    "typename",
    "decltype",
    "operator",
];

/// Whether the text of a statement in progress is a `Statement` (which
/// `continuedIndent` indents one more unit) and which kind; declarations
/// are not statements in `lang-cpp`.
fn statement(text: &str) -> Option<Stmt> {
    let t = text.trim_start();
    let w: String = t.chars().take_while(|&c| is_word(c)).collect();
    match w.as_str() {
        "if" | "else" => return Some(Stmt::If),
        "try" | "catch" => return Some(Stmt::Try),
        "for" | "while" | "do" | "switch" | "return" | "throw" | "goto" | "break" | "continue"
        | "co_return" | "co_yield" | "co_await" | "delete" | "new" | "sizeof" => {
            return Some(Stmt::Other)
        }
        w if DECL.contains(&w) => return None,
        _ => {}
    }
    (!declaration_like(t)).then_some(Stmt::Other)
}

/// `Type name`, `ns::Type<A, B>* name`, `T& name`: a declaration.
fn declaration_like(t: &str) -> bool {
    let b = t.as_bytes();
    let mut i = 0;
    let ident = |i: &mut usize| {
        let s = *i;
        while *i < b.len() && (b[*i].is_ascii_alphanumeric() || b[*i] == b'_') {
            *i += 1;
        }
        *i > s && !b[s].is_ascii_digit()
    };
    loop {
        if !ident(&mut i) {
            return false;
        }
        if i < b.len() && b[i] == b'<' {
            let mut depth = 0;
            while i < b.len() {
                match b[i] {
                    b'<' => depth += 1,
                    b'>' => {
                        depth -= 1;
                        if depth == 0 {
                            i += 1;
                            break;
                        }
                    }
                    b';' | b'{' | b'}' => return false,
                    _ => {}
                }
                i += 1;
            }
        }
        if t[i..].starts_with("::") {
            i += 2;
            continue;
        }
        break;
    }
    let s = i;
    while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\n' | b'*' | b'&') {
        i += 1;
    }
    i > s && i < b.len() && (b[i].is_ascii_alphabetic() || b[i] == b'_')
}

fn starts_word(s: &str, w: &str) -> bool {
    s.starts_with(w) && !s[w.len()..].chars().next().is_some_and(is_word)
}

/// `delimitedStrategy`: aligned with the first token after an opening
/// bracket that has one on its own line, else the bracket line's
/// indentation plus a unit (none when the text after is the closer).
fn delimited(src: &str, cls: &[Class], f: &Frame, pos: usize, closed: bool) -> usize {
    if let Some(col) = aligned(src, cls, f.at, pos) {
        return if closed { column(src, f.at) } else { col };
    }
    line_indent(src, f.at) + if closed { 0 } else { UNIT }
}
/// `bracketedAligned`: the column just after the bracket and the spaces
/// that follow it, when a token (not a comment) follows on the bracket's
/// line before `pos`.
fn aligned(src: &str, cls: &[Class], at: usize, pos: usize) -> Option<usize> {
    let b = src.as_bytes();
    let end = line_end(src, at).min(pos);
    let spaces = b[at + 1..].iter().take_while(|&&c| c == b' ').count();
    (at + 1..end)
        .find(|&j| !matches!(b[j], b' ' | b'\t' | b'\r') && cls[j] != Class::Comment)
        .map(|_| column(src, at + 1) + spaces)
}

/// The indentation (in columns) `lang-cpp` gives a line break at `pos`
/// with `after` the text after it on the line, or `None` inside a block
/// comment (`BlockComment: () => null`).
pub fn indent_at(src: &str, pos: usize, after: &str) -> Option<usize> {
    let (cls, _) = lex(src);
    if pos > 0 && cls[pos - 1] == Class::Comment && pos < src.len() && cls[pos] == Class::Comment {
        let start = (0..pos)
            .rev()
            .find(|&j| cls[j] != Class::Comment)
            .map_or(0, |j| j + 1);
        if src[start..].starts_with("/*") {
            return None;
        }
    }
    let st = frames(src, &cls, pos);
    let top = st.last().unwrap();
    let trimmed = after.trim_start();
    Some(match top.open {
        0 => 0,
        b'{' => {
            let closed = trimmed.starts_with('}');
            if !closed {
                if let Some(kind) = top.stmt.and_then(|s| statement(&src[s..pos])) {
                    let base = line_indent(src, top.stmt.unwrap());
                    let except = match kind {
                        Stmt::If => trimmed.starts_with('{') || starts_word(trimmed, "else"),
                        Stmt::Try => trimmed.starts_with('{') || starts_word(trimmed, "catch"),
                        Stmt::Other => after.starts_with('{'),
                    };
                    return Some(base + if except { 0 } else { UNIT });
                }
                if let Some(c) = top.case {
                    return Some(c + UNIT);
                }
            }
            delimited(src, &cls, top, pos, closed)
        }
        open => {
            let closed = trimmed.as_bytes().first() == Some(&closer(open));
            delimited(src, &cls, top, pos, closed)
        }
    })
}

/// `insertNewlineAndIndent`: a line break indented for the syntax, an
/// extra line when the cursor is between a pair of brackets, blank-line
/// whitespace dropped and whitespace after the cursor eaten.
pub fn newline_and_indent(src: &str, sel: Sel) -> Change {
    let (mut from, mut to) = (sel.from(), sel.to());
    let ls = line_start(src, from);
    let le = line_end(src, from);
    let b = src.as_bytes();
    let explode = from == to
        && from > 0
        && from < b.len()
        && matches!(
            (b[from - 1], b[from]),
            (b'(', b')') | (b'[', b']') | (b'{', b'}')
        );
    let after = if explode { "" } else { &src[from..le] };
    let indent = indent_at(src, from, after).unwrap_or_else(|| indent_cols(&src[ls..le]));
    while to < le && matches!(b[to], b' ' | b'\t' | b'\r') {
        to += 1;
    }
    if explode {
        to = from;
    } else if from > ls && from < ls + 100 && src[ls..from].trim().is_empty() {
        from = ls;
    }
    let mut insert = format!("\n{}", spaces(indent));
    if explode {
        insert.push('\n');
        insert.push_str(&spaces(indent_cols(&src[ls..le])));
    }
    Change {
        from,
        to,
        sel: Sel::cursor(from + 1 + indent),
        insert,
        kind: Kind::Other,
    }
}

/// The whitespace Enter at byte `at` starts the new line with.
pub fn indent_after_newline(src: &str, at: usize) -> String {
    let ch = newline_and_indent(src, Sel::cursor(at));
    ch.insert[1..].lines().next().unwrap_or("").to_string()
}

/// `indentOnInput` with `lang-cpp`'s `/^\s*(?:case |default:|\{|\})$/`:
/// re-indents the cursor's line once what is typed on it matches.
pub fn reindent_on_input(src: &str, cursor: usize) -> Option<Change> {
    let ls = line_start(src, cursor);
    if cursor > ls + 200 {
        return None;
    }
    let t = src[ls..cursor].trim_start();
    if !matches!(t, "{" | "}" | "default:" | "case ") {
        return None;
    }
    let line = &src[ls..line_end(src, cursor)];
    let indent = indent_at(src, ls, line)?;
    let cur = line.len() - line.trim_start_matches([' ', '\t']).len();
    let norm = spaces(indent);
    (src[ls..ls + cur] != norm).then(|| Change {
        from: ls,
        to: ls + cur,
        sel: Sel::cursor(cursor - cur + norm.len()),
        insert: norm,
        kind: Kind::Type,
    })
}

// --------------------------------------------------------- closeBrackets

/// `closeBrackets`' `before`: an opening bracket closes itself only before
/// whitespace, the end, or one of these.
const CLOSE_BEFORE: &str = ")]}:;>";

fn next_char(src: &str, at: usize) -> Option<char> {
    src[at..].chars().next()
}
fn prev_char(src: &str, at: usize) -> Option<char> {
    src[..at].chars().next_back()
}

/// `canStartStringAt`: not straight after a word, unless that word is a
/// string prefix.
fn can_start_string(src: &str, at: usize) -> bool {
    if !prev_char(src, at).is_some_and(is_word) {
        return true;
    }
    PREFIXES
        .iter()
        .any(|p| src[..at].ends_with(p) && !prev_char(src, at - p.len()).is_some_and(is_word))
}

/// A typed bracket or quote under `closeBrackets`: the pair inserted (or
/// wrapped round the selection), or a closer it inserted stepped over.
/// Also returns where a new auto-inserted closer sits.
pub fn type_char(
    src: &str,
    sel: Sel,
    ch: char,
    closed: &[usize],
) -> Option<(Change, Option<usize>)> {
    let h = sel.head;
    let wrap = |open: char, close: char| {
        let (f, t) = (sel.from(), sel.to());
        (
            Change {
                from: f,
                to: t,
                insert: format!("{open}{}{close}", &src[f..t]),
                sel: Sel {
                    anchor: sel.anchor + open.len_utf8(),
                    head: sel.head + open.len_utf8(),
                },
                kind: Kind::Type,
            },
            Some(t + open.len_utf8()),
        )
    };
    let pair = |open: char, close: char| {
        (
            Change {
                from: h,
                to: h,
                insert: format!("{open}{close}"),
                sel: Sel::cursor(h + 1),
                kind: Kind::Type,
            },
            Some(h + 1),
        )
    };
    let over = |c: char| {
        (
            Change {
                from: h,
                to: h + 1,
                insert: c.to_string(),
                sel: Sel::cursor(h + 1),
                kind: Kind::Type,
            },
            None,
        )
    };
    let next = next_char(src, h);
    match ch {
        '(' | '[' | '{' => {
            let close = closer(ch as u8) as char;
            if !sel.is_empty() {
                return Some(wrap(ch, close));
            }
            (next.is_none_or(|c| c.is_whitespace() || CLOSE_BEFORE.contains(c)))
                .then(|| pair(ch, close))
        }
        ')' | ']' | '}' => {
            (sel.is_empty() && closed.contains(&h) && next == Some(ch)).then(|| over(ch))
        }
        '\'' | '"' => {
            if !sel.is_empty() {
                return Some(wrap(ch, ch));
            }
            let (cls, _) = lex(src);
            if next == Some(ch) {
                let starts = cls[h] == Class::Str && (h == 0 || cls[h - 1] != Class::Str);
                if starts {
                    Some(pair(ch, ch))
                } else if closed.contains(&h) {
                    Some(over(ch))
                } else {
                    None
                }
            } else if !next.is_some_and(is_word) {
                let in_string = lex(&src[..h]).1;
                (can_start_string(src, h) && !in_string).then(|| pair(ch, ch))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Backspace: a selection, an empty bracket pair (`deleteBracketPair`), an
/// indentation unit in leading whitespace (`deleteCharBackward`), or one
/// character.
pub fn delete_backward(src: &str, sel: Sel) -> Option<Change> {
    let del = |from: usize, to: usize| Change {
        from,
        to,
        insert: String::new(),
        sel: Sel::cursor(from),
        kind: Kind::Delete,
    };
    if !sel.is_empty() {
        return Some(del(sel.from(), sel.to()));
    }
    let h = sel.head;
    let prev = prev_char(src, h)?;
    if matches!(prev, '(' | '[' | '{' | '\'' | '"') {
        let close = if matches!(prev, '\'' | '"') {
            prev
        } else {
            closer(prev as u8) as char
        };
        if next_char(src, h) == Some(close) {
            return Some(del(h - 1, h + 1));
        }
    }
    let ls = line_start(src, h);
    let before = &src[ls..h];
    if h > ls && h < ls + 200 && before.bytes().all(|b| b == b' ' || b == b'\t') {
        if before.ends_with('\t') {
            return Some(del(h - 1, h));
        }
        let col = indent_cols(before);
        let drop = if !col.is_multiple_of(UNIT) {
            col % UNIT
        } else {
            UNIT
        };
        let n = before
            .bytes()
            .rev()
            .take(drop)
            .take_while(|&b| b == b' ')
            .count();
        return Some(del(h - n, h));
    }
    Some(del(h - prev.len_utf8(), h))
}

// ---------------------------------------------------------- line commands

/// The starts of the lines a selection touches (`changeBySelectedLine`:
/// a range ending at a line start leaves that line out).
fn selected_lines(src: &str, sel: Sel) -> Vec<usize> {
    let (from, to) = (sel.from(), sel.to());
    let mut out = vec![];
    let mut pos = from;
    while pos <= to {
        let ls = line_start(src, pos);
        if (from == to || to > ls) && out.last() != Some(&ls) {
            out.push(ls);
        }
        let le = line_end(src, pos);
        if le >= src.len() {
            break;
        }
        pos = le + 1;
    }
    out
}
/// `selectedLineBlocks`: the whole lines a selection covers.
fn line_block(src: &str, sel: Sel) -> (usize, usize) {
    let lines = selected_lines(src, sel);
    let from = lines[0];
    (from, line_end(src, *lines.last().unwrap()))
}

/// `indentMore` (Tab, Cmd-]): a unit at the start of every selected line.
pub fn indent_more(src: &str, sel: Sel) -> Option<Change> {
    let edits = selected_lines(src, sel)
        .into_iter()
        .map(|ls| (ls, ls, spaces(UNIT)))
        .collect();
    compose(src, edits, sel, 1, Kind::Other)
}

/// `indentLess` (Shift-Tab, Cmd-[): a unit off every selected line.
pub fn indent_less(src: &str, sel: Sel) -> Option<Change> {
    let mut edits = vec![];
    for ls in selected_lines(src, sel) {
        let line = &src[ls..line_end(src, ls)];
        let space = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
        let col = indent_cols(space);
        if col == 0 {
            continue;
        }
        let insert = spaces(col.saturating_sub(UNIT));
        let keep = space
            .bytes()
            .zip(insert.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        edits.push((ls + keep, ls + space.len(), insert[keep..].to_string()));
    }
    compose(src, edits, sel, 1, Kind::Other).or_else(|| {
        Some(Change {
            from: sel.head,
            to: sel.head,
            insert: String::new(),
            sel,
            kind: Kind::Other,
        })
    })
}

/// `toggleComment` (Cmd-/) with `//`: comments every selected non-blank
/// line at their least indentation, or uncomments when all are.
pub fn toggle_comment(src: &str, sel: Sel) -> Option<Change> {
    struct L {
        ls: usize,
        indent: usize,
        empty: bool,
        comment: Option<usize>,
    }
    let starts = selected_lines(src, sel);
    let single = starts.len() == 1;
    let mut lines: Vec<L> = starts
        .into_iter()
        .map(|ls| {
            let text = &src[ls..line_end(src, ls)];
            let indent = text.len() - text.trim_start().len();
            L {
                ls,
                indent,
                empty: indent == text.len(),
                comment: text[indent..].starts_with("//").then_some(indent),
            }
        })
        .collect();
    let min = lines.iter().filter(|l| !l.empty).map(|l| l.indent).min();
    if let Some(min) = min {
        for l in lines.iter_mut().filter(|l| !l.empty) {
            l.indent = min;
        }
    }
    let edits: Vec<_> = if lines
        .iter()
        .any(|l| l.comment.is_none() && (!l.empty || single))
    {
        lines
            .iter()
            .filter(|l| single || !l.empty)
            .map(|l| (l.ls + l.indent, l.ls + l.indent, "// ".to_string()))
            .collect()
    } else {
        lines
            .iter()
            .filter_map(|l| {
                let from = l.ls + l.comment?;
                let to = from + 2 + usize::from(src[from + 2..].starts_with(' '));
                Some((from, to, String::new()))
            })
            .collect()
    };
    compose(src, edits, sel, 1, Kind::Other)
}

/// `moveLineUp`/`moveLineDown` (Alt-↑/↓): the selected lines swap with the
/// line above or below; nothing at the document's edge.
pub fn move_lines(src: &str, sel: Sel, up: bool) -> Option<Change> {
    let (bs, be) = line_block(src, sel);
    let block = &src[bs..be];
    if up {
        if bs == 0 {
            return None;
        }
        let ps = line_start(src, bs - 1);
        let prev = &src[ps..bs - 1];
        let d = prev.len() + 1;
        Some(Change {
            from: ps,
            to: be,
            insert: format!("{block}\n{prev}"),
            sel: Sel {
                anchor: sel.anchor - d,
                head: sel.head - d,
            },
            kind: Kind::Other,
        })
    } else {
        if be >= src.len() {
            return None;
        }
        let ne = line_end(src, be + 1);
        let next = &src[be + 1..ne];
        let d = next.len() + 1;
        Some(Change {
            from: bs,
            to: ne,
            insert: format!("{next}\n{block}"),
            sel: Sel {
                anchor: sel.anchor + d,
                head: sel.head + d,
            },
            kind: Kind::Other,
        })
    }
}

/// `copyLineUp`/`copyLineDown` (Shift-Alt-↑/↓): the selected lines
/// duplicated; the selection goes with the lower copy going down.
pub fn copy_lines(src: &str, sel: Sel, up: bool) -> Change {
    let (bs, be) = line_block(src, sel);
    let block = &src[bs..be];
    if up {
        compose(
            src,
            vec![(be, be, format!("\n{block}"))],
            sel,
            -1,
            Kind::Other,
        )
        .unwrap()
    } else {
        compose(
            src,
            vec![(bs, bs, format!("{block}\n"))],
            sel,
            -1,
            Kind::Other,
        )
        .unwrap()
    }
}

/// `deleteLine` (Shift-Cmd-K): the selected lines go; the cursor keeps its
/// column on the line that takes their place.
pub fn delete_line(src: &str, sel: Sel) -> Change {
    let (mut from, mut to) = line_block(src, sel);
    let be = to;
    if from > 0 {
        from -= 1;
    } else if to < src.len() {
        to += 1;
    }
    // `moveVertically` down, then mapped through the deletion.
    // The column in chars: a byte column would land inside a multibyte
    // char on the next line.
    let col = src[line_start(src, sel.head)..sel.head].chars().count();
    let target = if be < src.len() {
        let ns = be + 1;
        let next = &src[ns..line_end(src, ns)];
        ns + next.char_indices().nth(col).map_or(next.len(), |(i, _)| i)
    } else {
        src.len()
    };
    let head = map_pos(target, from, to, 0, -1);
    Change {
        from,
        to,
        insert: String::new(),
        sel: Sel::cursor(head),
        kind: Kind::Delete,
    }
}

/// `selectLine` (Ctrl-L on macOS): the selected lines and their breaks.
pub fn select_line(src: &str, sel: Sel) -> Sel {
    let (bs, be) = line_block(src, sel);
    Sel {
        anchor: bs,
        head: (be + 1).min(src.len()),
    }
}

/// `cursorMatchingBracket` (Shift-Cmd-\): to the partner of the bracket
/// next to the cursor.
pub fn to_matching_bracket(src: &str, sel: Sel) -> Option<Sel> {
    let (cls, _) = lex(src);
    let h = sel.head;
    let m = match_at(src, &cls, h, -1)
        .or_else(|| match_at(src, &cls, h, 1))
        .or_else(|| (h > 0).then(|| match_at(src, &cls, h - 1, 1)).flatten())
        .or_else(|| {
            (h < src.len())
                .then(|| match_at(src, &cls, h + 1, -1))
                .flatten()
        })?;
    let end = m.end?;
    let head = if m.start == h { end + 1 } else { end };
    Some(Sel::cursor(head))
}

/// `cursorLineBoundaryBackward` (Home, Cmd-←): to the end of the
/// indentation, or from there to the line start.
pub fn line_home(src: &str, sel: Sel, extend: bool) -> Sel {
    let ls = line_start(src, sel.head);
    let text = &src[ls..line_end(src, sel.head)];
    let indent = ls + text.len() - text.trim_start_matches([' ', '\t']).len();
    let head = if sel.head != indent { indent } else { ls };
    if extend {
        Sel {
            anchor: sel.anchor,
            head,
        }
    } else {
        Sel::cursor(head)
    }
}

// ----------------------------------------------------------- completion

/// The site's `CPP_WORDS`, verbatim: keywords and common std names.
pub const CPP_WORDS: &[&str] = &[
    "alignas",
    "alignof",
    "auto",
    "bool",
    "break",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "constexpr",
    "continue",
    "default",
    "delete",
    "do",
    "double",
    "else",
    "enum",
    "explicit",
    "extern",
    "false",
    "float",
    "for",
    "friend",
    "goto",
    "if",
    "inline",
    "int",
    "long",
    "mutable",
    "namespace",
    "new",
    "noexcept",
    "nullptr",
    "operator",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "signed",
    "sizeof",
    "static",
    "struct",
    "switch",
    "template",
    "this",
    "throw",
    "true",
    "try",
    "typedef",
    "typename",
    "union",
    "unsigned",
    "using",
    "virtual",
    "void",
    "volatile",
    "while",
    "std",
    "size_t",
    "int64_t",
    "uint64_t",
    "int32_t",
    "uint32_t",
    "cout",
    "cin",
    "cerr",
    "endl",
    "printf",
    "scanf",
    "vector",
    "string",
    "array",
    "pair",
    "map",
    "set",
    "unordered_map",
    "unordered_set",
    "deque",
    "queue",
    "stack",
    "tuple",
    "push_back",
    "emplace_back",
    "pop_back",
    "begin",
    "end",
    "size",
    "empty",
    "front",
    "back",
    "insert",
    "erase",
    "find",
    "count",
    "make_pair",
    "sort",
    "reverse",
    "swap",
    "min",
    "max",
    "abs",
];

/// One completion: its label, where its typed word starts, its score and
/// the label's matched characters (`cm-completionMatchedText`).
#[derive(Clone, Debug, PartialEq)]
pub struct Opt {
    pub label: String,
    pub from: usize,
    pub score: i32,
    pub matched: Vec<(usize, usize)>,
}

/// An open completion tooltip.
#[derive(Clone, Debug, PartialEq)]
pub struct Completion {
    /// Where the tooltip is anchored: the start of the typed word.
    pub from: usize,
    pub explicit: bool,
    pub selected: usize,
    pub options: Vec<Opt>,
    pub opened_at: f64,
}
/// `maxRenderedOptions`.
pub const MAX_RENDERED: usize = 100;
impl Completion {
    /// `rangeAroundSelected`: the slice of options the list renders.
    pub fn window(&self) -> (usize, usize) {
        let (total, sel, max) = (self.options.len(), self.selected, MAX_RENDERED);
        if total <= max {
            return (0, total);
        }
        if sel <= total >> 1 {
            let off = sel / max;
            return (off * max, ((off + 1) * max).min(total));
        }
        let off = (total - sel) / max;
        (total.saturating_sub((off + 1) * max), total - off * max)
    }
}

/// CodeMirror's `FuzzyMatcher.match`: a score (more negative is worse)
/// and the matched char ranges, or `None`.
pub fn fuzzy(pattern: &str, word: &str) -> Option<(i32, Vec<(usize, usize)>)> {
    const NOT_FULL: i32 = -100;
    const CASE_FOLD: i32 = -200;
    const BY_WORD: i32 = -100;
    const NOT_START: i32 = -700;
    const GAP: i32 = -1100;
    let chars: Vec<char> = pattern.chars().collect();
    let folded: Vec<char> = chars
        .iter()
        .map(|&c| {
            let up: String = c.to_uppercase().collect();
            let s = if up == c.to_string() {
                c.to_lowercase().collect::<String>()
            } else {
                up
            };
            s.chars().next().unwrap_or(c)
        })
        .collect();
    let w: Vec<char> = word.chars().collect();
    let len = chars.len();
    if len == 0 {
        return Some((NOT_FULL, vec![]));
    }
    if w.len() < len {
        return None;
    }
    if len == 1 {
        let mut score = if w.len() == 1 { 0 } else { NOT_FULL };
        if w[0] == chars[0] {
        } else if w[0] == folded[0] {
            score += CASE_FOLD;
        } else {
            return None;
        }
        return Some((score, vec![(0, 1)]));
    }
    let direct = word.find(pattern).map(|b| word[..b].chars().count());
    if direct == Some(0) {
        let score = if w.len() == len { 0 } else { NOT_FULL };
        return Some((score, vec![(0, len)]));
    }
    let wl = w.len() as i32;
    let result = |score: i32, positions: &[usize]| {
        let mut out: Vec<(usize, usize)> = vec![];
        for &p in positions {
            match out.last_mut() {
                Some(last) if last.1 == p => last.1 = p + 1,
                _ => out.push((p, p + 1)),
            }
        }
        Some((score - wl, out))
    };
    let e = w.len().min(200);
    let mut any = vec![0; len];
    let mut any_to = 0;
    if direct.is_none() {
        for (i, &c) in w.iter().enumerate().take(e) {
            if any_to < len && (c == chars[any_to] || c == folded[any_to]) {
                any[any_to] = i;
                any_to += 1;
            }
        }
        if any_to < len {
            return None;
        }
    }
    let (mut precise_to, mut by_word_to, mut by_word_folded) = (0, 0, false);
    let mut by_word = vec![0; len];
    let (mut adjacent_to, mut adjacent_start, mut adjacent_end) = (0, None, 0);
    let has_lower = w.iter().any(|c| c.is_ascii_lowercase());
    let mut word_adjacent = true;
    let mut prev_type = 0;
    let mut i = 0;
    while i < e && by_word_to < len {
        let next = w[i];
        if direct.is_none() {
            if precise_to < len && next == chars[precise_to] {
                precise_to += 1;
            }
            if adjacent_to < len {
                if next == chars[adjacent_to] || next == folded[adjacent_to] {
                    if adjacent_to == 0 {
                        adjacent_start = Some(i);
                    }
                    adjacent_end = i + 1;
                    adjacent_to += 1;
                } else {
                    adjacent_to = 0;
                }
            }
        }
        let ty = if (next as u32) < 0xff {
            if next.is_ascii_digit() || next.is_ascii_lowercase() {
                2
            } else if next.is_ascii_uppercase() {
                1
            } else {
                0
            }
        } else if next.is_uppercase() {
            1
        } else if next.is_lowercase() {
            2
        } else {
            0
        };
        if i == 0 || (ty == 1 && has_lower) || (prev_type == 0 && ty != 0) {
            if chars[by_word_to] == next || {
                let f = folded[by_word_to] == next;
                if f {
                    by_word_folded = true;
                }
                f
            } {
                by_word[by_word_to] = i;
                by_word_to += 1;
            } else {
                // `byWord.length`: the matcher's reused buffer, non-empty
                // once any option matched by word, so in practice always.
                word_adjacent = false;
            }
        }
        prev_type = ty;
        i += 1;
    }
    let _ = precise_to;
    let fold = |f: bool| if f { CASE_FOLD } else { 0 };
    if by_word_to == len && by_word[0] == 0 && word_adjacent {
        return result(BY_WORD + fold(by_word_folded), &by_word);
    }
    if adjacent_to == len && adjacent_start == Some(0) {
        let score = CASE_FOLD - wl + if adjacent_end == w.len() { 0 } else { NOT_FULL };
        return Some((score, vec![(0, adjacent_end)]));
    }
    if let Some(d) = direct {
        return Some((NOT_START - wl, vec![(d, d + len)]));
    }
    if adjacent_to == len {
        let s = adjacent_start.unwrap_or(0);
        return Some((CASE_FOLD + NOT_START - wl, vec![(s, adjacent_end)]));
    }
    if by_word_to == len {
        return result(
            BY_WORD + fold(by_word_folded) + NOT_START + if word_adjacent { 0 } else { GAP },
            &by_word,
        );
    }
    if len == 2 {
        return None;
    }
    result(
        (if any[0] > 0 { NOT_START } else { 0 }) + CASE_FOLD + GAP,
        &any,
    )
}

/// `String.prototype.localeCompare` as Chrome's ICU orders these labels:
/// punctuation before digits before letters, letters case-blind first,
/// then lower before upper.
pub fn collate(a: &str, b: &str) -> std::cmp::Ordering {
    let key = |c: char| {
        let class = if c.is_alphabetic() {
            2
        } else if c.is_numeric() {
            1
        } else {
            0
        };
        (class, c.to_lowercase().next().unwrap_or(c))
    };
    let primary = a.chars().map(key).cmp(b.chars().map(key));
    primary.then_with(|| {
        for (x, y) in a.chars().zip(b.chars()) {
            if x != y {
                return x.is_uppercase().cmp(&y.is_uppercase());
            }
        }
        a.len().cmp(&b.len())
    })
}

/// The word before `at`: `[A-Za-z0-9_]+` for the keyword list
/// (`completeFromList`'s `/\w+$/`), any letter or number for the
/// document's words (`completeAnyWord`).
fn word_before(src: &str, at: usize, unicode: bool) -> usize {
    let mut from = at;
    for (i, c) in src[..at].char_indices().rev() {
        let ok = if unicode {
            is_word(c)
        } else {
            c.is_ascii_alphanumeric() || c == '_'
        };
        if !ok {
            break;
        }
        from = i;
    }
    from
}

/// `completeAnyWord`'s words: each distinct word in document order but
/// the one being typed (at `ignore`), at most 2000.
fn doc_words(src: &str, ignore: usize) -> Vec<(usize, &str)> {
    let mut seen = std::collections::HashSet::new();
    let mut out = vec![];
    let mut start = None;
    for (i, c) in src.char_indices().chain(std::iter::once((src.len(), ' '))) {
        match (is_word(c), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                let w = &src[s..i];
                if s != ignore && seen.insert(w) {
                    out.push((s, w));
                    if out.len() >= 2000 {
                        break;
                    }
                }
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// The completion list at `at`, or `None` when no source offers anything
/// (`explicit` is Ctrl-Space: offered even with nothing typed).
pub fn complete(src: &str, at: usize, explicit: bool, now: f64) -> Option<Completion> {
    let mut options: Vec<Opt> = vec![];
    let kw_from = word_before(src, at, false);
    if kw_from < at || explicit {
        let pattern = &src[kw_from..at];
        for &label in CPP_WORDS {
            if let Some((score, matched)) = fuzzy(pattern, label) {
                options.push(Opt {
                    label: label.into(),
                    from: kw_from,
                    score,
                    matched,
                });
            }
        }
    }
    let doc_from = word_before(src, at, true);
    if doc_from < at || explicit {
        let pattern = &src[doc_from..at];
        for (_, w) in doc_words(src, doc_from) {
            if CPP_WORDS.contains(&w) {
                continue;
            }
            if let Some((score, matched)) = fuzzy(pattern, w) {
                options.push(Opt {
                    label: w.into(),
                    from: doc_from,
                    score,
                    matched,
                });
            }
        }
    }
    options.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| collate(&a.label, &b.label))
    });
    options.dedup_by(|b, a| a.label == b.label);
    if options.is_empty() {
        return None;
    }
    Some(Completion {
        from: options.iter().map(|o| o.from).min().unwrap(),
        explicit,
        selected: 0,
        options,
        opened_at: now,
    })
}

/// The labels the site offers for a word typed before byte `at`.
pub fn completions(src: &str, at: usize) -> Vec<String> {
    complete(src, at, false, 0.)
        .map(|c| c.options.into_iter().map(|o| o.label).collect())
        .unwrap_or_default()
}

/// The tooltip's rows (`.cm-tooltip-autocomplete > ul > li`): padding 1px
/// above and below a 1.2 × 12px line, on Chrome's 1/64 px grid.
pub const COMPLETE_ROW: f32 = 16.390625;
/// `ul { max-height: 10em }` at 12px.
pub const COMPLETE_MAX_H: f32 = 120.;
/// `moveCompletionSelection(…, "page")`: one tooltip height of rows,
/// less one, at least two (from the rounded `offsetHeight`s).
fn page_step(rows: usize) -> usize {
    let h = ((rows as f32 * COMPLETE_ROW).min(COMPLETE_MAX_H) + 2.).round();
    ((h / COMPLETE_ROW.round()).floor() as usize)
        .saturating_sub(1)
        .max(2)
}

// -------------------------------------------------------------- history

#[derive(Default, Clone)]
struct History {
    done: Vec<(String, Sel)>,
    undone: Vec<(String, Sel)>,
    last: Option<(f64, usize, usize, Sel)>,
}
impl History {
    /// `newGroupDelay` 500 ms; `minDepth` 100.
    fn record(&mut self, before: &str, before_sel: Sel, ch: &Change, now: f64, force: bool) {
        let join = force
            || matches!(ch.kind, Kind::Type | Kind::Delete)
                && self.last.is_some_and(|(t, f, e, s)| {
                    now - t < 0.5 && s == before_sel && ch.to >= f && ch.from <= e
                });
        if !join {
            self.done.push((before.to_string(), before_sel));
            if self.done.len() > 100 {
                self.done.remove(0);
            }
        }
        self.undone.clear();
        let end = ch.from + ch.insert.len();
        let (f, e) = match (force, self.last) {
            (true, Some((_, f, e, _))) => (
                map_pos(f, ch.from, ch.to, ch.insert.len(), -1).min(ch.from),
                map_pos(e, ch.from, ch.to, ch.insert.len(), 1).max(end),
            ),
            _ => (ch.from, end),
        };
        self.last = Some((now, f, e, ch.sel));
    }
    fn step(&mut self, src: &mut String, sel: &mut Sel, redo: bool) -> bool {
        let (from, to) = if redo {
            (&mut self.undone, &mut self.done)
        } else {
            (&mut self.done, &mut self.undone)
        };
        let Some((text, s)) = from.pop() else {
            return false;
        };
        to.push((std::mem::replace(src, text), *sel));
        *sel = s;
        self.last = None;
        true
    }
}

/// The single replaced range between two texts: `(from, old_to, new_to)`.
pub fn diff(old: &str, new: &str) -> (usize, usize, usize) {
    let mut p = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(p) || !new.is_char_boundary(p) {
        p -= 1;
    }
    let max = old.len().min(new.len()) - p;
    let mut s = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take(max)
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(old.len() - s) || !new.is_char_boundary(new.len() - s) {
        s -= 1;
    }
    (p, old.len() - s, new.len() - s)
}

// ---------------------------------------------------------------- folds

/// `foldGutter`'s folded ranges (byte offsets into the source), shown as
/// a `…` placeholder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folds {
    ranges: Vec<(usize, usize)>,
}
/// `foldGutter`'s `placeholderText`.
pub const PLACEHOLDER: char = '…';
impl Folds {
    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }
    /// The outermost folds, in order (what is drawn as placeholders).
    pub fn shown(&self) -> Vec<(usize, usize)> {
        self.visible().collect()
    }
    fn visible(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        let mut end = 0;
        self.ranges.iter().copied().filter(move |&(f, t)| {
            let keep = f >= end;
            if keep {
                end = t;
            }
            keep
        })
    }
    /// The fold marker's click: folds the line's range, or unfolds the
    /// fold that starts on it. False when the line has neither.
    pub fn toggle_line(&mut self, src: &str, line: usize) -> bool {
        if let Some(i) = self
            .ranges
            .iter()
            .position(|&(f, _)| 1 + src[..f].matches('\n').count() == line)
        {
            self.ranges.remove(i);
            return true;
        }
        let Some(r) = fold_ranges(src)
            .into_iter()
            .find(|r: &FoldRange| r.line == line)
        else {
            return false;
        };
        self.ranges.push((r.from, r.to));
        self.ranges.sort_unstable();
        true
    }
    /// Whether a fold starts on 1-based `line`.
    pub fn is_folded(&self, src: &str, line: usize) -> bool {
        self.ranges
            .iter()
            .any(|&(f, _)| 1 + src[..f.min(src.len())].matches('\n').count() == line)
    }
    /// The placeholder click: unfolds the fold whose placeholder is at
    /// display char `at`.
    pub fn unfold_placeholder(&mut self, src: &str, at: usize) -> bool {
        let Some((f, _)) = self.visible().find(|&(f, _)| self.to_display(src, f) == at) else {
            return false;
        };
        self.ranges.retain(|&(a, _)| a != f);
        true
    }
    /// Unfolds whatever hides the byte `at`.
    pub fn unfold_at(&mut self, at: usize) {
        self.ranges.retain(|&(f, t)| at < f || at > t)
    }
    /// Maps the folds through a replacement of `from..to` by `len` bytes:
    /// one it touches unfolds.
    pub fn map(&mut self, from: usize, to: usize, len: usize) {
        self.ranges.retain_mut(|(f, t)| {
            if to <= *f {
                *f = *f - (to - from) + len;
                *t = *t - (to - from) + len;
                true
            } else {
                from >= *t
            }
        });
    }
    /// The text as drawn: each outermost fold replaced by `…`.
    pub fn display(&self, src: &str) -> String {
        if self.ranges.is_empty() {
            return src.to_string();
        }
        let mut out = String::with_capacity(src.len());
        let mut at = 0;
        for (f, t) in self.visible() {
            out.push_str(&src[at..f]);
            out.push(PLACEHOLDER);
            at = t;
        }
        out.push_str(&src[at..]);
        out
    }
    /// A source byte as a display char index (inside a fold: its
    /// placeholder).
    pub fn to_display(&self, src: &str, byte: usize) -> usize {
        let mut chars = 0;
        let mut at = 0;
        for (f, t) in self.visible() {
            if byte <= f {
                break;
            }
            chars += src[at..f].chars().count();
            if byte < t {
                return chars;
            }
            chars += 1;
            at = t;
        }
        chars + src[at..byte.max(at)].chars().count()
    }
    /// A display char index as a source byte (after a placeholder: its
    /// fold's end).
    pub fn to_source(&self, src: &str, ch: usize) -> usize {
        let mut left = ch;
        let mut at = 0;
        for (f, t) in self.visible() {
            let n = src[at..f].chars().count();
            if left <= n {
                return at
                    + src[at..f]
                        .char_indices()
                        .nth(left)
                        .map_or(f - at, |(i, _)| i);
            }
            left -= n + 1;
            at = t;
            if left == 0 {
                return t;
            }
        }
        at + src[at..]
            .char_indices()
            .nth(left)
            .map_or(src.len() - at, |(i, _)| i)
    }
    /// The display row of 1-based source `line`, `None` when it starts
    /// inside a fold.
    pub fn row_of_line(&self, src: &str, line: usize) -> Option<usize> {
        self.rows(src).get(line - 1).copied().flatten()
    }
    /// Every source line's display row.
    pub fn rows(&self, src: &str) -> Vec<Option<usize>> {
        let folds: Vec<(usize, usize)> = self.visible().collect();
        let mut out = vec![];
        let mut row = 0;
        let mut starts = std::iter::once(0).chain(src.match_indices('\n').map(|(i, _)| i + 1));
        let mut k = 0;
        for s in &mut starts {
            while k < folds.len() && folds[k].1 < s {
                k += 1;
            }
            let hidden = k < folds.len() && folds[k].0 < s && s <= folds[k].1;
            if hidden {
                out.push(None);
            } else {
                out.push(Some(row));
                row += 1;
            }
        }
        out
    }
    /// The 1-based source line drawn on display `row`.
    pub fn line_of_row(&self, src: &str, row: usize) -> usize {
        self.rows(src)
            .iter()
            .position(|r| *r == Some(row))
            .map_or(1, |i| i + 1)
    }
}

// ----------------------------------------------------------------- find

/// The browser's find: every case-blind match of `needle`, left to right,
/// as byte ranges.
pub fn find_all(hay: &str, needle: &str) -> Vec<(usize, usize)> {
    let low = |c: char| c.to_lowercase().next().unwrap_or(c);
    let n: Vec<char> = needle.chars().map(low).collect();
    if n.is_empty() {
        return vec![];
    }
    let h: Vec<(usize, char)> = hay.char_indices().map(|(i, c)| (i, low(c))).collect();
    let mut out = vec![];
    let mut i = 0;
    while i + n.len() <= h.len() {
        if h[i..i + n.len()].iter().map(|p| p.1).eq(n.iter().copied()) {
            let end = h.get(i + n.len()).map_or(hay.len(), |p| p.0);
            out.push((h[i].0, end));
            i += n.len();
        } else {
            i += 1;
        }
    }
    out
}

// ---------------------------------------------------------------- model

/// The editor's own keys (the text widget keeps plain movement, mouse
/// selection, the clipboard and forward deletion).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Enter,
    Tab,
    ShiftTab,
    Backspace,
    Escape,
    Up,
    Down,
    PageUp,
    PageDown,
    StartCompletion,
    ToggleComment,
    MoveLineUp,
    MoveLineDown,
    CopyLineUp,
    CopyLineDown,
    DeleteLine,
    IndentMore,
    IndentLess,
    SelectLine,
    MatchingBracket,
    Home { extend: bool },
    Undo,
    Redo,
}

/// Whether the editor took a key (else the text widget gets it) and
/// whether the text changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub handled: bool,
    pub changed: bool,
}

/// The editor's state beside the text (which `AppState` owns): the
/// selection, undo history, auto-inserted closers, the completion list
/// and the folds.
#[derive(Clone, Default)]
pub struct Model {
    pub sel: Sel,
    pub completion: Option<Completion>,
    pub folds: Folds,
    history: History,
    /// Closers `closeBrackets` inserted (it steps over only these).
    closed: Vec<usize>,
    /// When typing last asked for completions (`activateOnTypingDelay`).
    pending: Option<f64>,
}

/// `activateOnTypingDelay`.
const TYPING_DELAY: f64 = 0.1;
/// `interactionDelay`: a just-opened list ignores selection keys.
const INTERACTION_DELAY: f64 = 0.075;

impl Model {
    fn apply(&mut self, src: &mut String, ch: Change, now: f64, force: bool) {
        let before_sel = self.sel;
        let before = src.clone();
        ch.apply(src);
        self.history.record(&before, before_sel, &ch, now, force);
        self.mapped(&ch);
        self.sel = ch.sel;
        self.keep_closed(src);
    }
    /// Folds and tracked closers through a change.
    fn mapped(&mut self, ch: &Change) {
        let len = ch.insert.len();
        self.folds.map(ch.from, ch.to, len);
        self.closed = self
            .closed
            .iter()
            .filter(|&&p| p < ch.from || p >= ch.to || ch.from == ch.to)
            .map(|&p| map_pos(p, ch.from, ch.to, len, 1))
            .collect();
    }
    /// `closeBrackets` forgets closers off the cursor's line.
    fn keep_closed(&mut self, src: &str) {
        let h = self.sel.head.min(src.len());
        let (ls, le) = (line_start(src, h), line_end(src, h));
        self.closed.retain(|&p| p >= ls && p <= le);
    }

    /// Typed text: `closeBrackets`, then `indentOnInput`, then the
    /// completion list (filtered while it is open, asked for after a
    /// pause otherwise).
    pub fn text(&mut self, src: &mut String, s: &str, now: f64) -> bool {
        let mut chars = s.chars();
        let one = chars.next().filter(|_| chars.next().is_none());
        let (ch, closer) = one
            .and_then(|c| type_char(src, self.sel, c, &self.closed))
            .unwrap_or_else(|| {
                let (f, t) = (self.sel.from(), self.sel.to());
                (
                    Change {
                        from: f,
                        to: t,
                        insert: s.into(),
                        sel: Sel::cursor(f + s.len()),
                        kind: Kind::Type,
                    },
                    None,
                )
            });
        self.apply(src, ch, now, false);
        if let Some(p) = closer {
            self.closed.push(p);
        }
        if let Some(r) = reindent_on_input(src, self.sel.head) {
            self.apply(src, r, now, true);
        }
        if self.completion.is_some() && s.chars().all(is_word) {
            self.refilter(src);
        } else {
            self.completion = None;
            self.pending = Some(now);
        }
        true
    }

    /// A change the text widget made (paste, cut, forward delete, IME).
    pub fn external(&mut self, before: &str, src: &str, sel: Sel, kind: Kind, now: f64) {
        let (from, old_to, new_to) = diff(before, src);
        let ch = Change {
            from,
            to: old_to,
            insert: src[from..new_to].to_string(),
            sel,
            kind,
        };
        self.history.record(before, self.sel, &ch, now, false);
        self.mapped(&ch);
        self.sel = sel;
        self.keep_closed(src);
        if kind == Kind::Delete && self.completion.is_some() {
            self.refilter(src)
        } else {
            self.completion = None;
        }
    }

    /// The selection moved without an edit: the list closes.
    pub fn select(&mut self, sel: Sel) {
        if sel != self.sel {
            self.sel = sel;
            self.completion = None;
            self.pending = None;
        }
    }

    /// Opens a pending list once typing has paused. Returns when to look
    /// again, if still waiting.
    pub fn poll(&mut self, src: &str, now: f64) -> Option<f64> {
        let t = self.pending?;
        if now - t < TYPING_DELAY {
            return Some(t + TYPING_DELAY);
        }
        self.pending = None;
        if self.sel.is_empty() {
            // Opened when the pause ran out, however late this looks.
            self.completion = complete(src, self.sel.head, false, t + TYPING_DELAY);
        }
        None
    }

    fn refilter(&mut self, src: &str) {
        let Some(old) = self.completion.take() else {
            return;
        };
        let h = self.sel.head;
        if !self.sel.is_empty() || h < old.from || (h == old.from && !old.explicit) {
            return;
        }
        if let Some(mut c) = complete(src, h, old.explicit, old.opened_at) {
            let keep = old.options.get(old.selected).map(|o| &o.label);
            c.selected = keep
                .and_then(|l| c.options.iter().position(|o| &o.label == l))
                .unwrap_or(0);
            self.completion = Some(c);
        }
    }

    /// Accepts option `i` of the open list (Enter, or a click).
    pub fn accept(&mut self, src: &mut String, i: usize, now: f64) -> bool {
        let Some(c) = self.completion.take() else {
            return false;
        };
        let Some(o) = c.options.get(i) else {
            return false;
        };
        let h = self.sel.head;
        let ch = Change {
            from: o.from,
            to: h,
            insert: o.label.clone(),
            sel: Sel::cursor(o.from + o.label.len()),
            kind: Kind::Other,
        };
        self.apply(src, ch, now, false);
        if let Some(r) = reindent_on_input(src, self.sel.head) {
            self.apply(src, r, now, true);
        }
        true
    }

    /// One of the editor's keys.
    pub fn key(&mut self, src: &mut String, k: Key, now: f64) -> Outcome {
        let done = |changed| Outcome {
            handled: true,
            changed,
        };
        let open = self
            .completion
            .as_ref()
            .is_some_and(|c| now - c.opened_at >= INTERACTION_DELAY);
        match k {
            Key::Up | Key::Down | Key::PageUp | Key::PageDown if open => {
                let c = self.completion.as_mut().unwrap();
                let n = c.options.len();
                let (w0, w1) = c.window();
                let step = if matches!(k, Key::PageUp | Key::PageDown) {
                    page_step(w1 - w0)
                } else {
                    1
                };
                let page = matches!(k, Key::PageUp | Key::PageDown);
                let fwd = matches!(k, Key::Down | Key::PageDown);
                let s = c.selected as isize + if fwd { step as isize } else { -(step as isize) };
                c.selected = if s < 0 {
                    if page {
                        0
                    } else {
                        n - 1
                    }
                } else if s as usize >= n {
                    if page {
                        n - 1
                    } else {
                        0
                    }
                } else {
                    s as usize
                };
                return done(false);
            }
            Key::Up | Key::Down | Key::PageUp | Key::PageDown => {
                return Outcome::default();
            }
            Key::Enter if open => {
                let i = self.completion.as_ref().unwrap().selected;
                return done(self.accept(src, i, now));
            }
            Key::Escape => {
                if self.completion.take().is_none() && !self.sel.is_empty() {
                    self.sel = Sel::cursor(self.sel.head);
                }
                self.pending = None;
                return done(false);
            }
            Key::StartCompletion => {
                self.pending = None;
                self.completion = complete(src, self.sel.head, true, now);
                return done(false);
            }
            Key::Undo | Key::Redo => {
                let before = src.clone();
                let mut sel = self.sel;
                let changed = self.history.step(src, &mut sel, k == Key::Redo);
                if changed {
                    let (from, old_to, new_to) = diff(&before, src);
                    self.folds.map(from, old_to, new_to - from);
                    self.closed.clear();
                }
                self.sel = sel;
                self.completion = None;
                self.pending = None;
                return done(changed);
            }
            Key::Home { extend } => {
                let sel = line_home(src, self.sel, extend);
                self.select(sel);
                return done(false);
            }
            Key::SelectLine => {
                let sel = select_line(src, self.sel);
                self.select(sel);
                return done(false);
            }
            Key::MatchingBracket => {
                return match to_matching_bracket(src, self.sel) {
                    Some(sel) => {
                        self.select(sel);
                        done(false)
                    }
                    None => Outcome::default(),
                };
            }
            _ => {}
        }
        let ch = match k {
            Key::Enter => Some(newline_and_indent(src, self.sel)),
            Key::Tab | Key::IndentMore => indent_more(src, self.sel),
            Key::ShiftTab | Key::IndentLess => indent_less(src, self.sel),
            Key::Backspace => delete_backward(src, self.sel),
            Key::ToggleComment => toggle_comment(src, self.sel),
            Key::MoveLineUp => move_lines(src, self.sel, true),
            Key::MoveLineDown => move_lines(src, self.sel, false),
            Key::CopyLineUp => Some(copy_lines(src, self.sel, true)),
            Key::CopyLineDown => Some(copy_lines(src, self.sel, false)),
            Key::DeleteLine => Some(delete_line(src, self.sel)),
            _ => None,
        };
        let Some(ch) = ch else {
            // Backspace at the start: nothing to delete, still the editor's.
            return Outcome {
                handled: k == Key::Backspace,
                changed: false,
            };
        };
        let changed = ch.from != ch.to || !ch.insert.is_empty();
        let kind = ch.kind;
        if changed {
            self.apply(src, ch, now, false);
        } else {
            self.select(ch.sel);
        }
        if kind == Kind::Delete && k == Key::Backspace && self.completion.is_some() {
            self.refilter(src);
        } else {
            self.completion = None;
            self.pending = None;
        }
        done(changed)
    }
}
