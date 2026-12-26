//! The value of the code under the pointer, at the step on screen: a name,
//! and the simple `a[i]`, `p->x` and `s.x` round it.
//!
//! The memory model knows names, not scopes, and holds whatever bytes lie in
//! a variable whose declaration has not run. So the source decides which
//! variable a name is, whether it exists yet, and what a pointer points to;
//! the model gives the value. Anything left in doubt has no value here.
use crate::state::Background;
use crate::views::editor_pane::parser;
use eframe::egui::Context;
use engine::{
    model::{Cell as Shown, CellArena, Kind, VisualMemory},
    steps::Event,
    Session,
};
use runner::Lang;
use std::{cell::Cell, ops::Range, sync::Arc};
use tree_sitter::Node;

/// A container whose bytes the engine could not read as one.
const UNKNOWN: &str = "unknown";

/// What a tooltip says: each expression, and its value.
pub type Values = Vec<(String, String)>;

/// The values under the pointer, worked out beside the window: reading a
/// step's memory takes as long as there is memory.
#[derive(Default)]
pub struct Hover {
    /// The step and the name last asked about.
    of: Option<(usize, Range<usize>)>,
    job: Option<Background<Values>>,
}
impl Hover {
    pub fn clear(&mut self) {
        self.of = None
    }
    /// The values for the name at `word`; empty until they are in, and when
    /// there is nothing sure to say.
    pub fn values(
        &mut self,
        ctx: &Context,
        session: &Arc<Session>,
        step: usize,
        (lang, src): (Lang, &str),
        word: Range<usize>,
    ) -> &[(String, String)] {
        let of = Some((step, word.clone()));
        if self.of != of {
            // One at a time: a sweep over the code asks for its end alone.
            let busy = |j: &mut Background<Values>| j.poll().is_none() && !j.failed;
            if self.job.as_mut().is_some_and(busy) {
                return &[];
            }
            self.of = of;
            let (ctx, session, src) = (ctx.clone(), session.clone(), src.to_owned());
            self.job = Some(Background::start(move || {
                let found = values(lang, &src, word.start, &session, step);
                ctx.request_repaint();
                found
            }));
        }
        let found = self.job.as_mut().and_then(Background::poll);
        found.map_or(&[], Vec::as_slice)
    }
}

/// Where a frame is at the step on screen.
struct Running {
    /// The 1-based line about to run, or the call it waits for.
    line: usize,
    /// The frame's name.
    frame: String,
    /// The line the innermost frame was on one step before.
    before: Option<usize>,
    /// The last other line it was on, if that was not long ago.
    earlier: Option<usize>,
    /// It is returning: its own objects have been destroyed.
    returning: bool,
}
impl Running {
    fn at(session: &Session, step: usize, depth: usize) -> Option<Self> {
        let row = session.row(step);
        let frame = row.frames.get(depth)?;
        let line = usize::try_from(frame.line).ok()?;
        let top = depth + 1 == row.frames.len();
        let on = |i: usize| {
            let f = session.row(i).frames.get(depth)?;
            (f.frame_id == frame.frame_id).then_some(f.line as usize)
        };
        let mut past = (0..step).rev().take(8).map_while(on).filter(|_| top);
        let before = past.next();
        let earlier = before.into_iter().chain(past).find(|&l| l != line);
        Some(Self {
            line,
            frame: frame.name.to_string(),
            before,
            earlier,
            returning: top && row.event == Event::Return,
        })
    }
}

/// The byte range of the name at `at`, if there is one.
pub fn word(src: &str, at: usize) -> Option<Range<usize>> {
    let part = |c: char| c.is_alphanumeric() || c == '_';
    if !src.get(at..)?.starts_with(part) {
        return None;
    }
    let start = at
        - src[..at]
            .chars()
            .rev()
            .take_while(|&c| part(c))
            .map(char::len_utf8)
            .sum::<usize>();
    let len: usize = src[start..]
        .chars()
        .take_while(|&c| part(c))
        .map(char::len_utf8)
        .sum();
    (!src[start..].starts_with(|c: char| c.is_ascii_digit())).then_some(start..start + len)
}

