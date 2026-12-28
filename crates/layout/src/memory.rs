//! Pure geometry and labels for the desktop memory view.
use crate::{shell, Point, Rect};
use engine::analysis::indices::Marks;
use engine::fxhash::FxHashMap as HashMap;
use engine::fxhash::FxHashSet as HashSet;
use engine::model::{Addr, CellRange, PointerState, Source};
use engine::model::{Cell, Kind, Str, VisualMemory};
use std::fmt::Write as _;

/// `MemoryCell.tsx` COLLAPSE_AT: children shown before "… N more".
pub const COLLAPSE_AT: usize = 8;
/// Font sizes at M (`index.css`).
pub const DATA_PX: f32 = 12.;
pub const TYPE_PX: f32 = 10.;
pub const CAPTION_PX: f32 = 10.;
pub const CHIP_PX: f32 = 11.;
pub const TITLE_PX: f32 = 11.;
pub const BADGE_PX: f32 = 12.;
/// `.stack-pane h3` letter-spacing.
pub const TITLE_SPACING: f32 = 1.;
/// `.connector` stroke width.
pub const CONNECTOR_W: f32 = 1.5;

/// A glyph run's advance in em.
pub fn advance(s: &str) -> f32 {
    s.chars().map(|c| if c == '⇄' { 0.6027 } else { 0.6 }).sum()
}
/// CSS `line-height: normal` for JetBrains Mono (ascender 1.02 em,
/// descender 0.3 em, each rounded to a whole pixel as Chrome does).
pub fn normal_line(px: f32) -> f32 {
    (1.02 * px).round() + (0.3 * px).round()
}

/// Soft wrap opportunities after spaces only: the char ranges of each line
/// when `text` is set `max_w` wide at `em` per glyph advance. A word wider
/// than the line overflows it; trailing spaces hang.
pub fn wrap_lines(text: &str, max_w: f32, em: f32) -> Vec<std::ops::Range<usize>> {
    let chars: Vec<char> = text.chars().collect();
    let w = |r: std::ops::Range<usize>| -> f32 {
        chars[r]
            .iter()
            .map(|&c| if c == '⇄' { 0.6027 } else { 0.6 })
            .sum::<f32>()
            * em
    };
    let mut lines = Vec::new();
    let mut start = 0;
    let mut i = 0;
    let mut last_break = None;
    while i < chars.len() {
        if chars[i] == ' ' {
            last_break = Some(i);
        } else if w(start..i + 1) > max_w + 0.01 {
            if let Some(b) = last_break.filter(|&b| b > start) {
                lines.push(start..b);
                start = b + 1;
                while start < chars.len() && chars[start] == ' ' {
                    start += 1;
                }
                last_break = None;
                i = start;
                continue;
            }
        }
        i += 1;
    }
    let mut end = chars.len();
    while end > start && chars[end - 1] == ' ' {
        end -= 1;
    }
    lines.push(start..end.max(start));
    lines
}

/// The lines of a value set `per` characters wide: broken at spaces, and a
/// word longer than a line wherever the line ends.
pub fn value_lines(text: &str, per: usize) -> impl Iterator<Item = &str> {
    let per = per.max(1);
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let t = rest?;
        let Some((cut, next)) = t.char_indices().nth(per) else {
            rest = None;
            return Some(t);
        };
        let end = if next == ' ' {
            cut
        } else {
            t[..cut].rfind(' ').filter(|&at| at > 0).unwrap_or(cut)
        };
        rest = Some(t[end..].trim_start_matches(' ')).filter(|t| !t.is_empty());
        Some(&t[..end])
    })
}

/// A cell's border as the site's cascade resolves it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Border {
    None,
    All,
    /// `.cell-children.kv .cell`: a dotted bottom rule only.
    Bottom,
}

/// A head chip (`.cell-chip`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chip {
    /// A string, or a sequence of them: its letters in boxes, or its text.
    CharView(bool),
    /// A priority queue: the heap as a tree, or as a list.
    Tree(bool),
    /// Draw a tracked array, vector or map as a DP table.
    Dp,
    /// Draw a table as the array it is.
    Raw,
}
impl Chip {
    /// The view a click brings.
    pub fn text(self) -> &'static str {
        match self {
            Chip::CharView(false) => "chars",
            Chip::CharView(true) => "text",
            Chip::Tree(false) => "tree",
            Chip::Tree(true) => "list",
            Chip::Dp => "dp",
            Chip::Raw => "array",
        }
    }
    /// What the click does, in words.
    pub fn hint(self) -> &'static str {
        match self {
            Chip::CharView(false) => "Show every letter with its index",
            Chip::CharView(true) => "Show the text only",
            Chip::Tree(false) => "Draw the heap as a tree",
            Chip::Tree(true) => "Show the heap as a list",
            Chip::Dp => "Draw this as a DP table",
            Chip::Raw => "Show the plain values",
        }
    }
    /// Blue text and border: not the view it starts with.
    pub fn on(self) -> bool {
        matches!(self, Chip::CharView(true) | Chip::Tree(true) | Chip::Raw)
    }
}

/// The dp chip a cell's table offers, from the DP analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DpChip {
    Promote,
    Demote,
}

/// What the layout needs besides the memory itself. Every callback takes a
/// cell's arena index (or a frame index).
pub struct MemoryOptions<'a> {
    /// The stack pane's share of the panes (`--mem-split`, 0.2 to 0.8).
    pub split: f32,
    /// Number of newer and older callers outside this bounded window.
    pub skipped: (usize, usize),
    pub page: usize,
    pub caller_open: &'a dyn Fn(usize) -> bool,
    pub address: &'a dyn Fn(u32) -> bool,
    pub event_step: &'a dyn Fn(u32) -> Option<usize>,
    /// Whether a string, or a sequence of strings, has a chars chip.
    pub char_chip: &'a dyn Fn(u32) -> bool,
    /// Whether the learner opened or closed a string's letters. `None`: they
    /// show while something points at one of them.
    pub chars: &'a dyn Fn(u32) -> Option<bool>,
    /// Whether a priority queue is drawn as a tree.
    pub tree: &'a dyn Fn(u32) -> bool,
    pub dp: &'a dyn Fn(u32) -> Option<DpChip>,
    /// Whether the cell's "… N more" was clicked open.
    pub expanded: &'a dyn Fn(u32) -> bool,
    /// Whether frame `i`'s internals toggle is open.
    pub internals: &'a dyn Fn(usize) -> bool,
    /// Whether frames say that they hold variables the compiler made.
    pub show_internals: bool,
    /// The program has ended: what is on the heap was never freed.
    pub ended: bool,
    /// `changedIds` (a leaf whose value changed since the previous step).
    pub changed: &'a dyn Fn(u32) -> bool,
    /// Confirmed shapes, drawn at the top of the heap pane (`ShapePanel`).
    pub shapes: &'a [ShapeSpec<'a>],
    /// A heap cell a shape drew as a node (`filterConsumedHeap`).
    pub consumed: &'a dyn Fn(u32) -> bool,
    /// "▸ shape view off for T, U — restore" (empty: no row).
    pub shapes_off: &'a str,
    /// A promoted DP table drawn in place of the cell (`DpTablePanel`).
    pub dp_table: &'a dyn Fn(u32) -> Option<DpSpec>,
    /// The window's height, for `.dp-headed { max-height: 60vh }`.
    pub window_h: f32,
    /// The variables that point into arrays.
    pub marks: &'a [Marks],
}

/// What a `.dp-panel` shows, for its layout.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DpSpec {
    pub name: String,
    pub mode: String,
    pub heat: String,
    pub show: String,
    /// The chip that brings the plain values back.
    pub back: &'static str,
    pub rows: usize,
    pub cols: usize,
    /// A 2D table that is not keyed: row and column headers.
    pub headers: bool,
    /// A 1D table's `.dp-indices` labels.
    pub indices: Vec<String>,
    /// `.dp-detail`'s spans (text, bold), before its ×.
    pub detail: Option<Vec<(String, bool)>>,
    /// The variables that point at rows and at columns.
    pub marks: [Vec<(String, usize)>; 2],
}

/// A `.dp-panel`'s boxes, in memory-view coordinates.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DpLayout {
    pub cell: u32,
    pub rect: Rect,
    pub name: Rect,
    pub mode: Rect,
    pub mode_lines: Vec<String>,
    pub heat: Rect,
    pub heat_lines: Vec<String>,
    pub show: Rect,
    pub show_lines: Vec<String>,
    pub raw: Rect,
    pub back: &'static str,
    /// Cell (0, 0)'s top-left.
    pub grid: Point,
    pub pitch: f32,
    pub col_heads: Vec<Rect>,
    pub row_heads: Vec<Rect>,
    /// The names of the variables that point at a row, left of its number,
    /// and at a column, above its number: the row or column and the text.
    pub row_marks: Vec<(usize, Rect, String)>,
    pub col_marks: Vec<(usize, Rect, String)>,
    pub indices: Vec<Rect>,
    pub detail: Option<DpDetailLayout>,
    /// A 2-D table's `.dp-headed` box (`max-width: 100%; max-height:
    /// 60vh; overflow: auto`) and its scroll content. Grid and headers are
    /// placed unscrolled; the headers stick to the box's top and left.
    pub headed: Option<(Rect, (f32, f32))>,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DpDetailLayout {
    pub rect: Rect,
    /// Each span's lines, laid out (rect, text).
    pub spans: Vec<Vec<(Rect, String)>>,
    pub close: Rect,
}

/// Soft wrap after spaces and hyphens: the lines of `t` at most `w` wide
/// (a word longer than `w` stays whole).
pub fn wrap_words(t: &str, w: f32, px: f32) -> Vec<String> {
    let mut pieces: Vec<String> = Vec::new();
    let mut cur = String::new();
    for ch in t.chars() {
        cur.push(ch);
        if ch == ' ' || ch == '-' {
            pieces.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        pieces.push(cur);
    }
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for p in pieces {
        let trial = format!("{line}{p}");
        if !line.is_empty() && advance(trial.trim_end()) * px > w + 0.01 {
            lines.push(line.trim_end().to_owned());
            line = p;
        } else {
            line = trial;
        }
    }
    lines.push(line.trim_end().to_owned());
    lines
}

/// The longest unbreakable piece of `t` (`min-content`).
fn min_content(t: &str, px: f32) -> f32 {
    wrap_words(t, 0., px)
        .iter()
        .map(|l| advance(l) * px)
        .fold(0., f32::max)
}

/// A flex row's widths under `flex-shrink: 1`: each item is (outer basis,
/// inner basis, outer min). Shrinking is weighted by inner basis, items
/// freeze at their minimum (CSS Flexbox §9.7).
pub fn flex_shrink(items: &[(f32, f32, f32)], avail: f32) -> Vec<f32> {
    let mut size: Vec<f32> = items.iter().map(|i| i.0).collect();
    let mut frozen = vec![false; items.len()];
    loop {
        if avail - size.iter().sum::<f32>() >= -0.001 {
            return size;
        }
        let open: Vec<usize> = (0..items.len()).filter(|&i| !frozen[i]).collect();
        let weight: f32 = open.iter().map(|&i| items[i].1).sum();
        if open.is_empty() || weight <= 0. {
            return size;
        }
        // Distribute from the bases of the unfrozen items.
        let frozen_sum: f32 = (0..items.len())
            .filter(|&i| frozen[i])
            .map(|i| size[i])
            .sum();
        let open_basis: f32 = open.iter().map(|&i| items[i].0).sum();
        let deficit = frozen_sum + open_basis - avail;
        let mut violated = false;
        for &i in &open {
            let target = items[i].0 - deficit * items[i].1 / weight;
            if target < items[i].2 {
                size[i] = items[i].2;
                frozen[i] = true;
                violated = true;
            } else {
                size[i] = target;
            }
        }
        if !violated {
            return size;
        }
    }
}

/// One `.shape-panel`: its head's text, its canvas (`layoutShape`'s size)
/// with each node's cell and box in canvas coordinates, and the selected
/// node's `.shape-detail`.
pub struct ShapeSpec<'a> {
    pub title: &'a str,
    pub canvas: (f32, f32),
    /// How much smaller than life the canvas and its nodes are.
    pub zoom: f32,
    pub nodes: &'a [(u32, Rect)],
    pub detail: Option<ShapeDetailSpec<'a>>,
}
pub struct ShapeDetailSpec<'a> {
    pub cell: u32,
    pub title: &'a str,
}

/// `.shape-panel`'s boxes, in memory-view coordinates.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShapeLayout {
    pub rect: Rect,
    pub head: Rect,
    pub title: Rect,
    pub raw: Rect,
    /// `.shape-scroll` (padding 12, at most 340 tall, `overflow: auto`).
    pub scroll: Rect,
    pub zoom: f32,
    /// Its scroll content: the canvas and the padding round it.
    pub content: (f32, f32),
    /// The canvas's top-left.
    pub origin: Point,
    pub nodes: Vec<(u32, Rect)>,
    pub detail: Option<ShapeDetailLayout>,
}
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ShapeDetailLayout {
    pub rect: Rect,
    pub title: Rect,
    pub close: Rect,
    pub steps: Rect,
}
/// `.shape-head`: 2 px padding round the 17.4 px raw chip, a dotted rule.
pub const SHAPE_HEAD_H: f32 = 2. + 17.4 + 2. + 1.;
/// `.shape-scroll { max-height: 340px; padding: 12px }`.
pub const SHAPE_SCROLL_MAX: f32 = 340.;
/// The share of the window's height it may take when that is more.
const SHAPE_SHARE: f32 = 0.7;
/// Around a shape in the heap pane: the gutter and margins, which scale, and
/// the panel's border and padding, which do not.
const SHAPE_ROUND: (f32, f32) = (36. + 20., 2. + 24.);
/// The least of the stack pane that stays when a shape needs more than half.
const STACK_LEAST: f32 = 0.36;
/// The smallest a tree is drawn before it scrolls.
const SHAPE_ZOOM: f32 = 0.75;

