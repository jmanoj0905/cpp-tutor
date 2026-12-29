//! The editor: Tree-sitter syntax colours mapped to the site's
//! `cppHighlight` classes, and the CodeMirror behaviour of `crate::edit`
//! wired to egui's text widget (which keeps plain caret movement, mouse
//! selection, the clipboard and forward deletion).
use crate::{
    edit::{self, Folds, Key as EK, Kind, Model, Sel},
    keymap::{held, MAC},
    scene::{FontSpec, NodeStyle, SceneRecorder},
    theme::{dotted, Theme},
};
use eframe::egui::{text::CCursor, text_selection::CCursorRange, *};
use layout::code as geo;
use runner::Lang;
use std::{ops::Range, sync::Arc};
use tree_sitter::{Node, Parser};

pub fn parser(lang: Lang) -> Parser {
    let mut parser = Parser::new();
    parser
        .set_language(&match lang {
            Lang::Cpp => tree_sitter_cpp::LANGUAGE.into(),
            Lang::C => tree_sitter_c::LANGUAGE.into(),
        })
        .unwrap();
    parser
}

/// The classes `cppHighlight` styles (`legacy-web:frontend/src/CodePanel.tsx`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    /// `t.keyword` and its sub-tags (control, operator, definition,
    /// modifier, `this`): purple, bold.
    Keyword,
    /// `t.typeName`, `t.className`, `t.namespace`.
    Type,
    /// `t.number`, `t.bool`, `t.null`.
    Number,
    /// `t.string`, `t.special(t.string)`, `t.character`.
    String,
    /// `t.comment`: `--ink-soft`, italic.
    Comment,
    /// `t.meta` (preprocessor directives and their arguments): `--ink-soft`.
    Meta,
}
impl Token {
    /// Colour, CSS weight and italic.
    pub fn style(self) -> (Color32, u16, bool) {
        match self {
            Token::Keyword => (Theme::keyword(), 700, false),
            Token::Type => (Theme::type_name(), 400, false),
            Token::Number => (Theme::number(), 400, false),
            Token::String => (Theme::string(), 400, false),
            Token::Comment => (Theme::ink_soft(), 400, true),
            Token::Meta => (Theme::ink_soft(), 400, false),
        }
    }
    /// The class the site probe recorded (`kB` is bold keyword).
    pub fn class(self) -> &'static str {
        match self {
            Token::Keyword => "kB",
            Token::Type => "t",
            Token::Number => "n",
            Token::String => "s",
            Token::Comment => "c",
            Token::Meta => "m",
        }
    }
}

/// The anonymous Tree-sitter tokens `lang-cpp` tags as keywords
/// (`definitionKeyword`, `modifier`, `controlKeyword`, `operatorKeyword`).
/// Not `alignof` or the casts, which it leaves plain.
const KEYWORDS: &[&str] = &[
    "typedef",
    "struct",
    "union",
    "enum",
    "class",
    "typename",
    "decltype",
    "auto",
    "template",
    "operator",
    "friend",
    "noexcept",
    "namespace",
    "using",
    "requires",
    "concept",
    "import",
    "export",
    "module",
    "extern",
    "static",
    "register",
    "thread_local",
    "inline",
    "const",
    "volatile",
    "restrict",
    "_Atomic",
    "mutable",
    "constexpr",
    "constinit",
    "consteval",
    "virtual",
    "explicit",
    "final",
    "override",
    "public",
    "private",
    "protected",
    "if",
    "else",
    "switch",
    "for",
    "while",
    "do",
    "case",
    "default",
    "return",
    "break",
    "continue",
    "goto",
    "throw",
    "try",
    "catch",
    "co_return",
    "co_yield",
    "co_await",
    "new",
    "sizeof",
    "delete",
    "static_assert",
    "this",
];