/// The expressions round byte `at`, innermost first, with their values.
pub fn values(lang: Lang, src: &str, at: usize, session: &Session, step: usize) -> Values {
    let Some(tree) = parser(lang).parse(src, None) else {
        return vec![];
    };
    let root = tree.root_node();
    let source = |depth| Source::at(root, src, Running::at(session, step, depth)?);
    let top = session.row(step).frames.len().checked_sub(1);
    let Some(code) = top.and_then(source) else {
        return vec![];
    };
    let Some(mut node) = root.descendant_for_byte_range(at, at + 1) else {
        return vec![];
    };
    if !matches!(node.kind(), "identifier" | "field_identifier" | "this")
        || function_of(node).map(|n| n.id()) != Some(code.function.id())
    {
        return vec![];
    }
    let memory = session.model_at(step, &mut CellArena::default());
    let scope = Scope {
        code,
        m: Memory::new(session, &memory, &source),
        depth: Cell::new(0),
    };
    // `std::max` is not the `max` declared here.
    if node
        .parent()
        .is_some_and(|p| p.kind() == "qualified_identifier")
    {
        return vec![];
    }
    if node.kind() == "field_identifier" {
        node = match node.parent() {
            Some(p) if p.kind() == "field_expression" => p,
            _ => return vec![],
        }
    }
    let mut out = vec![];
    loop {
        let value = scope.eval(node);
        if let Some(v) = value {
            let text = src[node.byte_range()].split_whitespace();
            let text = text.collect::<Vec<_>>().join(" ");
            let value = scope.m.text(v);
            if value != UNKNOWN {
                out.push((text, value));
            }
        }
        // Through what an index is made of, to what it is the index of.
        let Some(up) = node.parent() else { break };
        if !matches!(
            up.kind(),
            "field_expression"
                | "subscript_expression"
                | "subscript_argument_list"
                | "binary_expression"
                | "parenthesized_expression"
        ) {
            break;
        }
        node = up
    }
    out
}

fn is_function(n: Node) -> bool {
    matches!(n.kind(), "function_definition" | "lambda_expression")
}
fn function_of(mut n: Node) -> Option<Node> {
    while !is_function(n) {
        n = n.parent()?
    }
    Some(n)
}
fn is_class(n: Node) -> bool {
    let kinds = ["class_specifier", "struct_specifier", "union_specifier"];
    kinds.contains(&n.kind()) && n.child_by_field_name("body").is_some()
}
/// Whether the class declares a member variable `name` itself.
fn has_member(class: Node, name: &str, src: &str) -> bool {
    let mut left = class
        .child_by_field_name("body")
        .into_iter()
        .collect::<Vec<_>>();
    while let Some(n) = left.pop() {
        if n.kind() == "field_identifier" && &src[n.byte_range()] == name {
            return true;
        }
        // Not what its functions use, nor another class's members.
        if n.kind() != "function_definition"
            && !(is_class(n) && n.child_by_field_name("name").is_some())
        {
            each(n, &mut |c| left.push(c))
        }
    }
    false
}
fn first_line(n: Node) -> usize {
    n.start_position().row + 1
}
fn last_line(n: Node) -> usize {
    n.end_position().row + 1
}
fn each<'t>(n: Node<'t>, f: &mut impl FnMut(Node<'t>)) {
    let mut cursor = n.walk();
    let children: Vec<_> = n.named_children(&mut cursor).collect();
    children.into_iter().for_each(f)
}

/// The function (or lambda) the running line belongs to. Where a line holds
/// several, the frame's name tells them apart, or there is no answer.
fn running_function<'t>(root: Node<'t>, src: &str, run: &Running) -> Option<Node<'t>> {
    let mut found = vec![];
    let mut left = vec![root];
    while let Some(n) = left.pop() {
        if first_line(n) > run.line || last_line(n) < run.line {
            continue;
        }
        if is_function(n) {
            found.push(n)
        }
        each(n, &mut |c| left.push(c));
    }
    let lambda = run.frame.contains("{lambda");
    found.retain(|n| (n.kind() == "lambda_expression") == lambda);
    if found.len() > 1 && !lambda {
        let of = engine::names::name(&run.frame);
        let of = of.rsplit("::").next();
        found.retain(|n| {
            let mut d = n.child_by_field_name("declarator");
            while let Some(inner) = d.and_then(|d| d.child_by_field_name("declarator")) {
                d = Some(inner)
            }
            let name = d.map_or("", |d| &src[d.byte_range()]);
            name.rsplit("::").next() == of
        });
    }
    match found[..] {
        [one] => Some(one),
        _ => None,
    }
}

/// What a declaration says of one name.
#[derive(Clone, Copy)]
struct Decl<'t> {
    name: Node<'t>,
    /// The whole declaration.
    whole: Node<'t>,
    /// The scope that holds it.
    scope: Node<'t>,
    reference: bool,
    /// How many `*` and `[]` it has.
    pointers: u8,
    arrays: u8,
    binding: bool,
    fixed: bool,
}