/// The most room a shape can get while nobody has chosen where to split.
pub fn most_room(viewport_w: f32, font_px: f32, split: Option<f32>) -> f32 {
    shape_room(viewport_w, font_px, split.unwrap_or(STACK_LEAST))
}
/// How much smaller than life a canvas `need` wide is drawn in `room`.
pub fn shape_zoom(need: f32, room: f32) -> f32 {
    (room / need.max(1.)).clamp(SHAPE_ZOOM, 1.)
}

/// The width a shape's canvas has in the heap pane.
pub fn shape_room(viewport_w: f32, font_px: f32, split: f32) -> f32 {
    let k = font_px / DATA_PX;
    let width = viewport_w.max(450. * k + shell::DIVIDER);
    let stack = (width * split.clamp(0.2, 0.8)).clamp(210. * k, width - 210. * k - shell::DIVIDER);
    width - stack - shell::DIVIDER - SHAPE_ROUND.0 * k - SHAPE_ROUND.1
}

/// Where to split the panes for a canvas `need` wide when nobody has chosen:
/// in halves, or with as much more for the heap as the shape needs.
pub fn split_for(viewport_w: f32, font_px: f32, need: f32) -> f32 {
    let short = need.ceil() - shape_room(viewport_w, font_px, 0.5);
    if short <= 0. {
        0.5
    } else {
        (0.5 - short / viewport_w).max(STACK_LEAST)
    }
}
impl<'a> MemoryOptions<'a> {
    fn marks_of(&self, array: u32) -> Option<&'a Marks> {
        self.marks.iter().find(|m| m.array == array)
    }
}
impl Default for MemoryOptions<'_> {
    fn default() -> Self {
        MemoryOptions {
            split: 0.5,
            skipped: (0, 0),
            page: 0,
            caller_open: &|_| true,
            address: &|_| false,
            event_step: &|_| None,
            char_chip: &|_| false,
            chars: &|_| None,
            tree: &|_| false,
            dp: &|_| None,
            expanded: &|_| false,
            internals: &|_| false,
            show_internals: true,
            ended: false,
            changed: &|_| false,
            shapes: &[],
            consumed: &|_| false,
            shapes_off: "",
            dp_table: &|_| None,
            window_h: f32::INFINITY,
            marks: &[],
        }
    }
}