fn paint(n: Node<'_>, src: &[u8], out: &mut [Option<Token>], depth: u32) {
    if depth > 160 || n.is_missing() {
        return;
    }
    let mut fill = |t: Option<Token>| {
        let (a, b) = (n.start_byte().min(out.len()), n.end_byte().min(out.len()));
        out[a..b].fill(t);
    };
    match n.kind() {
        "comment" => return fill(Some(Token::Comment)),
        // Escapes are tagged `t.escape`, which the style leaves plain.
        "string_literal" | "char_literal" => {
            fill(Some(Token::String));
            let mut c = n.walk();
            for child in n.children(&mut c) {
                if child.kind() == "escape_sequence" {
                    let (a, b) = (child.start_byte(), child.end_byte().min(out.len()));
                    out[a..b].fill(None);
                }
            }
            return;
        }
        "raw_string_literal" | "system_lib_string" => return fill(Some(Token::String)),
        // Lezer's `Number` has no sign: `-1` is an operator and a number.
        "number_literal" => {
            let (a, b) = (n.start_byte().min(out.len()), n.end_byte().min(out.len()));
            out[a..b].fill(Some(Token::Number));
            if b > a && matches!(src.get(a), Some(b'-' | b'+')) {
                out[a] = None;
            }
            return;
        }
        "true" | "false" | "null" | "nullptr" => return fill(Some(Token::Number)),
        // `vector<bool> seen(n, false);` in a function body: Tree-sitter
        // reads a declaration of a function taking types `n` and `false`;
        // Lezer, and the compiler, read a variable and its arguments.
        "parameter_list" if vexing(n, src) => return arguments(n, src, out, depth),
        "primitive_type" | "type_identifier" | "sized_type_specifier" => {
            return fill(Some(Token::Type))
        }
        // `std::` names a namespace; `namespace ns` and `using namespace
        // std` declare or use one, which `lang-cpp` leaves plain.
        "namespace_identifier" => {
            if n.parent()
                .is_some_and(|p| p.kind() == "qualified_identifier")
            {
                fill(Some(Token::Type))
            }
            return;
        }
        "this" | "auto" | "access_specifier" | "virtual_specifier" => {
            return fill(Some(Token::Keyword))
        }
        "preproc_arg" | "preproc_directive" => return fill(Some(Token::Meta)),
        k if !n.is_named() && k.starts_with('#') => return fill(Some(Token::Meta)),
        k if !n.is_named() && KEYWORDS.contains(&k) => return fill(Some(Token::Keyword)),
        _ => {}
    }
    let mut c = n.walk();
    for child in n.children(&mut c) {
        paint(child, src, out, depth + 1);
    }
}

/// Whether a parameter list is the most vexing parse: a function
/// declarator declared inside a block, whose parameters have no names.
fn vexing(list: Node<'_>, src: &[u8]) -> bool {
    let Some(decl) = list.parent().filter(|p| p.kind() == "function_declarator") else {
        return false;
    };
    let mut up = decl.parent();
    while let Some(p) = up {
        match p.kind() {
            "init_declarator" | "pointer_declarator" | "reference_declarator" => up = p.parent(),
            "declaration" => break,
            _ => return false,
        }
    }
    let Some(local) = up.and_then(|d| d.parent()) else {
        return false;
    };
    if local.kind() != "compound_statement" {
        return false;
    }
    // Only when an argument cannot be a type (`false`, a call like
    // `vector<bool>(n)`): with names alone (`graph(n)`) Lezer reads the
    // same declaration Tree-sitter does.
    let mut c = list.walk();
    let params: Vec<Node> = list.named_children(&mut c).collect();
    let unnamed = |p: &Node| {
        p.kind() == "parameter_declaration"
            && p.child_by_field_name("declarator")
                .is_none_or(|d| d.kind() == "abstract_function_declarator")
    };
    let value = |p: &Node| {
        let ty = p
            .child_by_field_name("type")
            .map(|t| &src[t.start_byte()..t.end_byte()]);
        matches!(ty, Some(b"true" | b"false")) || p.child_by_field_name("declarator").is_some()
    };
    !params.is_empty() && params.iter().all(unnamed) && params.iter().any(value)
}
/// A vexing parameter list painted as the call arguments it is: names
/// plain, `true`/`false` numbers, a template's name plain and its
/// arguments as types.
fn arguments(list: Node<'_>, src: &[u8], out: &mut [Option<Token>], depth: u32) {
    fn walk(n: Node<'_>, src: &[u8], out: &mut [Option<Token>], depth: u32) {
        let (a, b) = (n.start_byte().min(out.len()), n.end_byte().min(out.len()));
        match n.kind() {
            "type_identifier" | "namespace_identifier" => {
                let word = &src[a..b];
                let t = (word == b"true" || word == b"false").then_some(Token::Number);
                out[a..b].fill(t);
            }
            "template_type" => {
                if let Some(name) = n.child_by_field_name("name") {
                    walk(name, src, out, depth + 1);
                }
                if let Some(args) = n.child_by_field_name("arguments") {
                    paint(args, src, out, depth + 1);
                }
            }
            _ => {
                let mut c = n.walk();
                for child in n.children(&mut c) {
                    walk(child, src, out, depth + 1);
                }
            }
        }
    }
    walk(list, src, out, depth)
}