/// The names a declarator introduces.
fn declared<'t>(d: Node<'t>, mut as_: Decl<'t>, out: &mut Vec<Decl<'t>>) {
    match d.kind() {
        "identifier" => {
            as_.name = d;
            out.push(as_)
        }
        "structured_binding_declarator" => {
            as_.binding = true;
            each(d, &mut |n| declared(n, as_, out))
        }
        kind => {
            match kind {
                "reference_declarator" => as_.reference = true,
                "pointer_declarator" => as_.pointers += 1,
                "array_declarator" => as_.arrays += 1,
                "init_declarator" | "parenthesized_declarator" | "function_declarator" => {}
                _ => return,
            }
            // A reference holds its declarator without naming the field.
            let inner = d.child_by_field_name("declarator").or_else(|| {
                (0..d.named_child_count())
                    .filter_map(|i| d.named_child(i))
                    .find(|n| n.kind().ends_with("declarator") || n.kind() == "identifier")
            });
            if let Some(n) = inner {
                declared(n, as_, out)
            }
        }
    }
}
fn declaration<'t>(n: Node<'t>, scope: Node<'t>, src: &str, out: &mut Vec<Decl<'t>>) {
    let mut cursor = n.walk();
    let decl = Decl {
        name: n,
        whole: n,
        scope,
        reference: false,
        pointers: 0,
        arrays: 0,
        binding: false,
        fixed: n
            .children(&mut cursor)
            .any(|c| c.kind() == "storage_class_specifier" && &src[c.byte_range()] == "static"),
    };
    let mut cursor = n.walk();
    let declarators: Vec<_> = n
        .children_by_field_name("declarator", &mut cursor)
        .collect();
    for d in declarators {
        declared(d, decl, out)
    }
}
/// The declarations a scope holds itself, not those of the scopes in it.
fn declarations<'t>(scope: Node<'t>, src: &str) -> Vec<Decl<'t>> {
    let mut out = vec![];
    let parameters = |of: Option<Node<'t>>, out: &mut Vec<Decl<'t>>| {
        let mut d = of;
        while let Some(n) = d {
            if let Some(list) = n.child_by_field_name("parameters") {
                each(list, &mut |p| declaration(p, scope, src, out));
                return;
            }
            d = n.child_by_field_name("declarator").or_else(|| {
                let first = n.named_child(0)?;
                first.kind().ends_with("declarator").then_some(first)
            });
        }
    };
    match scope.kind() {
        "compound_statement" | "case_statement" => each(scope, &mut |n| {
            if n.kind() == "declaration" {
                declaration(n, scope, src, &mut out)
            }
        }),
        "for_statement" => {
            if let Some(n) = scope.child_by_field_name("initializer") {
                declaration(n, scope, src, &mut out)
            }
        }
        "for_range_loop" => declaration(scope, scope, src, &mut out),
        "if_statement" | "while_statement" | "switch_statement" => {
            if let Some(c) = scope.child_by_field_name("condition") {
                each(c, &mut |n| match n.kind() {
                    "declaration" => declaration(n, scope, src, &mut out),
                    "init_statement" => each(n, &mut |n| declaration(n, scope, src, &mut out)),
                    _ => {}
                })
            }
        }
        "function_definition" | "lambda_expression" => {
            parameters(scope.child_by_field_name("declarator"), &mut out)
        }
        "catch_clause" => parameters(Some(scope), &mut out),
        _ => {}
    }
    out
}

/// How a lambda holds a name from outside.
enum Capture {
    Copy,
    Reference,
}
fn capture(lambda: Node, name: &str, src: &str) -> Option<Capture> {
    let list = lambda.child_by_field_name("captures")?;
    let text = &src[list.byte_range()];
    let mut all = None;
    for part in text.trim_matches(['[', ']']).split(',').map(str::trim) {
        match part.strip_prefix('&') {
            Some("") => all = Some(Capture::Reference),
            Some(n) if n.trim() == name => return Some(Capture::Reference),
            None if part == "=" => all = Some(Capture::Copy),
            None if part == name => return Some(Capture::Copy),
            _ => {}
        }
    }
    all
}