/// How a container lays out its children (`Children` in `MemoryCell.tsx`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildrenKind {
    Bento,
    Matrix,
    Slices,
    Grid,
    Kv,
    Linear,
    Default,
    StringChars,
    /// A binary heap, as a tree.
    Tree,
}
impl ChildrenKind {
    /// Whether the box draws `.cell-children`'s dotted left rule.
    pub fn rule(self) -> bool {
        matches!(self, ChildrenKind::Linear | ChildrenKind::Default)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChipLayout {
    pub cell: u32,
    pub rect: Rect,
    pub chip: Chip,
    /// The owning box's opacity.
    pub opacity: f32,
}

/// The names of the variables that point at an element, or at a row or a
/// column of a table.
#[derive(Debug, Clone, PartialEq)]
pub struct MarkLayout {
    /// The element, the row, or a cell of the column.
    pub cell: u32,
    pub text: String,
    pub rect: Rect,
}
/// Their font size, and how far apart two of them stay.
pub const MARK_PX: f32 = 10.;
const MARK_LINE: f32 = 13.;
const MARK_GAP: f32 = 5.;
/// The room left of a DP table for the names that point at its rows, and
/// the height of a line of those that point at its columns.
const DP_MARKS_W: f32 = 20.;
const DP_MARK_H: f32 = 13.;
/// How far a long array is drawn out to show what points into it.
const MARK_REACH: usize = 256;

/// The names at each place, `l r`, by place.
fn names_at(marks: &[(String, usize)]) -> Vec<(usize, String)> {
    let mut at: Vec<(usize, String)> = Vec::new();
    for (name, i) in marks {
        match at.iter_mut().find(|x| x.0 == *i) {
            Some(x) => {
                x.1.push(' ');
                x.1.push_str(name)
            }
            None => at.push((*i, name.clone())),
        }
    }
    at.sort_by_key(|x| x.0);
    at
}

/// A "… N more" chip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MoreLayout {
    pub cell: u32,
    pub rect: Rect,
    pub count: usize,
    /// The owning box's opacity.
    pub opacity: f32,
}
impl MoreLayout {
    pub fn text(&self) -> String {
        format!("… {} more", self.count)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxLayout {
    pub cell: u32,
    /// The border box.
    pub rect: Rect,
    pub border: Border,
    /// `.cell-name`; zero-sized when the name is empty.
    pub name_rect: Rect,
    /// A bento tile's dimmed 10 px caption.
    pub caption: bool,
    pub type_rect: Option<Rect>,
    /// The type's text, where the cell itself does not have it.
    ty: Option<(usize, usize)>,
    /// `.cell-value`, including a pointer's port.
    pub value_rect: Rect,
    pub port: Option<Rect>,
    pub badge: Option<Rect>,
    pub children: Option<(Rect, ChildrenKind)>,
    /// `.char-box`: a string's glyph, centred, weight 400.
    pub char_box: bool,
    /// Multiplied `opacity` (`.cell-internal` is 0.55).
    pub opacity: f32,
    /// `.cell-changed` on the whole box.
    pub tinted: bool,
    /// The value is wider than its line (it overflows; the pane scrolls).
    pub clamped: bool,
    span: (usize, usize),
    pub index: Option<usize>,
    pub hide_head: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SectionLayout {
    pub rect: Rect,
    pub title_rect: Rect,
}

/// Text that is no cell's own: the brackets round a pair, `empty`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glyph {
    pub cell: u32,
    pub rect: Rect,
    pub text: &'static str,
    /// There is nothing to read here.
    pub faint: bool,
    pub opacity: f32,
}

/// The per-frame "▸ N internals" row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InternalsLayout {
    pub rect: Rect,
    pub count: usize,
    pub open: bool,
}
impl InternalsLayout {
    pub fn text(&self) -> String {
        format!(
            "{} {} internal{}",
            if self.open { "▾" } else { "▸" },
            self.count,
            if self.count > 1 { "s" } else { "" }
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameLayout {
    pub rect: Rect,
    /// `.frame-name`, including its dotted bottom rule.
    pub title_rect: Rect,
    /// The call frame's index from the bottom of the stack; `None` for the
    /// globals box.
    pub frame: Option<usize>,
    /// `.frame-current`: the innermost call frame.
    pub active: bool,
    pub folded: bool,
    pub internals: Option<InternalsLayout>,
}

#[derive(Debug, Clone, Default)]
pub struct MemoryLayout {
    /// `k = font / 12`.
    pub k: f32,
    text: String,
    parents: HashMap<u32, u32>,
    pub destinations: HashMap<u32, u32>,
    pub addresses: Vec<(u32, Rect)>,
    /// What the pane says where the heap would be, when nothing of it is
    /// drawn on its own.
    pub heap_note: String,
    /// The program has ended.
    pub ended: bool,
    /// Row label for each continuation of a wide rectangular matrix.
    pub row_labels: Vec<(u32, usize, Rect)>,
    /// The variables that point into arrays, by the element.
    pub marks: Vec<MarkLayout>,
    /// The cells of tables that a pair of them points at.
    pub pointed: Vec<u32>,
    pub vertical: HashSet<u32>,
    pub changed: HashSet<u32>,
    pub implicit: HashSet<u32>,
    pub shape_alias: HashMap<u32, u32>,
    pub folded_targets: Vec<(u32, u32)>,
    pub stack: SectionLayout,
    pub heap: SectionLayout,
    /// `.panes > .divider`.
    pub divider: Rect,
    pub frames: Vec<FrameLayout>,
    pub pages: Vec<(Rect, usize, String)>,
    pub boxes: Vec<BoxLayout>,
    pub glyphs: Vec<Glyph>,
    /// From a parent in a heap's tree to its child.
    pub tree_edges: Vec<[Point; 2]>,
    pub chips: Vec<ChipLayout>,
    pub more: Vec<MoreLayout>,
    /// A pointer's port, by cell.
    pub ports: HashMap<u32, Rect>,
    /// Every drawn cell's box, by cell: where arrows end.
    pub targets: HashMap<u32, Rect>,
    pub id_to_cell: HashMap<Str, u32>,
    /// The call frame (index) a drawn cell sits in.
    pub frame_of: HashMap<u32, usize>,
    /// Ports of unresolved pointers.
    pub unresolved: Vec<(u32, Rect)>,
    pub content_size: (f32, f32),
    pub shapes: Vec<ShapeLayout>,
    pub dp: Vec<DpLayout>,
    /// The "shape view off — restore" row (`.internals-toggle`, 11 px).
    pub shapes_off: Option<Rect>,
    /// Top-level heap cells left out because a shape drew them.
    pub heap_hidden: HashSet<u32>,
}
impl MemoryLayout {
    /// Whether arrows from `cell` are drawn inactive: it sits in a call
    /// frame other than the innermost (`dimmedLinkSources`).
    pub fn dimmed(&self, cell: u32) -> bool {
        let active = self.frames.first().and_then(|f| f.frame);
        self.frame_of.get(&cell).is_some_and(|f| Some(*f) != active)
    }
}

/// Layout is a single top-down pass. Scalar rows and indexed strips share
/// the same text store. A target owns its landing space, so routing never
/// needs to measure text or search for a clear path at paint time.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Direct {
    None,
    StackTop,
    Bento,
    Pair,
    /// The one object of a heap block, which the block's own row names.
    Lone,
}
#[derive(Clone, Copy)]
struct Ctx {
    direct: Direct,
    opacity: f32,
    heap: bool,
}
impl Ctx {
    fn top(direct: Direct, _frame: Option<usize>) -> Self {
        Self {
            direct,
            opacity: 1.,
            heap: direct == Direct::None,
        }
    }
}
/// Shared widths of a sequence of small records: the index label, then
/// each field's name and value.
struct FieldColumns {
    label: f32,
    fields: Vec<(f32, f32)>,
}
#[derive(Clone, Copy)]
struct MatrixStrip<'a> {
    pitch: f32,
    first: usize,
    header: bool,
    /// Every row is as long, so all of it shows.
    whole: bool,
    /// What points at the columns, in the first row.
    columns: Option<&'a [(String, usize)]>,
}
struct Engine<'a, 'o> {
    m: &'a VisualMemory,
    k: f32,
    opts: &'o MemoryOptions<'o>,
    out: MemoryLayout,
    right: f32,
    no_ports: bool,
    incoming: HashSet<u32>,
    /// Strings with a letter that something points at, and what they are in.
    lettered: HashSet<u32>,
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect {
        left: x,
        top: y,
        right: x + w.max(0.),
        bottom: y + h,
    }
}
fn kids(c: &Cell) -> Option<CellRange> {
    c.children.filter(|ch| ch.len > 0)
}
fn container<'a>(m: &'a VisualMemory, c: &Cell) -> &'a str {
    m.cells.get(c.container_kind.unwrap_or_default())
}
fn sequence(m: &VisualMemory, c: &Cell) -> bool {
    c.kind == Kind::Array
        || matches!(
            container(m, c),
            "vector" | "deque" | "array" | "priority_queue"
        )
}
/// Holds values one after another, whatever finds them.
fn listlike(m: &VisualMemory, c: &Cell) -> bool {
    sequence(m, c)
        || matches!(
            container(m, c),
            "list"
                | "forward_list"
                | "set"
                | "multiset"
                | "unordered_set"
                | "unordered_multiset"
                | "stack"
                | "queue"
        )
}
fn is_string(m: &VisualMemory, c: &Cell) -> bool {
    container(m, c) == "string"
}
/// A pair, a tuple or an object.
fn record(m: &VisualMemory, c: &Cell) -> bool {
    c.kind == Kind::Struct || matches!(container(m, c), "pair" | "tuple")
}
fn plain(s: &str) -> &str {
    match s {
        "<UNINITIALIZED>" | "<UNALLOCATED>" => "not set yet",
        "<DESTROYED>" => "destroyed",
        _ => s,
    }
}
/// `function()` for the frame `f` was decoded from.
fn function(m: &VisualMemory, f: &engine::model::VisualFrame) -> String {
    engine::names::call(m.cells.get(f.name), "")
}
/// Why the heap has nothing of its own to draw.
fn heap_note(m: &VisualMemory, ended: bool) -> String {
    let h = m.heap_use;
    // What a `{…}` puts on the heap is there before its variable is.
    let unfinished = || {
        let owns = |c: &Cell| {
            let ty = c.ty.map_or("", |t| m.cells.get(t));
            c.kind != Kind::Scalar || ty.contains('<') || ty.contains("string")
        };
        let waits = |c: &Cell| plain(m.cells.get(c.display_value)) == "not set yet" && owns(c);
        let last = m.frames.last();
        last.is_some_and(|f| m.cells.cells(f.cells).iter().any(waits))
    };
    match (h.ever, h.live, h.live.saturating_sub(h.inlined)) {
        (false, ..) if ended => "Nothing was put on the heap".into(),
        (false, ..) => "Nothing on the heap yet".into(),
        (_, 0, _) => "Everything on the heap was freed".into(),
        (_, _, n) if ended && n > 0 => leaked(n),
        (_, _, 0) => "Heap data is shown inside its containers".into(),
        (_, _, 1) if unfinished() => "1 block on the heap, not in a variable yet".into(),
        (_, _, n) if unfinished() => format!("{n} blocks on the heap, not in a variable yet"),
        (_, _, 1) => "1 block on the heap that nothing here points to".into(),
        (_, _, n) => format!("{n} blocks on the heap that nothing here points to"),
    }
}
fn leaked(n: u32) -> String {
    match n {
        1 => "1 block was never freed: a memory leak".into(),
        n => format!("{n} blocks were never freed: a memory leak"),
    }
}
/// `_State_impl<…>` for a type too long to read.
fn short_type(text: &mut String, from: usize) {
    const LONG: usize = 60;
    let t = &text[from..];
    if let (true, Some(open), Some(close)) = (t.len() > LONG, t.find('<'), t.rfind('>')) {
        text.replace_range(from + open..from + close + 1, "<…>")
    }
}
/// Whether a pointer leads nowhere it may be used: drawn in red.
pub fn bad_pointer(c: &Cell) -> bool {
    match c.pointer {
        PointerState::Freed { .. } | PointerState::Unknown => true,
        // No typed resolution ran.
        PointerState::None => c.unresolved == Some(true),
        _ => false,
    }
}
fn article(noun: &str) -> &'static str {
    if noun.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    }
}
fn value(out: &mut String, m: &VisualMemory, c: &Cell, step: &dyn Fn(u32) -> Option<usize>) {
    let dv = m.cells.get(c.display_value);
    if c.pointer == PointerState::Null {
        out.push_str("0x0 null");
        return;
    }
    if let Some(Addr::Num(addr)) = c.target_address {
        let _ = write!(out, "{addr:#x}");
        match c.pointer {
            PointerState::Freed { raw } => {
                out.push_str(" freed");
                if let Some(n) = step(raw) {
                    let _ = write!(out, " at step {}", crate::panels::step_number(n));
                }
            }
            PointerState::OnePast => out.push_str(" one past the end"),
            PointerState::Unknown => out.push_str(" unknown"),
            PointerState::Unnamed if !c.detail.is_empty() => {
                out.push(' ');
                out.push_str(m.cells.get(c.detail));
            }
            _ => {}
        }
    } else if c.kind == Kind::Reference {
        out.push_str(dv.trim_start_matches("-> "));
        if c.unresolved == Some(true) {
            out.push_str(" unknown")
        }
    } else if sequence(m, c)
        || matches!(container(m, c), "map" | "unordered_map" | "stack" | "queue")
    {
        let n = c.length.or(c.children.map(|r| r.len)).unwrap_or(0);
        let kind = container(m, c);
        if c.kind == Kind::Array {
            let mut item = c;
            while let Some(k) = kids(item).filter(|_| item.kind == Kind::Array) {
                item = m.cells.cell(k.start);
            }
            let ty = if !item.pointer_type.is_empty() {
                m.cells.get(item.pointer_type)
            } else {
                item.ty
                    .or(c.element_type)
                    .map(|s| m.cells.get(s))
                    .unwrap_or("array")
            };
            let ty = engine::decode::stl::pretty_type(ty);
            engine::decode::stl::write_short_type(out, &ty);
            if dv.starts_with("array[") {
                out.push_str(&dv[5..]);
            } else {
                out.push_str("[]")
            }
        } else {
            let name = dv.split_once(" · ").map_or(dv, |(head, _)| head);
            engine::decode::stl::write_short_type(out, if name.is_empty() { kind } else { name });
        }
        let _ = write!(out, ", {n} item{}", if n == 1 { "" } else { "s" });
        // The adaptors' notes, as part of the sentence. An empty one has
        // no top or front to name.
        let ends = match kind {
            "priority_queue" => ", top is [0]",
            "stack" => ", top is the last",
            "queue" => ", front to back",
            _ => "",
        };
        if !ends.is_empty() {
            if n > 0 {
                out.push_str(ends);
            }
            return;
        }
    } else if let Some((head, n)) = dv
        .rsplit_once(" · ")
        .filter(|_| c.kind == Kind::Container && container(m, c) != "string")
    {
        engine::decode::stl::write_short_type(out, head);
        let _ = write!(out, ", {n} item{}", if n == "1" { "" } else { "s" });
    } else if matches!(container(m, c), "pair" | "tuple") {
        let mut text = engine::analysis::calls::readable(dv);
        if dv.contains("-> 0x") {
            text = text.replace("-> 0x", "0x").replace("-> null", "null");
        }
        out.push_str(&text)
    } else {
        out.push_str(plain(dv))
    }
    if let Some(note) = c.note.filter(|_| {
        c.container_kind
            .is_none_or(|s| m.cells.get(s) != "iterator")
    }) {
        out.push(' ');
        out.push_str(m.cells.get(note));
    }
}
pub fn value_text(m: &VisualMemory, c: &Cell) -> (String, usize) {
    let mut out = String::new();
    value(&mut out, m, c, &|_| None);
    let len = out.chars().count();
    (out, len)
}
impl MemoryLayout {
    pub fn value(&self, b: &BoxLayout) -> &str {
        &self.text[b.span.0..b.span.1]
    }
    /// The type beside a container of containers.
    pub fn type_name(&self, b: &BoxLayout) -> Option<&str> {
        b.ty.map(|t| &self.text[t.0..t.1])
    }
    pub fn strip_index(&self, m: &VisualMemory, i: u32) -> Option<u32> {
        if !self.vertical.contains(&i) {
            return None;
        }
        let parent = m.cells.cell(*self.parents.get(&i)?);
        // A field has a name, not an index.
        (listlike(m, parent) || matches!(container(m, parent), "string" | "bitset"))
            .then(|| i - parent.children.unwrap_or_default().start)
    }
    pub fn frame_name(m: &VisualMemory, fi: usize) -> String {
        let f = m.frames[fi];
        let mut name = String::new();
        for (j, c) in m
            .cells
            .cells(f.cells)
            .iter()
            .filter(|c| c.is_param)
            .enumerate()
        {
            if j != 0 {
                name.push_str(", ")
            }
            name.push_str(m.cells.get(c.name));
        }
        engine::names::call(m.cells.get(f.name), &name)
    }
    /// What a pointer at cell `i` points to, as the program would name it:
    /// `nums[2] in main()`, `last[5]`, `next of a Node on the heap`.
    pub fn target_name(&self, m: &VisualMemory, i: u32) -> String {
        let mut path = vec![i];
        while let Some(&p) = self.parents.get(path.last().unwrap()) {
            path.push(p);
        }
        path.reverse();
        let root = m.cells.cell(path[0]);
        let name = m.cells.get(root.name);
        let heap = root.source == Source::Heap && name.starts_with("0x");
        let mut label = if heap { String::new() } else { name.to_owned() };
        for w in path.windows(2) {
            let (parent, c) = (m.cells.cell(w[0]), m.cells.cell(w[1]));
            let name = m.cells.get(c.name);
            let kind = container(m, parent);
            let shown = |c: &Cell| plain(m.cells.get(c.display_value)).to_owned();
            if heap && w[0] == path[0] && parent.length == Some(1) {
                // `new T` is not an array to the program.
            } else if kind.ends_with("map") {
                let key = kids(c).map(|r| shown(m.cells.cell(r.start)));
                let _ = write!(label, "[{}]", key.unwrap_or_default());
            } else if kind.ends_with("set") {
                label = format!("{} in {label}", shown(c));
            } else if name == "<anon_field>" || name.starts_with("<anon_field>#") {
                // A base class: its members are the object's own.
            } else if name == "value" && self.is_map_entry(m, w[0]) {
            } else if name == "key" && self.is_map_entry(m, w[0]) {
                label.push_str(" (its key)");
            } else if name.starts_with('[') {
                label.push_str(name);
            } else if name.is_empty() {
                let _ = write!(label, "[{}]", w[1] - parent.children.unwrap().start);
            } else {
                if !label.is_empty() {
                    label.push('.');
                }
                label.push_str(name);
            }
        }
        if heap {
            let t = self.heap_type(m, root);
            if !label.is_empty() {
                label.push_str(" of ");
            }
            let _ = write!(label, "{} {t} on the heap", article(&t));
        } else if let Some(f) = self.frame_of.get(&path[0]).and_then(|f| m.frames.get(*f)) {
            let _ = write!(label, " in {}", function(m, f));
        }
        label
    }
    fn is_map_entry(&self, m: &VisualMemory, i: u32) -> bool {
        self.parents
            .get(&i)
            .is_some_and(|&p| container(m, m.cells.cell(p)).ends_with("map"))
    }
    /// The type of heap block `root`: `Node`, `int[3]`.
    fn heap_type(&self, m: &VisualMemory, root: &Cell) -> String {
        let first = kids(root).map(|r| m.cells.cell(r.start));
        let c = first.unwrap_or(root);
        let mut t = String::new();
        if !c.pointer_type.is_empty() {
            t.push_str(m.cells.get(c.pointer_type));
        } else {
            let ty = c.ty.map_or("object", |s| m.cells.get(s));
            let ty = engine::decode::stl::pretty_type(ty);
            engine::decode::stl::write_short_type(&mut t, &ty);
        }
        if let Some(n) = root.length.filter(|&n| n > 1) {
            let _ = write!(t, "[{n}]");
        }
        t
    }
}
impl Engine<'_, '_> {
    fn px(&self, v: f32) -> f32 {
        v * self.k
    }
    fn tw(&self, s: &str, px: f32) -> f32 {
        advance(s) * self.px(px)
    }
    fn chip_w(&self, s: &str) -> f32 {
        self.tw(s, CHIP_PX) + self.px(14.)
    }
    /// `drawn`: whether a pointer in it can have an arrow.
    fn index(&mut self, i: u32, frame: Option<usize>, drawn: bool) {
        let c = self.m.cells.cell(i);
        self.out.id_to_cell.insert(c.id, i);
        if let Some(f) = frame {
            self.out.frame_of.insert(i, f);
        }
        if let PointerState::Target(j) = c.pointer {
            if drawn {
                self.incoming.insert(j);
            }
            self.out.destinations.insert(i, j);
        }
        if let Some(k) = kids(c) {
            for j in k.start..k.start + k.len {
                self.out.parents.insert(j, i);
                self.index(j, frame, drawn);
            }
        }
    }
    /// Whether heap block `i` holds one object, as `new Node` makes it.
    fn lone(&self, i: u32) -> bool {
        let c = self.m.cells.cell(i);
        c.kind == Kind::Array
            && c.source == Source::Heap
            && c.length == Some(1)
            && !self.out.parents.contains_key(&i)
            && kids(c).is_some_and(|r| self.m.cells.cell(r.start).kind == Kind::Struct)
    }
    fn body(&mut self, i: u32) -> (usize, usize) {
        let c = self.m.cells.cell(i);
        let start = self.out.text.len();
        if self.lone(i) {
            let ty = self.out.heap_type(self.m, c);
            self.out.text.push_str(&ty);
            short_type(&mut self.out.text, start);
            return (start, self.out.text.len());
        }
        if c.is_reference && matches!(c.pointer, PointerState::Target(_)) {
            let target = self.out.target_name(self.m, self.out.destinations[&i]);
            let _ = write!(self.out.text, "refers to {target}");
        } else if c.is_reference && c.pointer == PointerState::Unnamed {
            let ty = self.m.cells.get(c.pointer_type).trim_end_matches('&');
            let ty = ty.strip_prefix("const ").unwrap_or(ty);
            let _ = write!(self.out.text, "refers to an unnamed {ty}");
            if !c.detail.is_empty() && kids(c).is_none() {
                let _ = write!(self.out.text, ", {}", plain(self.m.cells.get(c.detail)));
            }
        } else {
            // The rows under a pair say what is in it.
            let pair = matches!(container(self.m, c), "pair" | "tuple");
            if self.nested(i, c) {
            } else if !pair || kids(c).is_none() {
                value(&mut self.out.text, self.m, c, self.opts.event_step);
            } else if let Some(ty) = c.ty.filter(|_| !self.out.parents.contains_key(&i)) {
                // A variable names its type, as an object does.
                let ty = engine::decode::stl::pretty_type(self.m.cells.get(ty));
                engine::decode::stl::write_short_type(&mut self.out.text, &ty);
            }
            if let Some(owner) = c.end_of {
                let owner = self.out.target_name(self.m, owner);
                self.out.text.push_str(match c.pointer {
                    PointerState::OnePast => " of ",
                    // One address, two readings: say both.
                    _ => ", also the end of ",
                });
                self.out.text.push_str(&owner);
            }
        }
        if c.is_reference
            && matches!(c.pointer, PointerState::Target(_) | PointerState::Unnamed)
            && (self.opts.address)(i)
        {
            if let Some(Addr::Num(t)) = c.target_address {
                let _ = write!(self.out.text, " {t:#x}");
            }
        }
        if matches!(c.kind, Kind::Array | Kind::Struct) {
            short_type(&mut self.out.text, start)
        }
        (start, self.out.text.len())
    }
    /// Writes what a container of containers holds, in place of its type:
    /// `5 lists of (first, second)`, `3 rows, 4 columns`. In a container its
    /// own type is known too, so the count is enough.
    fn nested(&mut self, i: u32, c: &Cell) -> bool {
        let m = self.m;
        let ends = matches!(container(m, c), "priority_queue" | "stack" | "queue");
        let Some(r) = kids(c).filter(|_| listlike(m, c) && !ends) else {
            return false;
        };
        let rows = m.cells.cells(r);
        let n = c.length.unwrap_or(r.len);
        let s = |n: u32| if n == 1 { "" } else { "s" };
        if !rows.iter().all(|c| listlike(m, c)) {
            let inside = self.out.parents.get(&i).map(|&p| m.cells.cell(p));
            if !inside.is_some_and(|p| listlike(m, p)) {
                return false;
            }
            let _ = write!(self.out.text, "{n} item{}", s(n));
            return true;
        }
        let width = |c: &Cell| kids(c).map_or(0, |r| r.len);
        let columns = width(&rows[0]);
        let first = rows.iter().find_map(kids).map(|r| m.cells.cell(r.start));
        let table = columns > 0
            && rows.iter().all(|c| width(c) == columns)
            && first.is_some_and(|c| c.kind == Kind::Scalar);
        if table {
            let _ = write!(
                self.out.text,
                "{n} row{}, {columns} column{}",
                s(n),
                s(columns)
            );
            return true;
        }
        let _ = write!(self.out.text, "{n} list{}", s(n));
        let fields = first.filter(|c| record(m, c) && container(m, c) != "tuple");
        if let Some(r) = fields.and_then(kids) {
            self.out.text.push_str(" of (");
            for (j, c) in m.cells.cells(r).iter().enumerate() {
                if j > 0 {
                    self.out.text.push_str(", ")
                }
                self.out.text.push_str(m.cells.get(c.name))
            }
            self.out.text.push(')')
        }
        true
    }
    /// The type of a container of containers that is a variable.
    fn nested_type(&mut self, i: u32, c: &Cell) -> Option<(usize, usize)> {
        let m = self.m;
        let r = kids(c).filter(|_| listlike(m, c))?;
        let ends = matches!(container(m, c), "priority_queue" | "stack" | "queue");
        if ends
            || self.out.parents.contains_key(&i)
            || !m.cells.cells(r).iter().all(|c| listlike(m, c))
        {
            return None;
        }
        let start = self.out.text.len();
        let mut text = String::new();
        value(&mut text, m, c, &|_| None);
        let end = text.rfind(", ").unwrap_or(text.len());
        self.out.text.push_str(&text[..end]);
        Some((start, self.out.text.len()))
    }
    /// Whether a string's letters are drawn in boxes.
    fn letters(&self, i: u32) -> bool {
        if let Some(asked) = (self.opts.chars)(i) {
            return asked;
        }
        if self.opts.marks_of(i).is_some() {
            return true;
        }
        let parent = self.out.parents.get(&i).copied();
        // Words that are read by row and column are a board.
        if parent
            .and_then(|p| self.opts.marks_of(p))
            .is_some_and(|m| !m.second.is_empty())
        {
            return true;
        }
        self.lettered.contains(&i) || parent.is_some_and(|p| self.lettered.contains(&p))
    }
    /// How wide `i` is in ems on one line, or `None` when it needs more.
    fn inline(&self, i: u32) -> Option<f32> {
        self.inline_at(i, 0)
    }
    fn inline_at(&self, i: u32, depth: usize) -> Option<f32> {
        let c = self.m.cells.cell(i);
        if self.simple(i) || is_string(self.m, c) && !self.letters(i) {
            return Some(advance(plain(self.m.cells.get(c.display_value))));
        }
        let r = kids(c).filter(|r| record(self.m, c) && depth < 3 && r.len <= 4)?;
        let brackets = advance("()") + (r.len - 1) as f32 * advance(", ");
        let mut width = brackets;
        for j in r.start..r.start + r.len {
            width += self.inline_at(j, depth + 1)?
        }
        Some(width)
    }
    /// Whether `i` or something in it changed. What has no value yet did
    /// not: it only came into being.
    fn touched(&self, i: u32) -> bool {
        let c = self.m.cells.cell(i);
        let unset = plain(self.m.cells.get(c.display_value)) == "not set yet";
        !unset && (self.opts.changed)(i)
            || kids(c).is_some_and(|r| (r.start..r.start + r.len).any(|j| self.touched(j)))
    }
    /// Adds `i` and what is in it that something points at.
    fn landed(&self, i: u32, out: &mut Vec<u32>) {
        if self.incoming.is_empty() {
            return;
        }
        if self.incoming.contains(&i) {
            out.push(i)
        }
        if let Some(r) = kids(self.m.cells.cell(i)) {
            for j in r.start..r.start + r.len {
                self.landed(j, out)
            }
        }
    }
    /// The addresses of `cells`, side by side. Returns their height.
    fn captions(&mut self, cells: &[u32], x: f32, y: f32, w: f32) -> f32 {
        let k = self.k;
        let (mut left, mut top) = (x, y);
        for &cell in cells {
            let Some(Addr::Num(n)) = self.m.cells.cell(cell).address else {
                continue;
            };
            let digits = (64 - n.leading_zeros()).max(1).div_ceil(4);
            let index = self.out.strip_index(self.m, cell);
            let chars = digits + 2 + index.map_or(0, |i| 4 + i.max(1).ilog10());
            let width = (chars as f32 * 6. + 8.) * k;
            if left > x && left + width > x + w {
                left = x;
                top += 16. * k;
            }
            self.out
                .addresses
                .push((cell, rect(left, top, width.min(w), 16. * k)));
            left += width;
        }
        if left > x {
            top += 16. * k;
        }
        top - y
    }
    fn glyph(
        &mut self,
        cell: u32,
        text: &'static str,
        at: Point,
        faint: bool,
        opacity: f32,
    ) -> f32 {
        let w = self.tw(text, DATA_PX);
        self.out.glyphs.push(Glyph {
            cell,
            rect: rect(at.x, at.y, w, 18. * self.k),
            text,
            faint,
            opacity,
        });
        w
    }
    /// `i` on one line from `x`: a value, or `(1, 4)` with a box for each
    /// field. `around` is the border it stands in. Returns its width.
    fn tile(&mut self, i: u32, ctx: Ctx, x: f32, y: f32, around: Option<Rect>) -> f32 {
        let k = self.k;
        let c = self.m.cells.cell(i);
        let width = self.inline(i).unwrap_or(0.) * self.px(DATA_PX);
        let own = around.unwrap_or(rect(x - 1.5 * k, y + 2. * k, width + 3. * k, 20. * k));
        let mut b = BoxLayout {
            cell: i,
            rect: own,
            border: if around.is_some() {
                Border::All
            } else {
                Border::None
            },
            name_rect: Rect::default(),
            caption: true,
            type_rect: None,
            ty: None,
            value_rect: rect(x, y + 3. * k, width, 18. * k),
            port: None,
            badge: None,
            children: None,
            char_box: false,
            opacity: ctx.opacity,
            tinted: false,
            clamped: false,
            span: (0, 0),
            index: None,
            hide_head: false,
        };
        self.out.targets.insert(i, own);
        if self.incoming.contains(&i) {
            self.out.vertical.insert(i);
        }
        match kids(c).filter(|_| record(self.m, c)) {
            None => {
                b.span = self.body(i);
                b.tinted = self.touched(i);
            }
            Some(r) => {
                let mut left = x;
                let at = |x: f32| Point { x, y: y + 3. * k };
                left += self.glyph(i, "(", at(left), false, ctx.opacity);
                for j in r.start..r.start + r.len {
                    if j > r.start {
                        left += self.glyph(i, ", ", at(left), false, ctx.opacity);
                    }
                    left += self.tile(j, ctx, left, y, None);
                }
                self.glyph(i, ")", at(left), false, ctx.opacity);
                b.value_rect = Rect::default();
                b.children = Some((own, ChildrenKind::Bento));
                b.hide_head = true;
            }
        }
        self.out.boxes.push(b);
        width
    }
    /// A binary heap as a tree: a box for each item under its index, the
    /// levels that fit unless the rest was asked for.
    fn heap_tree(&mut self, i: u32, ctx: Ctx, ch: CellRange, x: f32, y: f32, w: f32) -> f32 {
        let k = self.k;
        let (gap, index_h, cell_h) = (12. * k, 16. * k, 24. * k);
        let port = |e: &Self, j: u32| {
            let c = e.m.cells.cell(j);
            c.kind == Kind::Reference
                && !matches!(c.pointer, PointerState::OnePast | PointerState::Unnamed)
        };
        let sizes: Vec<(f32, f32)> = (ch.start..ch.start + ch.len)
            .map(|j| {
                let c = self.m.cells.cell(j);
                let text = || advance(&value_text(self.m, c).0).min(advance("0") * 24.);
                let text = self.inline(j).unwrap_or_else(text) * self.px(DATA_PX);
                let dot = if port(self, j) { 14. * k } else { 0. };
                ((text + dot + 10. * k).max(24. * k), index_h + cell_h)
            })
            .collect();
        let n = sizes.len();
        let place = |n: usize| {
            let with = |gap| crate::heap_tree::layout_heap_tree(&sizes[..n], gap, 14. * k, 4. * k);
            Some(with(gap))
                .filter(|g| g.width <= w)
                .unwrap_or_else(|| with(4. * k))
        };
        let (mut shown, mut g) = (n, None);
        if !(self.opts.expanded)(i) {
            // Three levels, or two in a narrow box, show at least.
            shown = 7.min(n);
            if shown > 3 && place(shown).width > w {
                shown = 3
            }
            while shown < n {
                let more = (2 * shown + 1).min(n);
                let next = place(more);
                if next.width > w {
                    break;
                }
                (shown, g) = (more, Some(next));
            }
        }
        let g = g.unwrap_or_else(|| place(shown));
        let left = x + ((w - g.width) / 2.).max(0.);
        self.right = self.right.max(left + g.width);
        for (at, &(cx, top)) in g.positions.iter().enumerate() {
            let j = ch.start + at as u32;
            let width = sizes[at].0;
            let from = left + cx - width / 2.;
            let r = rect(from, y + top + index_h, width, cell_h);
            let head = rect(from, y + top, width, index_h);
            if let Some(em) = self.inline(j) {
                let inset = (width - em * self.px(DATA_PX)) / 2.;
                self.tile(j, ctx, from + inset, r.top, Some(r));
                let b = self.out.boxes.last_mut().unwrap();
                (b.index, b.name_rect, b.hide_head) = (Some(at), head, false);
                if b.children.is_none() {
                    b.value_rect = rect(from, r.top + 3. * k, width, 18. * k);
                }
            } else {
                let c = self.m.cells.cell(j);
                let start = self.out.text.len();
                value(&mut self.out.text, self.m, c, self.opts.event_step);
                let span = (start, self.out.text.len());
                let dot =
                    port(self, j).then(|| rect(r.right - 13. * k, r.top + 7.5 * k, 9. * k, 9. * k));
                if let Some(p) = dot {
                    self.out.ports.insert(j, p);
                    if bad_pointer(c) {
                        self.out.unresolved.push((j, p));
                    }
                }
                let room = width - dot.map_or(0., |_| 14. * k);
                self.out.targets.insert(j, r);
                self.out.boxes.push(BoxLayout {
                    cell: j,
                    rect: r,
                    border: Border::All,
                    name_rect: head,
                    caption: true,
                    type_rect: None,
                    ty: None,
                    value_rect: rect(from, r.top + 3. * k, room, 18. * k),
                    port: dot,
                    badge: None,
                    children: None,
                    char_box: false,
                    opacity: ctx.opacity,
                    tinted: self.touched(j),
                    clamped: false,
                    span,
                    index: Some(at),
                    hide_head: false,
                });
            }
        }
        let point = |p: (f32, f32)| Point {
            x: left + p.0,
            y: y + p.1,
        };
        let edges = g.edges.iter().map(|e| [point(e[0]), point(e[1])]);
        self.out.tree_edges.extend(edges);
        let mut top = y + g.height;
        let mut landed = Vec::new();
        for j in ch.start..ch.start + shown as u32 {
            self.landed(j, &mut landed)
        }
        if !landed.is_empty() {
            top += crate::connectors::band(self.out.destinations.len(), k);
            top += self.captions(&landed, x, top, w);
        }
        if shown < n {
            top += self.more_line(i, x, top, n - shown, ctx.opacity);
        }
        top - y
    }
    fn chip(&mut self, i: u32, chip: Chip, right: &mut f32, y: f32, opacity: f32) {
        let w = self.chip_w(chip.text());
        *right -= w;
        self.out.chips.push(ChipLayout {
            cell: i,
            rect: rect(*right, y, w, self.px(17.4)),
            chip,
            opacity,
        });
        *right -= self.px(6.);
    }
    fn place(&mut self, i: u32, ctx: Ctx, x: f32, y: f32, w: f32) -> f32 {
        let c = self.m.cells.cell(i);
        if ctx.direct == Direct::StackTop {
            if let Some(spec) = (self.opts.dp_table)(i) {
                return self.dp_panel(i, &spec, x, y, w);
            }
        }
        let k = self.k;
        let line = 18. * k;
        let kind = container(self.m, c);
        let inner = kids(c).filter(|_| kind != "string" || self.letters(i));
        let lone = ctx.direct == Direct::Lone;
        let is_pair = ctx.direct == Direct::Pair || lone;
        let is_map = matches!(
            kind,
            "map" | "unordered_map" | "multimap" | "unordered_multimap"
        ) && c.placeholders != Some(true);
        let border = if lone {
            Border::None
        } else if is_pair {
            Border::Bottom
        } else if inner.is_some() && ctx.direct == Direct::StackTop {
            Border::All
        } else {
            Border::None
        };
        let pad = 8. * k;
        let cy = y + 4. * k;
        let has_port = c.kind == Kind::Reference
            && !self.no_ports
            && !matches!(c.pointer, PointerState::OnePast | PointerState::Unnamed);
        let left = x + pad + if has_port && ctx.heap { 14. * k } else { 0. };
        let mut right = x + w - pad - if has_port && !ctx.heap { 14. * k } else { 0. };
        let port = has_port.then(|| {
            rect(
                if ctx.heap {
                    x + pad
                } else {
                    x + w - pad - 9. * k
                },
                cy + 4.5 * k,
                9. * k,
                9. * k,
            )
        });
        if let Some(p) = port {
            self.out.ports.insert(i, p);
            if bad_pointer(c) {
                self.out.unresolved.push((i, p));
            }
            if (self.opts.changed)(i) {
                self.out.changed.insert(i);
            }
            if self.m.cells.get(c.name) == "this" {
                self.out.implicit.insert(i);
            }
        }
        let mut badge = None;
        let mut top = cy;
        let chips_right = right;
        if let Some(r) = kids(c).filter(|_| (self.opts.char_chip)(i)) {
            let on = if kind == "string" {
                self.letters(i)
            } else {
                (r.start..r.start + r.len).all(|j| self.letters(j))
            };
            self.chip(i, Chip::CharView(on), &mut right, top, ctx.opacity)
        }
        if let Some(chip) = (self.opts.dp)(i) {
            self.chip(
                i,
                if chip == DpChip::Promote {
                    Chip::Dp
                } else {
                    Chip::Raw
                },
                &mut right,
                top,
                ctx.opacity,
            )
        }
        if kind == "priority_queue" {
            if inner.is_some() {
                let on = (self.opts.tree)(i);
                self.chip(i, Chip::Tree(on), &mut right, top, ctx.opacity);
            }
            right -= 69. * k;
            badge = Some(rect(right, top, 69. * k, line));
            right -= 6. * k;
        }
        if right - left < 105. * k && right != chips_right {
            top += 22. * k;
            right = chips_right;
        }
        let avail = (right - left).max(1.);
        let label = self.m.cells.get(c.name);
        let span = self.body(i);
        let long = self.nested_type(i, c);
        let shown = &self.out.text[span.0..span.1];
        let vw = self.tw(shown, DATA_PX);
        let nw = self.tw(label, DATA_PX);
        let ty = if c.kind == Kind::Reference || !c.pointer_type.is_empty() {
            Some(if !c.pointer_type.is_empty() {
                self.m.cells.get(c.pointer_type)
            } else {
                c.container_kind
                    .or(c.ty)
                    .map(|s| self.m.cells.get(s))
                    .unwrap_or("")
            })
        } else if c.kind == Kind::Scalar {
            c.ty.map(|s| self.m.cells.get(s))
        } else {
            long.map(|t| &self.out.text[t.0..t.1])
        };
        let tw = ty.map_or(0., |s| self.tw(s, TYPE_PX));
        let col = (88. * k).min(avail * 0.33);
        let name_w = if is_pair { 0. } else { nw.min(avail) };
        let mut vx = left + col;
        let mut vy = top;
        let long_name = nw > col - 6. * k;
        let beside = nw + 12. * k;
        if long_name && beside + vw + 6. * k + tw <= avail && ctx.direct != Direct::Bento {
            // Past its column, but still on the line of its name.
            vx = left + beside;
        } else if long_name || vw > avail - col {
            vx = left;
            vy += line;
        }
        // Under the chips there is room for the whole line.
        let (right, avail) = if vy > top && inner.is_some() {
            (chips_right, (chips_right - left).max(1.))
        } else {
            (right, avail)
        };
        let wraps = (inner.is_some() || c.kind == Kind::Container) && vy > top && kind != "string";
        let lines = if c.kind == Kind::Reference || wraps {
            let per = (avail / (DATA_PX * k * 0.6)).floor().max(1.) as usize;
            value_lines(shown, per).count()
        } else {
            1
        };
        let mut bottom = vy + line * lines as f32;
        let type_rect = ty.map(|_| {
            let mut t = top;
            if tw + 6. * k > avail - name_w || (vy == top && vx + vw + 6. * k > right - tw) {
                t = bottom;
                bottom += line;
            }
            rect((right - tw).max(left), t, tw.min(avail), line)
        });
        let value_rect = rect(vx, vy, vw.min(right - vx), line * lines as f32);
        let name_rect = rect(left, top, name_w, line);
        let clamped = vw > value_rect.width() + 0.1;
        if is_pair {
            bottom = cy;
        }
        let mut target = rect(x, y, w, bottom - y + 4. * k);
        // The name of a block is its address.
        if self.incoming.contains(&i) && !lone {
            self.out
                .addresses
                .push((i, rect(left, bottom, avail, 15. * k)));
            bottom += 15. * k;
            target.bottom = bottom + 2. * k;
        }
        self.out.targets.insert(i, target);
        let mut children = None;
        if let Some(ch) = inner {
            let top = bottom + if is_pair { 0. } else { 4. * k };
            let inset = if is_pair { 0. } else { pad };
            let cw = (w - inset * 2.).max(1.);
            let (h, mode) = if self.lone(i) {
                let ctx = Ctx {
                    direct: Direct::Lone,
                    ..ctx
                };
                let h = self.place(ch.start, ctx, x + inset, top, cw);
                self.out.targets.insert(ch.start, target);
                (h, ChildrenKind::Bento)
            } else {
                self.children(i, ctx, ch, x + inset, top, cw, is_map)
            };
            children = Some((rect(x + inset, top, cw, h), mode));
            bottom = top + h;
        }
        let r = rect(x, y, w, bottom + 4. * k - y);
        self.out.boxes.push(BoxLayout {
            cell: i,
            rect: r,
            border,
            name_rect,
            caption: ctx.direct == Direct::Bento,
            type_rect,
            ty: long,
            value_rect,
            port,
            badge,
            children,
            char_box: false,
            opacity: ctx.opacity,
            // A closed string changes with its letters.
            tinted: inner.is_none() && self.touched(i),
            clamped,
            span,
            index: None,
            hide_head: is_pair,
        });
        r.height()
    }
    /// The columns that let every item of a sequence of small records read
    /// on one line, or `None` when an item has to keep its own rows: a
    /// field does not fit on a line, or all of them do not.
    /// `beside`: the names that stand by the labels, at their widest.
    fn field_columns(
        &self,
        rows: std::ops::Range<u32>,
        w: f32,
        beside: f32,
    ) -> Option<FieldColumns> {
        let k = self.k;
        let mut label = 0f32;
        let mut fields: Vec<(f32, f32)> = Vec::new();
        for j in rows.clone() {
            let row = self.m.cells.cell(j);
            let cells = kids(row)?;
            if !record(self.m, row) || cells.len == 0 {
                return None;
            }
            if j == rows.start {
                fields.resize(cells.len as usize, (0., 0.));
            } else if fields.len() != cells.len as usize {
                return None;
            }
            label = label.max(self.tw(self.m.cells.get(row.name), DATA_PX));
            for (v, f) in (cells.start..).zip(&mut fields) {
                let width = self.inline(v)? * self.px(DATA_PX);
                let c = self.m.cells.cell(v);
                f.0 = f.0.max(self.tw(self.m.cells.get(c.name), CAPTION_PX));
                f.1 = f.1.max(width);
            }
        }
        let label = (label + 12. * k).max(36. * k) + beside;
        let need = |f: &(f32, f32)| f.0 + f.1 + 22. * k;
        (!fields.is_empty() && label + fields.iter().map(need).sum::<f32>() <= w - 8. * k)
            .then_some(FieldColumns { label, fields })
    }
    /// One item of a sequence of small records: `[0]  first 3  second 1`.
    /// Returns its height, with the addresses of what is pointed at.
    fn field_row(
        &mut self,
        j: u32,
        ctx: Ctx,
        columns: &FieldColumns,
        x: f32,
        y: f32,
        w: f32,
    ) -> f32 {
        let k = self.k;
        let row = rect(x, y, w, 26. * k);
        let line = 18. * k;
        let blank = BoxLayout {
            cell: j,
            rect: row,
            border: Border::None,
            name_rect: Rect::default(),
            caption: false,
            type_rect: None,
            ty: None,
            value_rect: Rect::default(),
            port: None,
            badge: None,
            children: None,
            char_box: false,
            opacity: ctx.opacity,
            tinted: false,
            clamped: false,
            span: (0, 0),
            index: None,
            hide_head: false,
        };
        let cells = kids(self.m.cells.cell(j)).unwrap();
        let mut left = x + 8. * k + columns.label;
        for (v, &(name, value)) in (cells.start..).zip(&columns.fields) {
            let gap = 6. * k;
            let tile = rect(left - gap, y + k, name + gap + value + 2. * gap, 24. * k);
            if kids(self.m.cells.cell(v)).is_some() && record(self.m, self.m.cells.cell(v)) {
                self.tile(v, ctx, left + name + gap, y + k, None);
                self.out.targets.insert(v, tile);
                let b = self.out.boxes.last_mut().unwrap();
                b.rect = tile;
                b.name_rect = rect(left, y + 5.5 * k, name, 15. * k);
                // Its fields are written; only its name is left to draw.
                b.hide_head = false;
                left += name + value + 22. * k;
                continue;
            }
            let span = self.body(v);
            self.out.targets.insert(v, tile);
            self.out.boxes.push(BoxLayout {
                cell: v,
                rect: tile,
                name_rect: rect(left, y + 5.5 * k, name, 15. * k),
                caption: true,
                value_rect: rect(left + name + gap, y + 4. * k, value, line),
                tinted: self.touched(v),
                span,
                ..blank
            });
            left += name + value + 22. * k;
        }
        let mut landed = Vec::new();
        self.landed(j, &mut landed);
        let mut height = 26. * k;
        if !landed.is_empty() {
            // An arrow to a field comes from below, past its neighbours.
            if landed.iter().any(|&v| v != j) {
                self.out.vertical.extend(landed.iter().filter(|&&v| v != j));
                height += crate::connectors::band(self.out.destinations.len(), k);
            }
            height += self.captions(&landed, x + 8. * k + columns.label, y + height, w);
        }
        self.out.targets.insert(j, row);
        self.out.boxes.push(BoxLayout {
            name_rect: rect(x + 8. * k, y + 4. * k, columns.label - 6. * k, line),
            children: Some((row, ChildrenKind::Bento)),
            ..blank
        });
        height
    }
    fn pitch(&self, ch: CellRange) -> f32 {
        let k = self.k;
        let mut width = 24. * k;
        for j in ch.start..ch.start + ch.len {
            let c = self.m.cells.cell(j);
            let text = || advance(plain(self.m.cells.get(c.display_value)));
            let text = self.inline(j).unwrap_or_else(text);
            width = width.max(text * self.px(DATA_PX) + 10. * k);
            width = width.max(((j - ch.start).max(1).ilog10() + 1) as f32 * 6. * k + 8. * k);
        }
        width
    }
    fn simple(&self, i: u32) -> bool {
        let c = self.m.cells.cell(i);
        c.kind == Kind::Scalar && c.pointer_type.is_empty()
    }
    #[allow(clippy::too_many_arguments)]
    fn strip(
        &mut self,
        i: u32,
        ctx: Ctx,
        ch: CellRange,
        x: f32,
        y: f32,
        w: f32,
        chars: bool,
        matrix: Option<MatrixStrip<'_>>,
    ) -> f32 {
        let k = self.k;
        let opts = self.opts;
        let n = ch.len as usize;
        let pitch = matrix.map_or_else(|| self.pitch(ch), |m| m.pitch).min(w);
        let cols = ((w / pitch).floor() as usize).max(1);
        let offset = matrix.map_or(0, |m| m.first);
        let shown = if matrix.is_some_and(|m| m.whole)
            || (self.opts.expanded)(i)
            || (chars && (ch.start..ch.start + ch.len).any(self.opts.changed))
        {
            n
        } else {
            let least = COLLAPSE_AT.div_ceil(cols) * cols;
            let marked = opts
                .marks_of(i)
                .and_then(|m| m.first.iter().map(|x| x.1 + 1).max())
                .filter(|&m| m <= MARK_REACH)
                .unwrap_or(0);
            n.min(least.max(marked.div_ceil(cols) * cols))
        };
        // Along the array itself, or above the head of a table's columns.
        let names = match matrix {
            None => opts.marks_of(i).map(|m| names_at(&m.first)),
            Some(m) => m.columns.map(names_at),
        };
        // Reserve the same approach between rows as the pointer walks.
        // Addresses are captions below the strip, never part of its pitch.
        let mut landed = Vec::new();
        for j in ch.start..ch.start + shown as u32 {
            self.landed(j, &mut landed)
        }
        let addressed = !landed.is_empty();
        let mut top = y;
        for start in (0..shown).step_by(cols) {
            let end = (start + cols).min(shown);
            let head = if matrix.is_none_or(|m| m.header) {
                16. * k
            } else {
                0.
            };
            if let Some(names) = &names {
                let here = names
                    .iter()
                    .filter(|n| (offset + start..offset + end).contains(&n.0));
                let mut lines = vec![x - MARK_GAP * k];
                let mut placed = Vec::new();
                for (at, text) in here {
                    let tw = self.tw(text, MARK_PX);
                    let mid = x + ((at - offset - start) as f32 + 0.5) * pitch;
                    let left = (mid - tw / 2.).max(x);
                    // Beside the one before, or over it.
                    let line = lines.iter().position(|&end| end + MARK_GAP * k <= left);
                    let line = line.unwrap_or(lines.len());
                    lines.resize(lines.len().max(line + 1), 0.);
                    lines[line] = left + tw;
                    placed.push((line, ch.start + (at - offset) as u32, text, left, tw));
                }
                for (line, cell, text, left, tw) in placed {
                    let up = (lines.len() - 1 - line) as f32 * MARK_LINE * k;
                    self.out.marks.push(MarkLayout {
                        cell,
                        text: text.clone(),
                        rect: rect(left, top + up, tw, MARK_LINE * k),
                    })
                }
                top += lines.len() as f32 * MARK_LINE * k;
            }
            let h = 24. * k;
            for j in start..end {
                let cell = ch.start + j as u32;
                let left = x + ((j - start) as f32) * pitch;
                let r = rect(left, top + head, pitch, h);
                let c = self.m.cells.cell(cell);
                if kids(c).is_some() && record(self.m, c) {
                    let text = self.inline(cell).unwrap_or(0.) * self.px(DATA_PX);
                    let from = left + ((pitch - text) / 2.).max(0.);
                    self.tile(cell, ctx, from, r.top, Some(r));
                    let b = self.out.boxes.last_mut().unwrap();
                    b.index = Some(offset + j);
                    b.name_rect = rect(left, top, pitch, head);
                    b.hide_head = false;
                    continue;
                }
                let span = self.body(cell);
                let vr = rect(left, r.top + 3. * k, pitch, 18. * k);
                self.out.boxes.push(BoxLayout {
                    cell,
                    rect: r,
                    border: Border::All,
                    name_rect: rect(left, top, pitch, head),
                    caption: true,
                    type_rect: None,
                    ty: None,
                    value_rect: vr,
                    port: None,
                    badge: None,
                    children: None,
                    char_box: chars,
                    opacity: ctx.opacity,
                    tinted: self.touched(cell),
                    clamped: false,
                    span,
                    index: Some(offset + j),
                    hide_head: false,
                });
                self.out.targets.insert(cell, r);
                if self.incoming.contains(&cell) {
                    self.out.vertical.insert(cell);
                }
            }
            top += head
                + h
                + if addressed {
                    crate::connectors::band(self.out.destinations.len(), k)
                } else {
                    0.
                };
        }
        if addressed {
            top += self.captions(&landed, x, top, w);
        }
        if shown < n {
            top += self.more_line(i, x, top + 4. * k, n - shown, ctx.opacity) + 4. * k;
        }
        top - y
    }
    #[allow(clippy::too_many_arguments)]
    fn children(
        &mut self,
        i: u32,
        ctx: Ctx,
        ch: CellRange,
        x: f32,
        y: f32,
        w: f32,
        kv: bool,
    ) -> (f32, ChildrenKind) {
        use ChildrenKind::*;
        let c = self.m.cells.cell(i);
        let n = ch.len as usize;
        let kind = container(self.m, c);
        let expanded = (self.opts.expanded)(i);
        let ids = ch.start..ch.start + ch.len;
        let chars = kind == "string";
        if kind == "priority_queue" && (self.opts.tree)(i) {
            return (self.heap_tree(i, ctx, ch, x, y, w), Tree);
        }
        // One value to a box. Words are values too, while they are closed.
        let whole = |e: &Self, j: u32| {
            e.simple(j) || is_string(e.m, e.m.cells.cell(j)) && e.inline(j).is_some()
        };
        if (sequence(self.m, c) || chars || kind == "bitset") && ids.clone().all(|j| whole(self, j))
        {
            return (
                self.strip(i, ctx, ch, x, y, w, chars, None),
                if chars { StringChars } else { Grid },
            );
        }
        let bento = record(self.m, c);
        let mut depth = 0;
        let mut nested = c;
        while sequence(self.m, nested) && depth < 4 {
            depth += 1;
            let Some(r) = kids(nested) else { break };
            nested = self.m.cells.cell(r.start)
        }
        let mode = if kv {
            Kv
        } else if bento {
            Bento
        } else {
            match depth {
                4 => Linear,
                3 => Slices,
                2 => Matrix,
                1 => Grid,
                _ => Default,
            }
        };
        let shown = if expanded || bento {
            n
        } else {
            n.min(COLLAPSE_AT)
        };
        let marks = self.opts.marks_of(i);
        let shown = marks
            .and_then(|m| m.first.iter().map(|x| x.1 + 1).max())
            .filter(|&m| m <= MARK_REACH)
            .map_or(shown, |m| shown.max(m.min(n)));
        let mut top = y;
        let k = self.k;
        let rows = !kv
            && !bento
            && listlike(self.m, c)
            && ids.clone().all(|j| {
                let row = self.m.cells.cell(j);
                let list = listlike(self.m, row) || is_string(self.m, row) && self.letters(j);
                list && kids(row).unwrap_or_default().indices().all(|v| {
                    let v = v as u32;
                    self.inline(v)
                        .is_some_and(|em| em * self.px(DATA_PX) + 10. * k <= w - 60. * k)
                })
            });
        if rows {
            let row_cells = |j| kids(self.m.cells.cell(j)).unwrap_or_default();
            let width = row_cells(ch.start).len as usize;
            let rectangular = width > 0 && ids.clone().all(|j| row_cells(j).len as usize == width);
            let named = |j| self.tw(self.m.cells.get(self.m.cells.cell(j).name), DATA_PX);
            let widest = ids.clone().take(shown).map(named).fold(0., f32::max);
            // The rows of a set have no names.
            let col = if widest == 0. {
                8. * k
            } else {
                (widest + 10. * k).max(36. * k)
            };
            // The names by the rows have a place of their own.
            let by_row = marks.map(|m| names_at(&m.first)).unwrap_or_default();
            let label_w = col;
            let col = col
                + marks.map_or(0., |m| {
                    let widest = by_row.iter().map(|x| self.tw(&x.1, MARK_PX));
                    let one = m.first.iter().map(|x| self.tw(&x.0, MARK_PX));
                    widest.chain(one).fold(0., f32::max) + MARK_GAP * k
                });
            let available = (w - col).max(1.);
            let pitch = ids
                .clone()
                .take(shown)
                .map(|j| self.pitch(row_cells(j)))
                .fold(0., f32::max)
                .min(available);
            // Wrap a rectangular matrix in blocks of columns, so each
            // header still describes every cell vertically beneath it.
            let columns = if rectangular {
                ((available / pitch).floor() as usize).max(1)
            } else {
                width.max(1)
            };
            for first in (0..if rectangular { width } else { 1 }).step_by(columns) {
                if first > 0 {
                    top += 6. * k;
                }
                for j in ids.clone().take(shown) {
                    let start = top;
                    let row = self.m.cells.cell(j);
                    let chars = is_string(self.m, row);
                    let mut cells = row_cells(j);
                    if rectangular {
                        cells.start += first as u32;
                        cells.len = (width - first).min(columns) as u32;
                    }
                    let line = if cells.len == 0 {
                        let text = match plain(self.m.cells.get(row.display_value)) {
                            "not set yet" => "not set yet",
                            "destroyed" => "destroyed",
                            _ => "empty",
                        };
                        let at = Point {
                            x: x + col + 5. * k,
                            y: start + 3. * k,
                        };
                        self.glyph(j, text, at, true, ctx.opacity);
                        top += 24. * k;
                        start + 3. * k
                    } else {
                        top += self.strip(
                            j,
                            ctx,
                            cells,
                            x + col,
                            start,
                            available,
                            chars,
                            Some(MatrixStrip {
                                pitch,
                                first,
                                header: rectangular && j == ch.start,
                                whole: rectangular,
                                columns: marks
                                    .filter(|_| j == ch.start)
                                    .map(|m| m.second.as_slice()),
                            }),
                        );
                        // The names of the columns stand over the first row.
                        self.out.targets[&cells.start].top + 3. * k
                    };
                    let label = rect(x, line, label_w, 18. * k);
                    let row = (j - ch.start) as usize;
                    if let Some((_, text)) = by_row.iter().find(|m| m.0 == row) {
                        let tw = self.tw(text, MARK_PX);
                        self.out.marks.push(MarkLayout {
                            cell: j,
                            text: text.clone(),
                            rect: rect(x + label_w, line, tw, 18. * k),
                        })
                    }
                    if let Some((r, c)) = marks.and_then(|m| m.cell) {
                        if r == row && (first..first + cells.len as usize).contains(&c) {
                            self.out.pointed.push(cells.start + (c - first) as u32)
                        }
                    }
                    if first > 0 {
                        self.out.row_labels.push((j, first, label));
                        continue;
                    }
                    let r = rect(x, start, w, top - start);
                    self.out.targets.insert(j, r);
                    if self.incoming.contains(&j) {
                        top += self.captions(&[j], x + col, top, available);
                    }
                    self.out.boxes.push(BoxLayout {
                        cell: j,
                        rect: r,
                        border: Border::None,
                        name_rect: label,
                        caption: false,
                        type_rect: None,
                        ty: None,
                        value_rect: rect(x, start, 0., 0.),
                        port: None,
                        badge: None,
                        children: Some((r, Grid)),
                        char_box: false,
                        opacity: ctx.opacity,
                        tinted: false,
                        clamped: false,
                        span: (0, 0),
                        index: None,
                        hide_head: false,
                    });
                }
            }
            if shown < n {
                top += self.more_line(i, x, top, n - shown, ctx.opacity);
            }
            return (top - y, Matrix);
        }
        let fields = if matches!(mode, Grid | Default) {
            let beside = marks.map_or(0., |m| {
                let names = names_at(&m.first);
                let widest = names.iter().map(|x| self.tw(&x.1, MARK_PX));
                widest.fold(0., f32::max) + MARK_GAP * k
            });
            self.field_columns(ch.start..ch.start + shown as u32, w, beside)
        } else {
            None
        };
        // As wide as the widest key that is drawn, within reason.
        let key_w = if kv {
            ids.clone()
                .take(shown)
                .filter_map(|j| self.inline(kids(self.m.cells.cell(j))?.start))
                .map(|em| em * self.px(DATA_PX) + 20. * k)
                .fold(104. * k, f32::max)
                .min(w * 0.45)
        } else {
            0.
        };
        for j in ids.take(shown) {
            let row = self.m.cells.cell(j);
            if let Some(columns) = &fields {
                top += self.field_row(j, ctx, columns, x, top, w);
                continue;
            }
            // A map's entry reads across: its key, then its value, or the
            // items of a list. Anything bigger keeps rows of its own.
            if let Some(pair) = kids(row).filter(|r| kv && r.len == 2) {
                if let Some(h) = self.entry(j, pair, ctx, x, top, w, key_w) {
                    top += h;
                    continue;
                }
            }
            let direct = if kv {
                Direct::Pair
            } else if bento {
                Direct::Bento
            } else {
                Direct::None
            };
            let sub = Ctx { direct, ..ctx };
            top += self.place(j, sub, x, top, w);
        }
        if shown < n {
            top += self.more_line(i, x, top, n - shown, ctx.opacity);
        }
        (top - y, mode)
    }
    /// A map's entry on one line, or `None` when it does not fit there.
    #[allow(clippy::too_many_arguments)]
    fn entry(
        &mut self,
        j: u32,
        pair: CellRange,
        ctx: Ctx,
        x: f32,
        y: f32,
        w: f32,
        key_w: f32,
    ) -> Option<f32> {
        let k = self.k;
        let (key, val) = (pair.start, pair.start + 1);
        let compound = |e: &Self, v: u32| {
            let c = e.m.cells.cell(v);
            kids(c).is_some() && record(e.m, c)
        };
        let em = |e: &Self, v: u32| Some(e.inline(v)? * e.px(DATA_PX));
        // Text is cut to its place; a pair is not.
        let key_em = em(self, key)?;
        if compound(self, key) && key_em > key_w - 8. * k {
            return None;
        }
        let (left, room) = (x + key_w, w - key_w);
        let cell = self.m.cells.cell(val);
        let one = em(self, val);
        if one.is_some_and(|v| compound(self, val) && v > room - 8. * k) {
            return None;
        }
        let list = one.is_none();
        let items = kids(cell).unwrap_or_default();
        if list {
            let fits = |v: usize| em(self, v as u32).is_some_and(|v| v + 10. * k <= room);
            if !listlike(self.m, cell) || !items.indices().all(fits) {
                return None;
            }
        }
        let blank = BoxLayout {
            cell: j,
            rect: Rect::default(),
            border: Border::None,
            name_rect: Rect::default(),
            caption: false,
            type_rect: None,
            ty: None,
            value_rect: Rect::default(),
            port: None,
            badge: None,
            children: None,
            char_box: false,
            opacity: ctx.opacity,
            tinted: false,
            clamped: false,
            span: (0, 0),
            index: None,
            hide_head: false,
        };
        let mut height = 24. * k;
        for (v, left, room) in [(key, x, key_w), (val, left, room)] {
            let area = rect(left, y, room, 24. * k);
            if v == val && list {
                height = if items.len == 0 {
                    let at = Point {
                        x: left + 4. * k,
                        y: y + 3. * k,
                    };
                    self.glyph(v, "empty", at, true, ctx.opacity);
                    height
                } else {
                    let columns = MatrixStrip {
                        pitch: self.pitch(items),
                        first: 0,
                        header: false,
                        whole: false,
                        columns: None,
                    };
                    self.strip(v, ctx, items, left, y, room, false, Some(columns))
                };
                let area = rect(left, y, room, height);
                self.out.targets.insert(v, area);
                self.out.boxes.push(BoxLayout {
                    cell: v,
                    rect: area,
                    children: Some((area, ChildrenKind::Grid)),
                    hide_head: true,
                    ..blank
                });
            } else if compound(self, v) {
                self.tile(v, ctx, left + 4. * k, y, None);
                self.out.vertical.remove(&v);
                self.out.targets.insert(v, area);
            } else {
                let span = self.body(v);
                self.out.targets.insert(v, area);
                self.out.boxes.push(BoxLayout {
                    cell: v,
                    rect: area,
                    value_rect: rect(left + 4. * k, y + 3. * k, room - 8. * k, 18. * k),
                    tinted: self.touched(v),
                    span,
                    ..blank
                });
            }
        }
        let mut landed: Vec<u32> = [j, key]
            .into_iter()
            .filter(|v| self.incoming.contains(v))
            .collect();
        if !landed.is_empty() {
            height += self.captions(&landed, x + 4. * k, y + height, w);
            landed.clear();
        }
        if list {
            // The strip wrote the addresses of its own.
            landed.extend(self.incoming.contains(&val).then_some(val))
        } else {
            self.landed(val, &mut landed);
            if landed.iter().any(|&v| v != val) {
                height += crate::connectors::band(self.out.destinations.len(), k);
            }
        }
        height += self.captions(&landed, left, y + height, room);
        let r = rect(x, y, w, height + k);
        self.out.targets.insert(j, r);
        self.out.boxes.push(BoxLayout {
            rect: r,
            border: Border::Bottom,
            children: Some((r, ChildrenKind::Kv)),
            hide_head: true,
            ..blank
        });
        Some(r.height())
    }
    /// A chip on its own line box after block children (`.more-toggle` is
    /// inline-block in a 12 px / 1.5 line): the box is 18.06 px tall at M
    /// and the chip 0.66 px below its top. Returns the line height.
    #[allow(clippy::too_many_arguments)]
    fn more_line(&mut self, i: u32, x: f32, y: f32, count: usize, opacity: f32) -> f32 {
        let label = format!("… {count} more");
        let w = self.chip_w(&label);
        let first = self.out.folded_targets.len();
        if !self.incoming.is_empty() {
            let r = kids(self.m.cells.cell(i)).unwrap();
            for child in r.start + r.len - count as u32..r.start + r.len {
                self.collect_folded(i, child);
            }
        }
        let hits = &self.out.folded_targets[first..];
        let extra = hits.len() as f32 * self.px(16.);
        for (n, &(_, j)) in hits.iter().enumerate() {
            self.out.addresses.push((
                j,
                rect(
                    x + self.px(14.),
                    y + self.px(18. + n as f32 * 16.),
                    self.px(110.),
                    self.px(16.),
                ),
            ));
        }
        let w = if hits.is_empty() {
            w
        } else {
            w.max(self.px(128.))
        };
        let top = y + self.px(0.66);
        self.out.more.push(MoreLayout {
            cell: i,
            rect: Rect {
                left: x + self.px(6.),
                top,
                right: x + self.px(6.) + w,
                bottom: top + self.px(17.4) + extra,
            },
            count,
            opacity,
        });
        self.px(18.06) + extra
    }
    fn collect_folded(&mut self, owner: u32, i: u32) {
        if self.incoming.contains(&i) {
            self.out.folded_targets.push((owner, i));
        }
        if let Some(r) = kids(self.m.cells.cell(i)) {
            for j in r.start..r.start + r.len {
                self.collect_folded(owner, j)
            }
        }
    }