/// The styled runs of `src`, in order (plain text is left out).
pub fn spans(lang: Lang, src: &str) -> Vec<(Range<usize>, Token)> {
    spans_with(&mut parser(lang), src)
}
fn spans_with(parser: &mut Parser, src: &str) -> Vec<(Range<usize>, Token)> {
    let mut bytes = vec![None; src.len()];
    if let Some(tree) = parser.parse(src, None) {
        paint(tree.root_node(), src.as_bytes(), &mut bytes, 0);
    }
    let mut out: Vec<(Range<usize>, Token)> = vec![];
    for (i, t) in bytes.into_iter().enumerate() {
        let Some(t) = t else { continue };
        match out.last_mut() {
            Some((r, last)) if r.end == i && *last == t => r.end = i + 1,
            _ => out.push((i..i + 1, t)),
        }
    }
    // Whole characters only.
    out.retain_mut(|(r, _)| {
        while r.start < r.end && !src.is_char_boundary(r.start) {
            r.start += 1;
        }
        while r.end < src.len() && !src.is_char_boundary(r.end) {
            r.end += 1;
        }
        r.start < r.end
    });
    out
}

/// `.cm-foldPlaceholder`: `margin: 0 2px`, `padding: 0 4px` and the 1px
/// border on each side of the `…`.
const PLACEHOLDER_SIDE: f32 = 2. + 4. + 1.;

fn format(size: f32, token: Option<Token>) -> TextFormat {
    let (color, weight, italics) = token.map_or((Theme::ink(), 400, false), Token::style);
    TextFormat {
        font_id: crate::theme::font(size, weight),
        color,
        italics,
        line_height: Some(line_height(size)),
        ..Default::default()
    }
}

/// The text as drawn: highlighted source with each fold's range replaced
/// by its placeholder.
fn job(spans: &[(Range<usize>, Token)], src: &str, folds: &Folds, size: f32) -> text::LayoutJob {
    let mut job = text::LayoutJob::default();
    let mut lead = 0.;
    let emit = |job: &mut text::LayoutJob, text: &str, t: Option<Token>, lead: &mut f32| {
        if !text.is_empty() {
            job.append(text, std::mem::take(lead), format(size, t));
        }
    };
    // The visible source segments, a placeholder between each two.
    let mut segments: Vec<(usize, usize)> = vec![];
    let mut at = 0;
    for (f, t) in folds.shown() {
        segments.push((at, f));
        at = t;
    }
    segments.push((at, src.len()));
    let mut si = 0;
    for (k, &(a, b)) in segments.iter().enumerate() {
        let mut cur = a;
        while si < spans.len() && spans[si].0.end <= a {
            si += 1;
        }
        let mut j = si;
        while j < spans.len() && spans[j].0.start < b {
            let (r, t) = &spans[j];
            let (s, e) = (r.start.max(a), r.end.min(b));
            if cur < s {
                emit(&mut job, &src[cur..s], None, &mut lead);
            }
            emit(&mut job, &src[s..e], Some(*t), &mut lead);
            cur = e;
            j += 1;
        }
        if cur < b {
            emit(&mut job, &src[cur..b], None, &mut lead);
        }
        if k + 1 < segments.len() {
            let mut f = format(size, None);
            f.color = Theme::ink_soft();
            job.append(&edit::PLACEHOLDER.to_string(), PLACEHOLDER_SIDE, f);
            lead = PLACEHOLDER_SIDE;
        }
    }
    if job.text.is_empty() {
        job.append("", 0., format(size, None));
    }
    job
}

/// Puts each row on its line. egui makes a row whole pixels high, so a
/// hundred lines down the text would be a third of a line above its number,
/// its tint and what a click there hits.
fn on_lines(ui: &Ui, mut galley: Arc<Galley>, size: f32) -> Arc<Galley> {
    let pixels = ui.ctx().pixels_per_point();
    let g = Arc::make_mut(&mut galley);
    for (i, row) in g.rows.iter_mut().enumerate() {
        row.pos.y = (i as f32 * line_height(size) * pixels).round() / pixels;
    }
    if let Some(last) = g.rows.last() {
        let grown = last.max_y() - g.rect.bottom();
        g.rect.max.y += grown;
        g.mesh_bounds.max.y += grown;
    }
    galley
}

/// A job for the given text with its colours (no folds).
pub fn layout(parser: &mut Parser, text: &str, size: f32) -> text::LayoutJob {
    job(&spans_with(parser, text), text, &Folds::default(), size)
}