/// The source as one frame runs it.
struct Source<'t, 'a> {
    src: &'a str,
    run: Running,
    function: Node<'t>,
}
impl<'t, 'a> Source<'t, 'a> {
    fn at(root: Node<'t>, src: &'a str, run: Running) -> Option<Self> {
        let function = running_function(root, src, &run)?;
        Some(Self { src, run, function })
    }
    fn text(&self, n: Node) -> &'a str {
        &self.src[n.byte_range()]
    }
    /// The declaration `name` means at `n`: its scope outwards, and there
    /// the last one before it. Says too whether a lambda is in between.
    fn declared_for(&self, n: Node<'t>, name: &str) -> Option<(Decl<'t>, bool)> {
        let mut captured = false;
        let mut at = n;
        loop {
            let found = declarations(at, self.src)
                .into_iter()
                .rfind(|d| d.name.start_byte() <= n.start_byte() && self.text(d.name) == name);
            if let Some(d) = found {
                return Some((d, captured));
            }
            if at.kind() == "function_definition" {
                return None;
            }
            captured |= at.kind() == "lambda_expression";
            at = at.parent()?
        }
    }
    /// The declaration whose variable the model shows as `name` on the
    /// running line: the innermost block's, run or not. `Err`: in doubt.
    fn live(&self, name: &str) -> Result<Option<Decl<'t>>, ()> {
        let line = self.src.split('\n').nth(self.run.line - 1).ok_or(())?;
        let start = line.as_ptr() as usize - self.src.as_ptr() as usize;
        let mut at = start + line.len() - line.trim_start().len();
        let body = self.function.child_by_field_name("body").ok_or(())?;
        if at < self.function.start_byte() {
            at = body.start_byte()
        }
        let mut n = self
            .function
            .descendant_for_byte_range(at, at + 1)
            .ok_or(())?;
        // Whether a block's last line still holds its variables is the
        // compiler's choice.
        let closing = n.kind() == "}" && n.parent().map(|p| p.id()) != Some(body.id());
        let mut found: Option<Decl> = None;
        loop {
            let here = declarations(n, self.src);
            for d in here.into_iter().filter(|d| self.text(d.name) == name) {
                match found {
                    None => found = Some(d),
                    Some(_) if closing => return Err(()),
                    Some(_) => {}
                }
            }
            if n.id() == self.function.id() {
                return Ok(found);
            }
            n = n.parent().ok_or(())?
        }
    }
    /// Whether the declaration has run, so its variable holds its value.
    fn has_run(&self, d: &Decl) -> bool {
        let line = self.run.line;
        if d.scope.id() == self.function.id() {
            return true;
        }
        let text = self.src.split('\n').nth(line - 1).unwrap_or("");
        if last_line(d.scope) == line && text.trim_start().starts_with('}') {
            // A block's end is reached from anywhere in it, and is where the
            // compiler puts the end of temporaries.
            return self.run.earlier.is_some_and(|l| last_line(d.whole) < l);
        }
        if !matches!(d.scope.kind(), "for_statement" | "for_range_loop") {
            return last_line(d.whole) < line;
        }
        let first = first_line(d.scope);
        let body = d.scope.child_by_field_name("body");
        if body.is_some_and(|b| first_line(b) > first && first_line(b) <= line)
            || body.is_some_and(|b| b.kind() == "compound_statement" && first_line(b) < line)
        {
            return true;
        }
        // On the loop's own line: once round it at least, and no other loop
        // on the line to have come from.
        let alone = {
            let mut up = d.scope.parent();
            loop {
                match up {
                    Some(n) if first_line(n) == first && n.kind().starts_with("for_") => {
                        break false
                    }
                    Some(n) if n.id() != self.function.id() => up = n.parent(),
                    _ => break true,
                }
            }
        };
        alone
            && self
                .run
                .before
                .is_some_and(|b| b >= first && b <= last_line(d.scope))
    }
    /// The objects of the function may be destroyed: it is returning, or on
    /// the line of its last brace.
    fn leaving(&self) -> bool {
        let line = self.src.split('\n').nth(self.run.line - 1);
        self.run.returning
            || last_line(self.function) == self.run.line
                && line.is_some_and(|l| l.trim_start().starts_with('}'))
    }
    /// Whether `name`, which is no local, is the global of that name: no
    /// member of this class or one it could come from, and no other variable
    /// of a namespace, has it too.
    fn is_global(&self, name: &str) -> bool {
        let mut root = self.function;
        let mut within = vec![];
        while let Some(p) = root.parent() {
            if let Some(n) = p.child_by_field_name("name").filter(|_| is_class(p)) {
                within.push(self.text(n))
            }
            root = p
        }
        // `int Sol::run()` says its class itself.
        let mut d = self.function.child_by_field_name("declarator");
        while let Some(n) = d {
            if let Some(scope) = n.child_by_field_name("scope") {
                within.push(self.text(scope))
            }
            d = n
                .child_by_field_name("declarator")
                .or_else(|| {
                    (0..n.named_child_count()).find_map(|i| {
                        n.named_child(i)
                            .filter(|c| c.kind().ends_with("declarator"))
                    })
                })
                .or_else(|| {
                    let name = n.child_by_field_name("name");
                    name.filter(|c| c.kind() == "qualified_identifier")
                });
        }
        let (mut classes, mut variables) = (vec![], 0);
        let mut left = vec![root];
        while let Some(n) = left.pop() {
            if is_class(n) {
                classes.push(n)
            }
            if n.kind() == "declaration" {
                let mut out = vec![];
                declaration(n, root, self.src, &mut out);
                variables += out.iter().filter(|d| self.text(d.name) == name).count()
            }
            if n.kind() != "function_definition" {
                each(n, &mut |c| left.push(c))
            }
        }
        // The classes this one's members can come from.
        let mut i = 0;
        while i < within.len() {
            let of = within[i];
            for c in &classes {
                let named = c.child_by_field_name("name").map(|n| self.text(n));
                if named.is_none_or(|n| n != of) {
                    continue;
                }
                each(*c, &mut |b| {
                    if b.kind() == "base_class_clause" {
                        for w in self
                            .text(b)
                            .split(|c: char| !c.is_alphanumeric() && c != '_')
                        {
                            if !w.is_empty() && !within.contains(&w) {
                                within.push(w)
                            }
                        }
                    }
                });
                if has_member(*c, name, self.src) {
                    return false;
                }
            }
            i += 1
        }
        variables <= 1
    }
    /// Whether the variable the model shows as `name` holds its value.
    fn trusted(&self, name: &str) -> bool {
        name == "this" || matches!(self.live(name), Ok(Some(d)) if self.has_run(&d))
    }
}