    /// `.frame-cells` of a stack frame or the globals box: column flex,
    /// each top cell with its 6 px bottom margin unless it is the last
    /// child; the internals row after the visible cells. Returns the
    /// bottom of the last element.
    #[allow(clippy::too_many_arguments)]
    fn frame_cells(
        &mut self,
        cells: &[u32],
        internal: &[u32],
        open: bool,
        frame: Option<usize>,
        x: f32,
        y: f32,
        w: f32,
    ) -> (f32, Option<InternalsLayout>) {
        let mut top = y;
        let mut elements = cells.len() + if internal.is_empty() { 0 } else { 1 };
        if open {
            elements += internal.len();
        }
        let mut n = 0;
        let mut put = |e: &mut Self, i: u32, opacity: f32, top: &mut f32| {
            let mut ctx = Ctx::top(Direct::StackTop, frame);
            ctx.opacity = opacity;
            *top += e.place(i, ctx, x, *top, w);
            n += 1;
            if n < elements {
                *top += e.px(6.);
            }
        };
        for &i in cells {
            put(self, i, 1., &mut top);
        }
        let mut row = None;
        if !internal.is_empty() {
            let h = normal_line(TITLE_PX * self.k) + self.px(4.);
            row = Some(InternalsLayout {
                rect: Rect {
                    left: x,
                    top,
                    right: x + w,
                    bottom: top + h,
                },
                count: internal.len(),
                open,
            });
            top += h;
            if open {
                for &i in internal {
                    put(self, i, 0.55, &mut top);
                }
            }
        }
        (top, row)
    }
}