#[test]
fn cpp_preserves_text_and_colors() {
    let mut p = parser(Lang::Cpp);
    let s = "#include <vector>\nint main() { auto café = true; return 42; } // 日本語";
    let job = layout(&mut p, s, 14.);
    assert_eq!(job.text, s);
    for t in ["#include", "int", "auto", "true", "return", "42", "//"] {
        let i = s.find(t).unwrap();
        assert!(
            job.sections
                .iter()
                .any(|sect| sect.byte_range.contains(&i) && sect.format.color != Theme::ink()),
            "{t}"
        );
    }
    assert_eq!(layout(&mut p, "std::vector<λ", 14.).text, "std::vector<λ");
}
/// CodeMirror's line box: 1.4 em on Chrome's 1/64 px grid.
pub fn line_height(size: f32) -> f32 {
    layout::code::line_h(size)
}

/// The browser's find bar (Cmd-F): the site enables no CodeMirror search,
/// so this is what finding in it looks like.
#[derive(Default)]
pub struct Find {
    pub open: bool,
    pub query: String,
    /// The current match (orange; the others yellow).
    pub active: usize,
    /// Focus the query field on the next frame.
    pub focus: bool,
    /// Scroll the current match into view on the next frame.
    pub reveal: bool,
}
pub const FIND_ID: &str = "find";

struct Cache {
    /// Language, text size, pixels per point, folds, and whether dark.
    key: (Lang, u32, u32, Folds, bool),
    src: String,
    display: String,
    galley: Arc<Galley>,
    /// egui's own galley of a letter, a new one when it made its picture of
    /// the glyphs anew: `galley` then points at the wrong places in it.
    glyphs: Arc<Galley>,
}
/// See [`Cache::glyphs`]. Asked for every frame, or egui forgets it.
fn glyphs(ui: &Ui) -> Arc<Galley> {
    let font = FontSpec::mono(12.).id();
    ui.painter()
        .layout_no_wrap("m".into(), font, Color32::PLACEHOLDER)
}

/// The editor's state across frames: the highlighted galley, the
/// CodeMirror model (selection, history, completion, folds) and find.
#[derive(Default)]
pub struct Editor {
    cached: Option<Cache>,
    pub model: Model,
    pub find: Find,
    /// The source as the editor last saw it (a change elsewhere, a file
    /// opened, is one undo step).
    seen: Option<String>,
    /// The completion list's scroll offset.
    list_scroll: f32,
    /// The step the code was last scrolled to.
    pub followed: Option<usize>,
}

/// What a keyboard event means to the editor.
enum Act {
    Text(String),
    Key(EK),
    /// Cmd-Y: not redo on macOS (elsewhere Ctrl-Y is); swallowed so the text widget's own
    /// history never runs.
    Nothing,
}

impl Editor {
    /// The code as last drawn.
    pub fn galley_shown(&self) -> Option<&Arc<Galley>> {
        self.cached.as_ref().map(|c| &c.galley)
    }
    /// The source as drawn (with fold placeholders), highlighted.
    pub fn galley(&mut self, ui: &Ui, lang: Lang, src: &str, size: f32) -> Arc<Galley> {
        let ppp = ui.ctx().pixels_per_point();
        let key = (
            lang,
            size.to_bits(),
            ppp.to_bits(),
            self.model.folds.clone(),
            crate::theme::is_dark(),
        );
        let glyphs = glyphs(ui);
        if let Some(c) = &self.cached {
            if c.key == key && c.src == src && Arc::ptr_eq(&c.glyphs, &glyphs) {
                return c.galley.clone();
            }
        }
        let j = job(
            &spans_with(&mut parser(lang), src),
            src,
            &self.model.folds,
            size,
        );
        let display = j.text.clone();
        let galley = on_lines(ui, ui.painter().layout_job(j), size);
        self.cached = Some(Cache {
            key,
            src: src.to_string(),
            display,
            galley: galley.clone(),
            glyphs,
        });
        galley
    }
    /// The text widget's layouter: the cached galley while the text is
    /// the display text, else (a frame where the widget itself edited)
    /// the text highlighted as it is.
    fn layout_for(&self, ui: &Ui, lang: Lang, text: &str, size: f32) -> Arc<Galley> {
        if let Some(c) = &self.cached {
            if c.display == text
                && (c.key.0, c.key.1, c.key.4) == (lang, size.to_bits(), crate::theme::is_dark())
            {
                return c.galley.clone();
            }
        }
        let j = job(
            &spans_with(&mut parser(lang), text),
            text,
            &Folds::default(),
            size,
        );
        on_lines(ui, ui.painter().layout_job(j), size)
    }