struct Scope<'t, 'a> {
    code: Source<'t, 'a>,
    m: Memory<'a>,
    /// How many names deep in each other's declarations.
    depth: Cell<u8>,
}
impl<'t, 'a> Scope<'t, 'a> {
    fn text(&self, n: Node) -> &'a str {
        self.code.text(n)
    }
    fn variable(&self, n: Node<'t>) -> Option<u32> {
        let name = self.text(n);
        let Some((d, captured)) = self.code.declared_for(n, name) else {
            // Not a local: this object's, or a global. A cell of that name
            // in the frame is one the source did not explain.
            if self.m.local(name).is_some() || self.code.live(name).ok()?.is_some() {
                return None;
            }
            if self.code.function.kind() == "function_definition" {
                if let Some(this) = self.m.local("this") {
                    if let Some(c) = self.m.arrow(this, name) {
                        return Some(c);
                    }
                }
            }
            return self.code.is_global(name).then(|| self.m.global(name))?;
        };
        if captured {
            let cell = self.m.local(name)?;
            // By reference, the closure holds where the variable is.
            return match capture(self.code.function, name, self.code.src)? {
                Capture::Copy => Some(cell),
                Capture::Reference if d.pointers > 0 => self.m.pointer_at(cell),
                Capture::Reference => self.referent(cell, &d),
            };
        }
        if self.code.live(name).ok()?.map(|l| l.name.id()) != Some(d.name.id())
            || !self.code.has_run(&d)
        {
            return None;
        }
        if d.fixed {
            return self.m.static_local(name);
        }
        let cell = self.m.local(name)?;
        let object = |i| {
            let c = self.m.cell(i);
            c.container_kind.is_some() || !(c.kind == Kind::Scalar || self.m.is_pointer(c))
        };
        if self.code.leaving() && !d.reference && object(cell) {
            return None;
        }
        if d.binding {
            // A pair's parts are references, a struct's the members.
            let mut all = vec![];
            declared(d.name.parent()?, d, &mut all);
            let pointer = |d: &Decl| {
                let cell = self.m.local(self.text(d.name));
                cell.is_some_and(|i| self.m.is_pointer(self.m.cell(i)))
            };
            return if all.iter().all(pointer) {
                self.m.part_of_pair(cell)
            } else {
                Some(cell)
            };
        }
        if d.reference || self.m.cell(cell).is_reference {
            return self.referent(cell, &d);
        }
        Some(cell)
    }
    /// What a reference declared as `d` refers to.
    fn referent(&self, cell: u32, d: &Decl<'t>) -> Option<u32> {
        if d.pointers > 0 {
            return self.m.pointer_at(cell);
        }
        if let Some(one) = self.m.typed(cell) {
            return Some(one);
        }
        let at = self.m.at_target(cell)?;
        if d.arrays > 0 {
            return only(
                at.into_iter()
                    .filter(|&i| self.m.cell(i).kind == Kind::Array),
            );
        }
        // A row of a table, whose type is not known: a part of what it was
        // bound to.
        let (of, element) = origin(d)?;
        let of = self.eval(of);
        let row = |i: &u32| self.m.cell(*i).type_id == 0;
        let part = |i: &u32| row(i) && of.is_some() && self.m.holder(*i) == of;
        let named = |i: &u32| row(i) && element && self.m.name(*i).starts_with('[');
        only(at.iter().copied().filter(part)).or_else(|| only(at.into_iter().filter(named)))
    }
    fn eval(&self, n: Node<'t>) -> Option<u32> {
        match n.kind() {
            "identifier" => {
                let depth = self.depth.get();
                if depth > 8 {
                    return None;
                }
                self.depth.set(depth + 1);
                let found = self.variable(n);
                self.depth.set(depth);
                found
            }
            "this" if self.code.function.kind() == "function_definition" => self.m.local("this"),
            "parenthesized_expression" => self.eval(n.named_child(0)?),
            "field_expression" => {
                let of = self.eval(n.child_by_field_name("argument")?)?;
                let field = n.child_by_field_name("field")?;
                if field.kind() != "field_identifier" {
                    return None;
                }
                let field = self.text(field);
                let arrow = self.text(n.child_by_field_name("operator")?) == "->";
                if arrow {
                    self.m.arrow(of, field)
                } else {
                    self.m.member(of, field)
                }
            }
            "subscript_expression" => {
                let of = self.eval(n.child_by_field_name("argument")?)?;
                let index = match n.child_by_field_name("indices") {
                    Some(list) if list.named_child_count() == 1 => list.named_child(0)?,
                    Some(_) => return None,
                    None => n.child_by_field_name("index")?,
                };
                let i = self.integer(index)?;
                self.m.element(of, i)
            }
            _ => None,
        }
    }
    fn integer(&self, n: Node<'t>) -> Option<i64> {
        match n.kind() {
            "number_literal" => {
                let text = self.text(n).trim_end_matches(['u', 'U', 'l', 'L']);
                // `010` is eight.
                (text == "0" || !text.starts_with('0')).then(|| text.parse().ok())?
            }
            "char_literal" => code_of(self.text(n)),
            "parenthesized_expression" => self.integer(n.named_child(0)?),
            "binary_expression" => {
                let a = self.integer(n.child_by_field_name("left")?)?;
                let b = self.integer(n.child_by_field_name("right")?)?;
                match self.text(n.child_by_field_name("operator")?) {
                    "+" => a.checked_add(b),
                    "-" => a.checked_sub(b),
                    _ => None,
                }
            }
            _ => {
                let c = self.m.cell(self.eval(n)?);
                let whole = c.kind == Kind::Scalar && !self.m.is_pointer(c);
                let value = self.m.get(c.display_value);
                match c.ty.filter(|_| whole).map(|t| self.m.get(t))? {
                    // Shown as what it looks like, not as its number.
                    ty if ty.contains("char") || ty.contains("int8_t") => code_of(value),
                    _ => value.parse().ok(),
                }
            }
        }
    }
}