impl Engine<'_, '_> {
    /// `ShapePanel` at (`x`, `y`), `w` wide. Its 12 px text does not scale.
    fn shape_panel(&mut self, spec: &ShapeSpec, x: f32, y: f32, w: f32) -> ShapeLayout {
        let r = |l: f32, t: f32, w: f32, h: f32| Rect {
            left: l,
            top: t,
            right: l + w,
            bottom: t + h,
        };
        let adv = |s: &str, px: f32| advance(s) * px;
        let head = r(x + 1., y + 1., w - 2., SHAPE_HEAD_H);
        let title = r(
            head.left + 6.,
            head.top + 2. + 0.7,
            adv(spec.title, 12.),
            16.,
        );
        let raw_w = adv("raw", 11.) + 14.;
        let raw = r(head.right - 6. - raw_w, head.top + 2., raw_w, 17.4);
        let band = crate::connectors::band(self.out.destinations.len(), self.k);
        let extra = (band - crate::shape::S_V_GAP * spec.zoom).max(0.);
        let level = (crate::shape::SNODE_H + crate::shape::S_V_GAP) * spec.zoom;
        let bottom_pad = band.max(12.);
        let height = spec.canvas.1 + 12. + bottom_pad + (spec.canvas.1 / level).floor() * extra;
        let scroll_h = height.min(SHAPE_SCROLL_MAX.max(SHAPE_SHARE * self.opts.window_h));
        let scroll = r(head.left, head.bottom, w - 2., scroll_h);
        let origin = Point {
            x: scroll.left + 12.,
            y: scroll.top + 12.,
        };
        let detail = spec.detail.as_ref().map(|d| {
            let top = scroll.bottom;
            let title = r(head.left + 6., top + 1. + 6., adv(d.title, 12.), 18.8);
            let close = r(head.right - 6. - 21.2, title.top, 21.2, 18.8);
            let cell_top = title.bottom + 4.;
            self.no_ports = true;
            let h = self.place(
                d.cell,
                Ctx::top(Direct::None, None),
                title.left,
                cell_top,
                w - 2. - 12.,
            );
            self.no_ports = false;
            let steps = r(title.left, cell_top + h + 4., w - 2. - 12., 16.);
            ShapeDetailLayout {
                rect: Rect {
                    left: head.left,
                    top,
                    right: head.right,
                    bottom: steps.bottom + 6.,
                },
                title,
                close,
                steps,
            }
        });
        // Arrows end at the node, not at the detail's copy of its cell.
        let nodes: Vec<_> = spec
            .nodes
            .iter()
            .map(|&(cell, n)| {
                let a = n.translated(Point {
                    x: origin.x,
                    y: origin.y + (n.top / level).floor() * extra,
                });
                self.out.targets.insert(cell, a);
                self.out.vertical.insert(cell);
                let c = self.m.cells.cell(cell);
                if let Some(r) = kids(c).filter(|r| c.kind == Kind::Array && r.len == 1) {
                    self.out.targets.insert(r.start, a);
                    self.out.vertical.insert(r.start);
                    self.out.shape_alias.insert(r.start, cell);
                }
                self.out.id_to_cell.insert(self.m.cells.cell(cell).id, cell);
                (cell, a)
            })
            .collect();
        let bottom = detail.map_or(scroll.bottom, |d| d.rect.bottom) + 1.;
        self.right = self.right.max(x + w);
        ShapeLayout {
            rect: Rect {
                left: x,
                top: y,
                right: x + w,
                bottom,
            },
            head,
            title,
            raw,
            scroll,
            zoom: spec.zoom,
            content: (spec.canvas.0 + 24., height),
            origin,
            nodes,
            detail,
        }
    }
}