    fn sel_to_display(&self, src: &str, sel: Sel) -> CCursorRange {
        let f = &self.model.folds;
        CCursorRange::two(
            CCursor::new(f.to_display(src, sel.anchor.min(src.len()))),
            CCursor::new(f.to_display(src, sel.head.min(src.len()))),
        )
    }
    fn sel_to_source(&self, src: &str, r: CCursorRange) -> Sel {
        let f = &self.model.folds;
        Sel {
            anchor: f.to_source(src, r.secondary.index),
            head: f.to_source(src, r.primary.index),
        }
    }

    /// The editor while editing: keys through the model, then egui's
    /// text widget over the display text. Returns whether the source
    /// changed, and the widget's output for the decorations.
    #[allow(clippy::too_many_arguments)]
    pub fn edit(
        &mut self,
        ui: &mut Ui,
        src: &mut String,
        lang: Lang,
        rect: Rect,
        px: f32,
        id: Id,
        keys: bool,
    ) -> (bool, text_edit::TextEditOutput) {
        let now = ui.input(|i| i.time);
        let mut changed = false;
        // A change from outside the editor (a file opened): one step.
        if self.seen.as_deref().is_some_and(|s| s != src.as_str()) {
            let before = self.seen.take().unwrap();
            let end = Sel::cursor(self.model.sel.head.min(src.len()));
            let end = Sel::cursor(
                (0..=end.head)
                    .rev()
                    .find(|&i| src.is_char_boundary(i))
                    .unwrap_or(0),
            );
            self.model.folds = Folds::default();
            self.model.external(&before, src, end, Kind::Other, now);
        }
        let clamp = |p: usize| {
            (0..=p.min(src.len()))
                .rev()
                .find(|&i| src.is_char_boundary(i))
                .unwrap_or(0)
        };
        self.model.sel = Sel {
            anchor: clamp(self.model.sel.anchor),
            head: clamp(self.model.sel.head),
        };
        let focused = ui.memory(|m| m.has_focus(id));
        let mut widget_kind = Kind::Other;
        if focused && keys {
            let acts = ui.input_mut(|i| {
                let mut acts = vec![];
                i.events.retain(|e| match self.act(e) {
                    Some(a) => {
                        acts.push(a);
                        false
                    }
                    None => {
                        match e {
                            Event::Key {
                                key: Key::Delete | Key::Backspace,
                                pressed: true,
                                ..
                            } => widget_kind = Kind::Delete,
                            Event::Key { .. } | Event::Copy | Event::PointerMoved(_) => {}
                            _ => {}
                        }
                        true
                    }
                });
                acts
            });
            for a in acts {
                match a {
                    Act::Text(t) => changed |= self.model.text(src, &t, now),
                    Act::Key(k) => {
                        let out = self.model.key(src, k, now);
                        changed |= out.changed;
                        if !out.handled {
                            // Movement the list did not take: the widget's.
                            let key = match k {
                                EK::Up => Key::ArrowUp,
                                EK::Down => Key::ArrowDown,
                                EK::PageUp => Key::PageUp,
                                _ => Key::PageDown,
                            };
                            ui.input_mut(|i| {
                                i.events.push(Event::Key {
                                    key,
                                    physical_key: None,
                                    pressed: true,
                                    repeat: false,
                                    modifiers: Modifiers::NONE,
                                })
                            });
                        }
                    }
                    Act::Nothing => {}
                }
            }
        }
        // The widget starts from the model's selection.
        let mut state = text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
        let want = self.sel_to_display(src, self.model.sel);
        let ends = |r: CCursorRange| (r.secondary.index, r.primary.index);
        if state.cursor.char_range().map(ends) != Some(ends(want)) {
            state.cursor.set_char_range(Some(want));
            state.store(ui.ctx(), id);
        }
        let mut display = self.model.folds.display(src);
        let before_display = display.clone();
        let size = rect.size();
        let out = {
            let this = &*self;
            let mut layouter =
                |ui: &Ui, t: &dyn TextBuffer, _: f32| this.layout_for(ui, lang, t.as_str(), px);
            ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                TextEdit::multiline(&mut display)
                    .id(id)
                    .code_editor()
                    .font(FontId::monospace(px))
                    .frame(false)
                    .margin(Margin::ZERO)
                    // CodeMirror starts with the cursor at the top.
                    .cursor_at_end(false)
                    .desired_width(f32::INFINITY)
                    .min_size(size)
                    .layouter(&mut layouter)
                    .show(ui)
            })
            .inner
        };
        if out.response.has_focus() {
            // Tab and Esc are the editor's: the focus stays (the widget
            // only offers to keep it through Tab).
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    EventFilter {
                        tab: true,
                        escape: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                    },
                )
            });
        }
        if display != before_display {
            // The widget edited (paste, cut, forward delete): map the
            // display change back to the source.
            let (df, dto, dnew) = edit::diff(&before_display, &display);
            let folds = &self.model.folds;
            let from = folds.to_source(src, before_display[..df].chars().count());
            let to = folds.to_source(src, before_display[..dto].chars().count());
            let before = src.clone();
            src.replace_range(from..to, &display[df..dnew]);
            let end = from + (dnew - df);
            self.model
                .external(&before, src, Sel::cursor(end), widget_kind, now);
            if let Some(r) = out.cursor_range {
                let sel = self.sel_to_source(src, r);
                self.model.sel = sel;
            }
            changed = true;
        } else if let Some(r) = out.cursor_range {
            let sel = self.sel_to_source(src, r);
            self.model.select(sel);
        }
        if let Some(at) = self.model.poll(src, now) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64((at - now).max(0.)));
        }
        self.seen = Some(src.clone());
        (changed, out)
    }

    /// The editor's meaning for an input event, if it takes it.
    fn act(&self, e: &Event) -> Option<Act> {
        match e {
            Event::Text(t) => Some(Act::Text(t.clone())),
            Event::Key {
                key,
                pressed: true,
                modifiers: m,
                ..
            } => {
                let (cmd, ctrl) = held(m, MAC);
                let plain = !cmd && !ctrl && !m.alt;
                // What a Mac has on Ctrl because ⌘ means something else.
                let mac_ctrl = if MAC { ctrl && !cmd } else { cmd };
                let k = match key {
                    Key::Enter if plain => EK::Enter,
                    Key::Tab if plain && !m.shift => EK::Tab,
                    Key::Tab if plain => EK::ShiftTab,
                    Key::Backspace if plain && !m.shift => EK::Backspace,
                    Key::Escape if plain && !m.shift => EK::Escape,
                    Key::ArrowUp if plain && !m.shift && self.list_open() => EK::Up,
                    Key::ArrowDown if plain && !m.shift && self.list_open() => EK::Down,
                    Key::PageUp if plain && !m.shift && self.list_open() => EK::PageUp,
                    Key::PageDown if plain && !m.shift && self.list_open() => EK::PageDown,
                    Key::Space if mac_ctrl && !m.alt => EK::StartCompletion,
                    Key::Slash if cmd && !m.shift && !m.alt => EK::ToggleComment,
                    Key::ArrowUp if m.alt && !cmd && !ctrl => {
                        if m.shift {
                            EK::CopyLineUp
                        } else {
                            EK::MoveLineUp
                        }
                    }
                    Key::ArrowDown if m.alt && !cmd && !ctrl => {
                        if m.shift {
                            EK::CopyLineDown
                        } else {
                            EK::MoveLineDown
                        }
                    }
                    Key::K if cmd && m.shift && !m.alt => EK::DeleteLine,
                    Key::CloseBracket if cmd && !m.shift && !m.alt => EK::IndentMore,
                    Key::OpenBracket if cmd && !m.shift && !m.alt => EK::IndentLess,
                    Key::L if mac_ctrl && !m.alt && !m.shift => EK::SelectLine,
                    Key::Backslash if cmd && m.shift && !m.alt => EK::MatchingBracket,
                    Key::Home if !cmd && !m.alt => EK::Home { extend: m.shift },
                    // Elsewhere Ctrl goes by words, which the text widget does.
                    Key::ArrowLeft if MAC && cmd && !m.alt && !ctrl => EK::Home { extend: m.shift },
                    Key::Z if cmd && !m.alt => {
                        if m.shift {
                            EK::Redo
                        } else {
                            EK::Undo
                        }
                    }
                    Key::Y if cmd && !m.alt && !MAC => EK::Redo,
                    Key::Y if cmd && !m.alt => return Some(Act::Nothing),
                    _ => return None,
                };
                Some(Act::Key(k))
            }
            _ => None,
        }
    }
    fn list_open(&self) -> bool {
        self.model.completion.is_some()
    }

    /// The completion tooltip (`.cm-tooltip-autocomplete`) under the typed
    /// word: options in 12px rows, the selected one ink on white, the
    /// matched letters underlined. A click accepts an option.
    #[allow(clippy::too_many_arguments)]
    pub fn completion_list(
        &mut self,
        ui: &Ui,
        src: &mut String,
        galley: &Galley,
        galley_pos: Pos2,
        px: f32,
        rec: &mut SceneRecorder,
    ) -> bool {
        let Some(c) = self.model.completion.clone() else {
            self.list_scroll = 0.;
            return false;
        };
        let now = ui.input(|i| i.time);
        let at = self.model.folds.to_display(src, c.from);
        let caret = galley
            .pos_from_cursor(CCursor::new(at))
            .translate(galley_pos.to_vec2());
        let font = FontSpec::mono(12.);
        let (w0, w1) = c.window();
        let label_w = |s: &str| s.chars().count() as f32 * 0.6 * font.size;
        let content = (w0..w1)
            .map(|i| label_w(&c.options[i].label) + 6.)
            .fold(geo::COMPLETE_MIN_W, f32::max)
            .min(geo::COMPLETE_MAX_W);
        let rows = (w1 - w0) as f32;
        let list_h = (rows * edit::COMPLETE_ROW).min(edit::COMPLETE_MAX_H);
        let size = vec2(content + 2., list_h + 2.);
        let screen = ui.ctx().content_rect();
        let mut pos = pos2(caret.left(), caret.top() + geo::glyph_h(px));
        if pos.y + size.y > screen.bottom() && caret.top() - size.y >= screen.top() {
            pos.y = caret.top() - size.y;
        }
        pos.x = pos.x.min(screen.right() - size.x).max(screen.left());
        let tip = Rect::from_min_size(pos, size);
        let list = tip.shrink(1.);
        // Keep the selected row in view (`scrollIntoView`, nearest).
        let sel_top = (c.selected - w0) as f32 * edit::COMPLETE_ROW;
        if sel_top < self.list_scroll {
            self.list_scroll = sel_top;
        } else if sel_top + edit::COMPLETE_ROW > self.list_scroll + list_h {
            self.list_scroll = sel_top + edit::COMPLETE_ROW - list_h;
        }
        let max_scroll = (rows * edit::COMPLETE_ROW - list_h).max(0.);
        let mut accepted = None;
        Area::new(Id::new("completion"))
            .order(Order::Foreground)
            .fixed_pos(pos)
            .show(ui.ctx(), |ui| {
                let (_, resp) = ui.allocate_exact_size(size, Sense::hover());
                if resp.hovered() {
                    let dy = ui.input(|i| i.smooth_scroll_delta.y);
                    self.list_scroll = (self.list_scroll - dy).clamp(0., max_scroll);
                }
                self.list_scroll = self.list_scroll.clamp(0., max_scroll);
                let p = ui.painter().with_clip_rect(tip.expand(1.));
                p.rect_filled(tip, 0., Theme::panel());
                dotted(&p, tip);
                rec.node(
                    || "code.complete".into(),
                    tip,
                    NodeStyle::new()
                        .fill(Theme::panel())
                        .border(crate::scene::Line::dotted(Theme::ink()))
                        .z(1),
                );
                let lp = p.with_clip_rect(list);
                for i in w0..w1 {
                    let top = list.top() + (i - w0) as f32 * edit::COMPLETE_ROW - self.list_scroll;
                    let row = Rect::from_min_size(
                        pos2(list.left(), top),
                        vec2(list.width(), edit::COMPLETE_ROW),
                    );
                    if !row.intersects(list) {
                        continue;
                    }
                    let selected = i == c.selected;
                    let color = if selected {
                        Theme::on_ink()
                    } else {
                        Theme::ink()
                    };
                    if selected {
                        lp.rect_filled(row, 0., Theme::ink());
                    }
                    let o = &c.options[i];
                    let text_at = pos2(row.left() + 3., row.top() + 1.);
                    // 14.4px line box, 12px glyphs centred in it.
                    let g = ui
                        .painter()
                        .layout_no_wrap(o.label.clone(), font.id(), color);
                    let y = text_at.y + (14.4 - g.size().y) / 2.;
                    lp.galley(pos2(text_at.x, y), g.clone(), color);
                    for &(a, b) in &o.matched {
                        let x0 = text_at.x + label_w(&o.label.chars().take(a).collect::<String>());
                        let x1 = text_at.x + label_w(&o.label.chars().take(b).collect::<String>());
                        // The baseline (ascent 1.02 em less the negative
                        // half-leading) and JetBrains Mono's underline
                        // offset, 0.1 em below it.
                        let base = text_at.y + 14.4 / 2. + 0.5 * 12. * (1.02 - 0.3) + 1.2;
                        lp.line_segment([pos2(x0, base), pos2(x1, base)], Stroke::new(0.6, color));
                    }
                    let mut style = NodeStyle::new().text(&o.label, font, color).z(1);
                    if selected {
                        style.fill = Some(Theme::ink());
                    }
                    let k = i - w0;
                    rec.node(|| format!("code.complete.row[{k}]"), row, style);
                    let hit = ui.interact(
                        row.intersect(list),
                        ui.id().with(("option", i)),
                        Sense::click(),
                    );
                    if hit.clicked() {
                        accepted = Some(i);
                    }
                }
            });
        match accepted {
            Some(i) => self.model.accept(src, i, now),
            None => false,
        }
    }
}