/// The number of a character shown as `x`, `'x'` or `120`.
fn code_of(shown: &str) -> Option<i64> {
    let mut chars = shown.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        // An unsigned byte shows as its number, whatever it looks like.
        return c.is_ascii().then_some(c as i64);
    }
    match shown.trim_matches('\'') {
        "\\0" => Some(0),
        "\\t" => Some(9),
        "\\n" => Some(10),
        "\\r" => Some(13),
        one if one.len() == 1 => Some(one.as_bytes()[0] as i64),
        number => number.parse().ok(),
    }
}

/// What an `auto&` was bound to a part of, and whether to an element.
fn origin<'t>(d: &Decl<'t>) -> Option<(Node<'t>, bool)> {
    if d.whole.kind() == "for_range_loop" {
        return Some((d.whole.child_by_field_name("right")?, true));
    }
    let mut n = d.name;
    while n.kind() != "init_declarator" {
        n = n.parent().filter(|p| p.id() != d.whole.id())?
    }
    let value = n.child_by_field_name("value")?;
    let part = matches!(value.kind(), "subscript_expression" | "field_expression");
    let of = value.child_by_field_name("argument").filter(|_| part)?;
    Some((of, value.kind() == "subscript_expression"))
}
fn only<T>(mut i: impl Iterator<Item = T>) -> Option<T> {
    let one = i.next()?;
    i.next().is_none().then_some(one)
}
/// A step's memory, with what its cells do not say: who holds whom.
struct Memory<'a> {
    vm: &'a VisualMemory,
    session: &'a Session,
    /// The source as the frame at a depth runs it.
    source: Box<dyn Fn(usize) -> Option<Source<'a, 'a>> + 'a>,
    /// Every cell shown, holders first, and who holds it.
    cells: Vec<(u32, Option<u32>)>,
}
impl<'a> Memory<'a> {
    fn new(
        session: &'a Session,
        vm: &'a VisualMemory,
        source: impl Fn(usize) -> Option<Source<'a, 'a>> + 'a,
    ) -> Self {
        let mut left: Vec<(u32, Option<u32>)> = vec![];
        let roots = |r: engine::model::CellRange| {
            r.indices()
                .rev()
                .map(|i| (i as u32, None))
                .collect::<Vec<_>>()
        };
        left.extend(roots(vm.heap));
        for f in vm.frames.iter().rev() {
            left.extend(roots(f.cells))
        }
        left.extend(roots(vm.globals));
        let mut cells = Vec::with_capacity(vm.cells.len());
        while let Some((i, by)) = left.pop() {
            cells.push((i, by));
            if let Some(r) = vm.cells.cell(i).children {
                left.extend(r.indices().rev().map(|c| (c as u32, Some(i))))
            }
        }
        Self {
            vm,
            session,
            source: Box::new(source),
            cells,
        }
    }
    fn get(&self, s: engine::model::Str) -> &str {
        self.vm.cells.get(s)
    }
    fn cell(&self, i: u32) -> &Shown {
        self.vm.cells.cell(i)
    }
    fn name(&self, i: u32) -> &str {
        self.get(self.cell(i).name)
    }
    fn named(&self, r: engine::model::CellRange, name: &str) -> Option<u32> {
        only(
            r.indices()
                .map(|i| i as u32)
                .filter(|&i| self.name(i) == name),
        )
    }
    fn local(&self, name: &str) -> Option<u32> {
        self.named(self.vm.frames.last()?.cells, name)
    }
    fn global(&self, name: &str) -> Option<u32> {
        self.named(self.vm.globals, name)
    }
    /// A `static` of a function. The model names it with its address.
    fn static_local(&self, name: &str) -> Option<u32> {
        let own = |i: &u32| {
            let rest = self.name(*i).strip_prefix(name);
            rest.is_some_and(|r| r.starts_with(" (static"))
        };
        let frame = self.vm.frames.last()?.cells;
        let mut all = frame.indices().chain(self.vm.globals.indices());
        only(all.by_ref().map(|i| i as u32).filter(own))
            .or_else(|| self.global(name).filter(|_| all.next().is_none()))
    }
    fn is_pointer(&self, c: &Shown) -> bool {
        c.kind == Kind::Reference || c.ty.is_some_and(|t| self.get(t) == "pointer")
    }
    /// Not an iterator or a smart pointer, which only look like one.
    fn is_plain_pointer(&self, i: u32) -> bool {
        let c = self.cell(i);
        self.is_pointer(c) && c.container_kind.is_none()
    }
    /// The cells where a pointer leads, the outer ones first: a struct
    /// starts where its first member does.
    fn at_target(&self, pointer: u32) -> Option<Vec<u32>> {
        let p = self.cell(pointer);
        if p.kind != Kind::Reference || p.unresolved != Some(false) {
            return None;
        }
        let id = self.get(p.target_id?);
        let mut i = self
            .cells
            .iter()
            .find(|c| self.get(self.cell(c.0).id) == id)?
            .0;
        let address = p.target_address?;
        if self.cell(i).address != Some(address) {
            return None;
        }
        if !self.real(i) {
            return None;
        }
        // The rows of a table have no address of their own.
        let starts = |i: u32| {
            let at = self.cell(i).address;
            at.is_none() || at == Some(address)
        };
        while let Some(by) = self.holder(i) {
            let c = self.cell(by);
            if c.kind != Kind::Array || !starts(by) || c.children.map(|r| r.start) != Some(i) {
                break;
            }
            i = by
        }
        let mut out = vec![i];
        while let Some(first) = self.cell(i).children.filter(|r| r.len > 0) {
            let row = self.cell(i).kind == Kind::Array;
            i = first.start;
            if !starts(i) || self.cell(i).address.is_none() && !row {
                break;
            }
            out.push(i)
        }
        Some(out)
    }
    fn holder(&self, i: u32) -> Option<u32> {
        self.cells.iter().find(|c| c.0 == i)?.1
    }
    /// Not part of a variable whose declaration has not run, whose bytes can
    /// look like anything, another's memory included.
    fn real(&self, mut i: u32) -> bool {
        while let Some(by) = self.holder(i) {
            i = by
        }
        let held = |r: engine::model::CellRange| r.indices().contains(&(i as usize));
        let Some(depth) = self.vm.frames.iter().position(|f| held(f.cells)) else {
            return true;
        };
        let name = self.name(i);
        // A structured binding's own object goes by its parts' names.
        let name = name
            .trim_start_matches('[')
            .split([',', ']'])
            .next()
            .unwrap_or(name);
        name.starts_with('<') || (self.source)(depth).is_some_and(|s| s.trusted(name))
    }
    /// What a pointer or a reference leads to, by its own type: what is there
    /// can start with other things, or be read as something it is not.
    fn typed(&self, pointer: u32) -> Option<u32> {
        let at = self.at_target(pointer)?;
        let is = |i: &u32| {
            self.session
                .points_to(self.cell(pointer), self.vm.cells.cell(*i))
        };
        only(at.into_iter().filter(is))
    }
    fn pointer_at(&self, reference: u32) -> Option<u32> {
        let at = self.at_target(reference)?;
        only(at.into_iter().filter(|&i| self.is_pointer(self.cell(i))))
    }
    /// What a structured binding names, when it is part of a pair.
    fn part_of_pair(&self, binding: u32) -> Option<u32> {
        let at = self.at_target(binding)?;
        only(at.into_iter().filter(|i| {
            self.holder(*i)
                .is_some_and(|by| self.kind_is(by, &["pair", "tuple"]))
        }))
    }
    fn kind_is(&self, i: u32, kinds: &[&str]) -> bool {
        let kind = self.cell(i).container_kind;
        kind.is_some_and(|k| kinds.contains(&self.get(k)))
    }
    /// `of.name`, in a base class if need be.
    fn member(&self, of: u32, name: &str) -> Option<u32> {
        let c = self.cell(of);
        if c.kind != Kind::Struct && !self.kind_is(of, &["pair"]) {
            return None;
        }
        let children = c.children?;
        self.named(children, name).or_else(|| {
            let bases = children.indices().map(|i| i as u32);
            let bases = bases.filter(|&i| self.name(i).starts_with("<anon_field>"));
            only(bases.filter_map(|i| self.member(i, name)))
        })
    }
    fn arrow(&self, pointer: u32, name: &str) -> Option<u32> {
        let at = self.at_target(pointer)?;
        // An object and the base it starts with have the same member.
        let mut found: Vec<_> = at.iter().filter_map(|&i| self.member(i, name)).collect();
        found.dedup();
        only(found.into_iter())
    }
    fn element(&self, of: u32, i: i64) -> Option<u32> {
        let c = self.cell(of);
        let inside = |of: u32, i: i64| {
            let children = self.cell(of).children?;
            self.named(children, &format!("[{i}]"))
        };
        if c.kind == Kind::Array || self.kind_is(of, &["vector", "array", "deque", "string"]) {
            return inside(of, i);
        }
        if !self.is_plain_pointer(of) {
            return None;
        }
        let one = self.typed(of)?;
        let by = self.holder(one);
        let row = by.filter(|&by| {
            self.cell(by).kind == Kind::Array || self.kind_is(by, &["vector", "array", "string"])
        });
        match row {
            Some(row) => {
                let first: i64 = self
                    .name(one)
                    .strip_prefix('[')?
                    .strip_suffix(']')?
                    .parse()
                    .ok()?;
                inside(row, first.checked_add(i)?)
            }
            None => (i == 0).then_some(one),
        }
    }