impl Engine<'_, '_> {
    /// `DpTablePanel` (`margin: 4px 0`) at (`x`, `y`), `w` wide; returns the
    /// height with its margins. Its 12 px text does not scale.
    fn dp_panel(&mut self, i: u32, spec: &DpSpec, x: f32, y: f32, w: f32) -> f32 {
        let r = |l: f32, t: f32, w: f32, h: f32| Rect {
            left: l,
            top: t,
            right: l + w,
            bottom: t + h,
        };
        let top = y + 4.;
        let (cx, cy, cw) = (x + 1. + 6., top + 1. + 6., w - 2. - 12.);
        // `.dp-header`: flex, gap 8, baseline; chips have a 6 px margin and
        // `raw` an auto one.
        let chip_w = |t: &str| advance(t) * 11. + 14.;
        let name_w = advance(&spec.name) * 12.;
        let items = [
            (name_w, name_w, name_w),
            (
                advance(&spec.mode) * 12.,
                advance(&spec.mode) * 12.,
                min_content(&spec.mode, 12.),
            ),
            (
                chip_w(&spec.heat),
                advance(&spec.heat) * 11.,
                min_content(&spec.heat, 11.) + 14.,
            ),
            (
                chip_w(&spec.show),
                advance(&spec.show) * 11.,
                min_content(&spec.show, 11.) + 14.,
            ),
            (
                chip_w(spec.back),
                chip_w(spec.back) - 14.,
                chip_w(spec.back),
            ),
        ];
        let fixed = 4. * 8. + 2. * 6.;
        let wd = flex_shrink(&items, cw - fixed);
        let free = (cw - fixed - wd.iter().sum::<f32>()).max(0.);
        let mode_lines = wrap_words(&spec.mode, wd[1] + 0.01, 12.);
        let heat_lines = wrap_words(&spec.heat, wd[2] - 14. + 0.01, 11.);
        let show_lines = wrap_words(&spec.show, wd[3] - 14. + 0.01, 11.);
        let chip_h = |n: usize| n as f32 * 15.39 + 2.;
        let mut at = cx;
        let name = r(at, cy, wd[0], 18.);
        at += wd[0] + 8.;
        let mode = r(at, cy, wd[1], 18. * mode_lines.len() as f32);
        at += wd[1] + 8. + 6.;
        let heat = r(at, cy + 1., wd[2], chip_h(heat_lines.len()));
        at += wd[2] + 8. + 6.;
        let show = r(at, cy + 1., wd[3], chip_h(show_lines.len()));
        at += wd[3] + 8. + free;
        let raw = r(at, cy + 1., wd[4], chip_h(1));
        let head_h = [
            name.bottom,
            mode.bottom,
            heat.bottom,
            show.bottom,
            raw.bottom,
        ]
        .into_iter()
        .fold(0., f32::max)
            - cy;
        let pitch = crate::dp::grid_pitch(spec.cols, spec.rows, f32::INFINITY);
        let mut gy = cy + head_h + 4.;
        let mut gx = cx;
        let (mut col_heads, mut row_heads) = (Vec::new(), Vec::new());
        let (mut row_marks, mut col_marks) = (Vec::new(), Vec::new());
        // The lanes of the names beside and above the numbers, there whether
        // or not a name is, so that the table stays put.
        let (mut beside, mut above) = (0., 0.);
        if spec.headers {
            let wide = |t: &str| advance(t) * MARK_PX;
            let rows = names_at(&spec.marks[0]);
            let widest = rows.iter().map(|x| wide(&x.1)).fold(0., f32::max);
            beside = (widest + MARK_GAP).max(DP_MARKS_W);
            // Names too long for their columns go on in a line above.
            let mut ends: Vec<f32> = vec![];
            let mut lined = vec![];
            for (c, text) in names_at(&spec.marks[1]) {
                let w = wide(&text);
                let mid = cx + beside + pitch * (c as f32 + 1.5);
                let left = mid - (w / 2.).min(pitch / 2.);
                let line = ends.iter().position(|&end| end + MARK_GAP <= left);
                let line = line.unwrap_or(ends.len());
                if line == ends.len() {
                    ends.push(0.)
                }
                ends[line] = left + w;
                lined.push((c, line, left, w, text));
            }
            let lines = ends.len().max(1);
            above = lines as f32 * DP_MARK_H;
            col_marks = lined
                .into_iter()
                .map(|(c, line, left, w, text)| {
                    let top = gy + (lines - 1 - line) as f32 * DP_MARK_H;
                    (c, r(left, top, w, DP_MARK_H), text)
                })
                .collect();
            gy += above;
            gx += beside;
            col_heads = (0..spec.cols)
                .map(|c| r(gx + pitch * (c as f32 + 1.), gy, pitch, 18.))
                .collect();
            gy += 18.;
            row_marks = rows
                .into_iter()
                .map(|(k, text)| {
                    let mid = gy + pitch * (k as f32 + 0.5);
                    let left = gx - MARK_GAP - wide(&text);
                    let top = mid - DP_MARK_H / 2.;
                    (k, r(left, top, wide(&text), DP_MARK_H), text)
                })
                .collect();
            row_heads = (0..spec.rows)
                .map(|rw| r(gx, gy + pitch * rw as f32, pitch, pitch))
                .collect();
            gx += pitch;
        }
        let mut grid_bottom = gy + pitch * spec.rows as f32;
        let headed = spec.headers.then(|| {
            let content = (
                beside + pitch * (spec.cols as f32 + 1.),
                above + 18. + pitch * spec.rows as f32,
            );
            let top = gy - 18. - above;
            let view = r(
                cx,
                top,
                content.0.min(cw),
                content.1.min(0.6 * self.opts.window_h),
            );
            grid_bottom = view.bottom;
            (view, content)
        });
        self.right = self.right.max(match headed {
            Some((v, _)) => v.right,
            None => gx + pitch * spec.cols as f32,
        });
        // `.dp-indices`: flex spans `pitch` wide, shrunk to fit.
        let n = spec.indices.len();
        let iw = if n == 0 { 0. } else { pitch.min(cw / n as f32) };
        let indices: Vec<Rect> = (0..n)
            .map(|k| r(cx + iw * k as f32, grid_bottom, iw, 18.))
            .collect();
        let mut bottom = grid_bottom + if n > 0 { 18. } else { 0. };
        let detail = spec.detail.as_ref().map(|spans| {
            // `.dp-detail`: flex-wrap, gap 10, padding 4, a dotted border;
            // a span wider than the line wraps inside it; the × ends it.
            let dtop = bottom + 4.;
            let (lx, ly, lw) = (cx + 1. + 4., dtop + 1. + 4., cw - 2. - 8.);
            let mut out = Vec::new();
            let (mut x, mut y, mut line_h) = (lx, ly, 0f32);
            let mut place = |wid: f32, h: f32| {
                if x > lx && x + wid > lx + lw + 0.01 {
                    y += line_h + 10.;
                    x = lx;
                    line_h = 0.;
                }
                let at = (x, y);
                x += wid + 10.;
                line_h = line_h.max(h);
                at
            };
            for (t, _) in spans {
                let natural = advance(t) * 12.;
                let wid = natural.min(lw);
                let lines = wrap_words(t, wid + 0.01, 12.);
                let (sx, sy) = place(wid, 18. * lines.len() as f32);
                out.push(
                    lines
                        .into_iter()
                        .enumerate()
                        .map(|(k, l)| (r(sx, sy + 18. * k as f32, advance(&l) * 12., 18.), l))
                        .collect(),
                );
            }
            let (_, cyy) = place(21.2, 18.8);
            // `margin-left: auto` puts the × at the line's end.
            let close = r(lx + lw - 21.2, cyy, 21.2, 18.8);
            let rect = Rect {
                left: cx,
                top: dtop,
                right: cx + cw,
                bottom: y + line_h + 4. + 1.,
            };
            bottom = rect.bottom;
            DpDetailLayout {
                rect,
                spans: out,
                close,
            }
        });
        let rect = Rect {
            left: x,
            top,
            right: x + w,
            bottom: bottom + 6. + 1.,
        };
        self.out.targets.insert(i, rect);
        self.out.dp.push(DpLayout {
            cell: i,
            rect,
            name,
            mode,
            mode_lines,
            heat,
            heat_lines,
            show,
            show_lines,
            raw,
            back: spec.back,
            grid: Point { x: gx, y: gy },
            pitch,
            col_heads,
            row_heads,
            row_marks,
            col_marks,
            indices,
            detail,
            headed,
        });
        rect.bottom - y + 4.
    }
}