/// Opens the browser's find bar on Cmd-F (from anywhere in the window).
pub fn find_key(ctx: &Context, find: &mut Find) {
    let hit = ctx.input_mut(|i| {
        i.consume_key(Modifiers::COMMAND, Key::F) || i.consume_key(Modifiers::MAC_CMD, Key::F)
    });
    if hit {
        find.open = true;
        find.focus = true;
        find.reveal = true;
    }
}

/// The matches of the open find bar in the display text.
pub fn find_matches(find: &Find, display: &str) -> Vec<(usize, usize)> {
    if !find.open {
        return vec![];
    }
    edit::find_all(display, &find.query)
}

/// The find bar, at the pane's top right: the query, `k/n`, previous,
/// next and close. Enter and Shift-Enter step through the matches, Esc
/// closes it. Returns true when the editor should take the focus back.
pub fn find_bar(
    ui: &Ui,
    find: &mut Find,
    pane: Rect,
    matches: usize,
    rec: &mut SceneRecorder,
) -> bool {
    if !find.open {
        return false;
    }
    let mut refocus = false;
    let font = FontSpec::mono(12.);
    let h = 26.;
    let w = 300.;
    let bar = Rect::from_min_size(pos2(pane.right() - w - 8., pane.top() + 8.), vec2(w, h));
    Area::new(Id::new("find-bar"))
        .order(Order::Foreground)
        .fixed_pos(bar.min)
        .show(ui.ctx(), |ui| {
            ui.painter().rect_filled(bar, 0., Theme::panel());
            dotted(ui.painter(), bar);
            rec.node(
                || "find".into(),
                bar,
                NodeStyle::new()
                    .fill(Theme::panel())
                    .border(crate::scene::Line::dotted(Theme::ink()))
                    .z(1),
            );
            let input = Rect::from_min_size(bar.min + vec2(6., 4.), vec2(160., h - 8.));
            let id = Id::new(FIND_ID);
            let resp = ui.put(
                input,
                TextEdit::singleline(&mut find.query)
                    .id(id)
                    .font(font.id())
                    .frame(false)
                    .text_color(Theme::ink())
                    .margin(Margin::ZERO),
            );
            if find.focus {
                resp.request_focus();
                find.focus = false;
            }
            if resp.changed() {
                find.active = 0;
                find.reveal = true;
            }
            let has = resp.has_focus() || resp.lost_focus();
            let (enter, shift, esc) = ui.input(|i| {
                (
                    i.key_pressed(Key::Enter),
                    i.modifiers.shift,
                    i.key_pressed(Key::Escape),
                )
            });
            let step = |find: &mut Find, fwd: bool| {
                if matches > 0 {
                    find.active = if fwd {
                        (find.active + 1) % matches
                    } else {
                        (find.active + matches - 1) % matches
                    };
                    find.reveal = true;
                }
            };
            if has && enter {
                step(find, !shift);
                resp.request_focus();
            }
            let count = if matches == 0 {
                "0/0".to_string()
            } else {
                format!("{}/{}", find.active.min(matches - 1) + 1, matches)
            };
            let count_at = pos2(input.right() + 6., bar.center().y);
            ui.painter().text(
                count_at,
                Align2::LEFT_CENTER,
                &count,
                font.id(),
                Theme::ink_soft(),
            );
            rec.node(
                || "find.count".into(),
                Rect::from_min_size(count_at - vec2(0., 7.), vec2(count.len() as f32 * 7.2, 14.)),
                NodeStyle::new().text(&count, font, Theme::ink_soft()).z(1),
            );
            let button = |ui: &mut Ui, x: f32, label: &str| {
                let r = Rect::from_min_size(pos2(x, bar.top() + 4.), vec2(18., h - 8.));
                crate::theme::button(ui, r, label)
            };
            if button(ui, bar.right() - 66., "\u{2191}") {
                step(find, false);
            }
            if button(ui, bar.right() - 44., "\u{2193}") {
                step(find, true);
            }
            if button(ui, bar.right() - 22., "\u{00d7}") || (has && esc) {
                find.open = false;
                refocus = true;
            }
        });
    refocus
}