    fn text(&self, i: u32) -> String {
        cut(&self.show(i, 0), 120)
    }
    /// `name: value` for each member, a base class's among them.
    fn members(&self, of: u32, depth: u32, out: &mut Vec<String>) {
        let c = self.cell(of);
        for i in c.children.into_iter().flat_map(|r| r.indices()) {
            let i = i as u32;
            let name = self.name(i);
            if name.starts_with("<anon_field>") && self.cell(i).kind == Kind::Struct {
                self.members(i, depth, out);
                continue;
            }
            // What a lambda captured, under its own name.
            let lambda = c.ty.is_some_and(|t| self.get(t) == "<anonymous>");
            let own = name.strip_prefix("__").filter(|_| lambda);
            let value = self.show(i, depth + 1);
            out.push(format!("{}: {value}", own.unwrap_or(name)))
        }
    }
    /// A cell in a few words, what it holds down to `depth` 2.
    fn show(&self, i: u32, depth: u32) -> String {
        let c = self.cell(i);
        let value = self.get(c.display_value);
        if value == "<DESTROYED>" {
            return "destroyed".into();
        }
        if value.starts_with("<UN") {
            return "not set yet".into();
        }
        // Its length is not known.
        if c.kind == Kind::Array && c.children.is_none_or(|r| r.len == 0) {
            return UNKNOWN.into();
        }
        if self.is_pointer(c) {
            let address = value.rsplit("-> ").next().unwrap_or(value);
            if address == "0x0" {
                return "null".into();
            }
            return match self.typed(i) {
                Some(to) if depth == 0 => format!("{address} \u{2192} {}", self.show(to, 1)),
                _ => address.into(),
            };
        }
        let children = || {
            c.children
                .into_iter()
                .flat_map(|r| r.indices())
                .map(|i| i as u32)
        };
        let list = matches!(c.kind, Kind::Array)
            || self.kind_is(
                i,
                &[
                    "vector",
                    "array",
                    "deque",
                    "list",
                    "set",
                    "map",
                    "multiset",
                    "multimap",
                    "unordered_set",
                    "unordered_map",
                ],
            );
        if (list || c.kind == Kind::Struct) && depth > 1 {
            return if list { "[\u{2026}]" } else { "{\u{2026}}" }.into();
        }
        let lost = |i: u32| self.get(self.cell(i).display_value) == "?";
        if value.ends_with("\u{b7} ?") || children().any(lost) {
            return UNKNOWN.into();
        }
        if list {
            let shown: Vec<_> = children()
                .take(12)
                .map(|k| self.show(k, depth + 1))
                .collect();
            let all = c.length.map_or(children().count(), |n| n as usize);
            let more = if all > shown.len() {
                format!(", \u{2026} {} in all", all)
            } else {
                String::new()
            };
            return format!("[{}{more}]", shown.join(", "));
        }
        if c.kind == Kind::Struct {
            if let Some(at) = only(children()).filter(|&k| self.name(k).starts_with("_M_")) {
                return match self.typed(at) {
                    Some(to) if self.name(at) == "_M_current" && depth == 0 => {
                        format!("iterator \u{2192} {}", self.show(to, 1))
                    }
                    _ => "iterator".into(),
                };
            }
            let mut shown = vec![];
            self.members(i, depth, &mut shown);
            return format!("{{{}}}", shown.join(", "));
        }
        // A string's characters come without their quotes.
        let bare = c.ty.is_some_and(|t| self.get(t) == "char") && value.chars().count() == 1;
        if bare {
            return format!("'{value}'");
        }
        value
            .replace("-> ", "")
            .replace("<UNINITIALIZED>", "not set yet")
    }
}

fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}\u{2026}", &text[..at]),
        None => text.into(),
    }
}