/// Lays out the memory view `viewport_w` wide at data font `font` px.
pub fn layout_memory(
    m: &VisualMemory,
    font: f32,
    viewport_w: f32,
    opts: &MemoryOptions,
) -> MemoryLayout {
    let k = font / DATA_PX;
    let mut e = Engine {
        m,
        k,
        opts,
        incoming: HashSet::default(),
        lettered: HashSet::default(),
        out: MemoryLayout {
            k,
            ..Default::default()
        },
        right: 0.,
        no_ports: false,
    };
    let expected = m.cells.len().min(65536);
    e.out.boxes.reserve(expected);
    e.out.targets.reserve(expected);
    e.out.id_to_cell.reserve(expected);
    for (fi, range) in m
        .frames
        .iter()
        .enumerate()
        .map(|(i, f)| (Some(i), f.cells))
        .chain([(None, m.heap), (None, m.globals)])
    {
        for j in range.indices() {
            // Nobody sees the end of an arrow from a variable not shown.
            let hidden = m.cells.cell(j as u32).internal == Some(true)
                && !fi.is_some_and(|f| (opts.internals)(f) && opts.show_internals);
            e.index(j as u32, fi, !hidden);
        }
    }
    for link in &m.links {
        if let (Some(&i), Some(&j)) = (
            e.out.id_to_cell.get(&link.from_id),
            e.out.id_to_cell.get(&link.to_id),
        ) {
            if m.cells.cell(i).pointer == PointerState::None {
                e.out.destinations.insert(i, j);
                e.incoming.insert(j);
            }
        }
    }
    for &j in &e.incoming {
        let Some(&s) = e.out.parents.get(&j) else {
            continue;
        };
        if is_string(m, m.cells.cell(s)) {
            e.lettered.insert(s);
            // The others of a list open with it.
            let p = e.out.parents.get(&s);
            e.lettered
                .extend(p.filter(|&&p| listlike(m, m.cells.cell(p))));
        }
    }
    let mut peek = HashSet::default();
    for (&i, &j) in &e.out.destinations {
        // Include 'this' so its target already has a visible address
        // when the learner selects it. Only the arrow is initially hidden.
        if e.out
            .frame_of
            .get(&i)
            .is_none_or(|&f| f + 1 == m.frames.len() || (opts.caller_open)(f))
        {
            let mut root = j;
            while let Some(&p) = e.out.parents.get(&root) {
                root = p;
            }
            peek.insert(root);
        }
    }
    let px = |v: f32| v * k;
    // `.panes`: the stack pane (its share, with a dotted right border),
    // the 6 px divider, the heap pane.
    e.out.ended = opts.ended;
    let empty = m.heap.len == 0 && opts.shapes.is_empty() && opts.shapes_off.is_empty();
    if empty {
        e.out.heap_note = heap_note(m, opts.ended);
    } else if opts.ended {
        let left = m.heap_use.live.saturating_sub(m.heap_use.inlined);
        if left > 0 {
            e.out.heap_note = leaked(left);
        }
    }
    let width = if empty {
        viewport_w.max(px(230.))
    } else {
        viewport_w.max(px(450.) + shell::DIVIDER)
    };
    let panes = shell::columns(0., width, opts.split.clamp(0.2, 0.8));
    let (stack_w, heap_x) = if empty {
        (width, width)
    } else {
        let left = panes
            .left
            .clamp(px(210.), width - px(210.) - shell::DIVIDER);
        (left, left + shell::DIVIDER)
    };
    let heap_w = width - heap_x;
    // Beside `HEAP`, whose letters are spaced, with a gap between the two.
    let word = advance("HEAP") * TITLE_PX + 4. * TITLE_SPACING + 12.;
    if !empty && px(advance(&e.out.heap_note) * TITLE_PX + word) > heap_w - px(20.) {
        e.out.heap_note = match m.heap_use.live.saturating_sub(m.heap_use.inlined) {
            1 => "1 block never freed".into(),
            n => format!("{n} blocks never freed"),
        };
    }
    let title_h = px(TITLE_PX * 1.5);
    let content_top = px(10.) + title_h + px(10.);

    // The stack pane: the globals box, then one box per call frame.
    let fx = px(10.);
    let gutter = if e.out.destinations.is_empty()
        && !m
            .cells
            .all_cells()
            .iter()
            .any(|c| c.kind == Kind::Reference || !c.pointer_type.is_empty())
    {
        0.
    } else {
        px(36.)
    };
    let fw = stack_w - px(20.) - gutter;
    let header_h = px(4. + TITLE_PX * 1.5 + 4. + 1.);
    let mut y = content_top;
    let mut boxes: Vec<(Option<usize>, Vec<u32>, Vec<u32>)> = Vec::new();
    if m.globals.len > 0 {
        boxes.push((
            None,
            m.globals.indices().map(|j| j as u32).collect(),
            Vec::new(),
        ));
    }
    for (fi, f) in m.frames.iter().enumerate() {
        let (mut vis, mut int) = (Vec::new(), Vec::new());
        for j in f.cells.indices() {
            if m.cells.cell(j as u32).internal == Some(true) && !peek.contains(&(j as u32)) {
                int.push(j as u32)
            } else {
                vis.push(j as u32)
            }
        }
        boxes.push((Some(fi), vis, int));
    }
    for (n, (frame, mut vis, mut int)) in boxes.into_iter().rev().enumerate() {
        let folded = frame.is_some_and(|f| f + 1 < m.frames.len() && !(opts.caller_open)(f));
        if folded {
            vis.clear();
            int.clear();
        }
        let only_title = folded && vis.is_empty();
        if n > 0 {
            y += px(10.);
        }
        let (near, far) = opts.skipped;
        let gap = if n == 1 && near > 0 {
            Some((
                opts.page.saturating_sub(1),
                format!("↑ {near} newer callers"),
            ))
        } else if frame == Some(0) && far > 0 {
            Some((opts.page + 1, format!("↓ {far} older callers")))
        } else {
            None
        };
        if let Some((page, label)) = gap {
            e.out.pages.push((rect(fx, y, fw, px(22.)), page, label));
            y += px(28.);
        }
        if !opts.show_internals {
            int.clear();
        }
        let open = frame.is_some_and(|f| (opts.internals)(f));
        let cells_top = y + px(1.) + header_h + px(4.);
        let (bottom, internals) = e.frame_cells(
            &vis,
            &int,
            open,
            frame,
            fx + px(1. + 8.),
            cells_top,
            fw - px(2. + 16.),
        );
        let rect = Rect {
            left: fx,
            top: y,
            right: fx + fw,
            bottom: if only_title {
                y + header_h + px(1.)
            } else {
                bottom + px(5.)
            },
        };
        e.out.frames.push(FrameLayout {
            rect,
            title_rect: Rect {
                left: fx + px(1.),
                top: y + px(1.),
                right: fx + fw - px(1.),
                bottom: y + px(1.) + header_h,
            },
            frame,
            folded,
            active: frame.is_some() && frame == m.frames.len().checked_sub(1),
            internals,
        });
        y = rect.bottom;
    }
    let stack_bottom = if e.out.frames.is_empty() {
        content_top + px(10.)
    } else {
        y + px(10.)
    };

    // The heap pane: shape panels (8 px apart), then its `.frame-cells`
    // (4 px 8 px padding) of the plain cells no shape drew.
    let mut hy = content_top;
    let heap_left = heap_x + gutter;
    let heap_w = heap_w - gutter;
    for spec in opts.shapes {
        let panel = e.shape_panel(spec, heap_left + px(10.), hy, heap_w - px(20.));
        hy = panel.rect.bottom + 8.;
        e.out.shapes.push(panel);
    }
    if !opts.shapes_off.is_empty() {
        let h = normal_line(TITLE_PX * k) + px(4.);
        e.out.shapes_off = Some(Rect {
            left: heap_x + px(10.),
            top: hy,
            right: heap_x + px(10.) + advance(opts.shapes_off) * TITLE_PX * k,
            bottom: hy + h,
        });
        hy += h;
    }
    let hx = heap_left + px(10. + 8.);
    let hw = heap_w - px(20. + 16.);
    hy += px(4.);
    for j in m.heap.indices() {
        let j = j as u32;
        let c = m.cells.cell(j);
        let wrapper = c.kind == Kind::Array
            && kids(c).is_some_and(|r| r.indices().all(|k| (opts.consumed)(k as u32)));
        if (opts.consumed)(j) || wrapper {
            e.out.heap_hidden.insert(j);
            continue;
        }
        hy += e.place(j, Ctx::top(Direct::None, None), hx, hy, hw);
    }
    let heap_bottom = hy + px(4.) + px(10.);

    let height = stack_bottom.max(heap_bottom);
    e.out.stack = SectionLayout {
        rect: Rect {
            left: 0.,
            top: 0.,
            right: stack_w,
            bottom: height,
        },
        title_rect: Rect {
            left: px(10.),
            top: px(10.),
            right: stack_w - px(10.) - px(1.),
            bottom: px(10.) + title_h,
        },
    };
    e.out.heap = SectionLayout {
        rect: Rect {
            left: heap_x,
            top: 0.,
            right: width,
            bottom: height,
        },
        title_rect: Rect {
            left: heap_x + px(10.),
            top: px(10.),
            right: width - px(10.),
            bottom: px(10.) + title_h,
        },
    };
    e.out.divider = Rect {
        left: stack_w,
        top: 0.,
        right: heap_x,
        bottom: height,
    };
    // Hidden targets retain their own logical ids. Walk only their
    // ancestor chains to find the nearest visible disclosure control.
    let more: HashMap<_, _> = e.out.more.iter().map(|r| (r.cell, r.rect)).collect();
    let hidden: Vec<u32> = e
        .incoming
        .iter()
        .copied()
        .filter(|j| !e.out.targets.contains_key(j))
        .collect();
    let mut found = Vec::with_capacity(hidden.len());
    for j in hidden {
        let mut root = j;
        let mut hit = None;
        while let Some(&p) = e.out.parents.get(&root) {
            root = p;
            // Or what is drawn of it: a closed string, a table.
            if let Some(&r) = more.get(&p).or_else(|| e.out.targets.get(&p)) {
                hit = Some(r);
                break;
            }
        }
        if hit.is_none() {
            if let Some(&f) = e.out.frame_of.get(&root) {
                hit = e
                    .out
                    .frames
                    .iter()
                    .find(|fr| fr.frame == Some(f))
                    .map(|fr| {
                        fr.internals
                            .filter(|_| m.cells.cell(root).internal == Some(true))
                            .map_or(fr.title_rect, |r| r.rect)
                    });
            }
        }
        found.extend(hit.map(|r| (j, r)));
    }
    e.out.targets.extend(found);
    // An element drawn as a row of its own has the names by its own.
    if !opts.marks.is_empty() {
        let marked: HashSet<u32> = e.out.marks.iter().map(|x| x.cell).collect();
        let boxes: HashMap<u32, usize> = (0..e.out.boxes.len())
            .map(|b| (e.out.boxes[b].cell, b))
            .collect();
        for mark in opts.marks {
            let rows = kids(m.cells.cell(mark.array)).unwrap_or_default();
            for (i, text) in names_at(&mark.first) {
                let cell = rows.start + i as u32;
                let Some(b) = boxes.get(&cell).map(|&b| &e.out.boxes[b]) else {
                    continue;
                };
                let name = e.tw(m.cells.get(m.cells.cell(cell).name), DATA_PX);
                let at = Rect {
                    left: b.name_rect.left + name + px(MARK_GAP),
                    right: b.name_rect.left + name + px(MARK_GAP) + e.tw(&text, MARK_PX),
                    ..b.name_rect
                };
                let v = b.value_rect;
                let beside = v.top < at.bottom && at.top < v.bottom;
                if marked.contains(&cell) || b.index.is_some() || beside && at.right > v.left {
                    continue;
                }
                let mark = MarkLayout {
                    cell,
                    text,
                    rect: at,
                };
                e.out.marks.push(mark)
            }
        }
    }
    e.out.content_size = (width.max(e.right), height);
    e.out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_value_breaks_between_words() {
        let lines = |t, per| super::value_lines(t, per).collect::<Vec<_>>();
        assert_eq!(
            lines("queue<TreeNode*>, 2 items, front to back", 20),
            ["queue<TreeNode*>, 2", "items, front to back"]
        );
        assert_eq!(lines("vector<int>, 7 items", 20), ["vector<int>, 7 items"]);
        assert_eq!(
            lines("vector<int>, 7 items", 19),
            ["vector<int>, 7", "items"]
        );
        // A word longer than the line is cut.
        assert_eq!(lines("abcdefgh ij", 5), ["abcde", "fgh", "ij"]);
        assert_eq!(lines("", 5), [""]);
    }
    #[test]
    fn wrap_breaks_after_spaces_only() {
        let t = "__normal_iterator<int*, std::vector<int, std::allocator<int> > >";
        let lines = wrap_lines(t, 290., 10.);
        assert_eq!(lines.len(), 2);
        assert_eq!(&t[lines[1].clone()], "std::allocator<int> > >");
        assert_eq!(wrap_lines(&"x".repeat(50), 30., 12.).len(), 1);
    }
}
