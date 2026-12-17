//! The memory view's geometry: the site's `.memory` box model
//! (legacy-web `index.css`, `viz/MemoryView.tsx`, `viz/MemoryCell.tsx`) as
//! pure layout.
//!
//! Every length is the site's CSS pixel value at font M (12 px data text)
//! times `k = font / 12`, so the S/M/L setting scales the whole view
//! consistently. Text is JetBrains Mono, whose every glyph advances 0.6 em
//! (the `⇄` of the chips comes from a fallback face a hair wider).
use crate::{shell, Point, Rect};
use engine::fxhash::FxHashMap as HashMap;
use engine::fxhash::FxHashSet as HashSet;
use engine::model::{Cell, Kind, Str, VisualMemory};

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
    /// `⇄ chars` (off) or `⇄ string` (on, `.is-on`).
    CharView(bool),
    /// `⇄ tree` on a priority_queue.
    Tree,
    /// `⇄ dp`: promote a tracked array/vector/map to a DP table.
    Dp,
    /// The desktop's demote chip on a detected table (the site draws the
    /// table itself, with its own raw chip).
    Raw,
}
impl Chip {
    pub fn text(self) -> &'static str {
        match self {
            Chip::CharView(false) => "⇄ chars",
            Chip::CharView(true) => "⇄ string",
            Chip::Tree => "⇄ tree",
            Chip::Dp => "⇄ dp",
            Chip::Raw => "raw",
        }
    }
    /// `.is-on`: blue text and border.
    pub fn on(self) -> bool {
        matches!(self, Chip::CharView(true))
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
    /// `Some(on)` for a cell with a char-view toggle.
    pub char_view: &'a dyn Fn(u32) -> Option<bool>,
    pub dp: &'a dyn Fn(u32) -> Option<DpChip>,
    /// Whether the cell's "… N more" / "show N chars" was clicked open.
    pub expanded: &'a dyn Fn(u32) -> bool,
    /// Whether frame `i`'s internals toggle is open.
    pub internals: &'a dyn Fn(usize) -> bool,
    /// `changedIds` (a leaf whose value changed since the previous step).
    pub changed: &'a dyn Fn(u32) -> bool,
    /// Confirmed shapes, drawn at the top of the heap pane (`ShapePanel`).
    pub shapes: &'a [ShapeSpec<'a>],
    /// A heap cell a shape drew as a node (`filterConsumedHeap`).
    pub consumed: &'a dyn Fn(u32) -> bool,
    /// "▸ shape view off for T, U — restore" (empty: no row).
    pub shapes_off: &'a str,
    /// "▸ DP view off for x, y — restore" under the frames (empty: no row).
    pub dp_off: &'a str,
    /// A promoted DP table drawn in place of the cell (`DpTablePanel`).
    pub dp_table: &'a dyn Fn(u32) -> Option<DpSpec>,
    /// The window's height, for `.dp-headed { max-height: 60vh }`.
    pub window_h: f32,
}

/// What a `.dp-panel` shows, for its layout.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DpSpec {
    pub name: String,
    pub mode: String,
    pub heat: String,
    pub show: String,
    pub rows: usize,
    pub cols: usize,
    /// A 2D table that is not keyed: row and column headers.
    pub headers: bool,
    /// A 1D table's `.dp-indices` labels.
    pub indices: Vec<String>,
    /// `.dp-detail`'s spans (text, bold), before its ×.
    pub detail: Option<Vec<(String, bool)>>,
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
    /// Cell (0, 0)'s top-left.
    pub grid: Point,
    pub pitch: f32,
    pub col_heads: Vec<Rect>,
    pub row_heads: Vec<Rect>,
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
impl Default for MemoryOptions<'_> {
    fn default() -> Self {
        MemoryOptions {
            split: 0.5,
            char_view: &|_| None,
            dp: &|_| None,
            expanded: &|_| false,
            internals: &|_| false,
            changed: &|_| false,
            shapes: &[],
            consumed: &|_| false,
            shapes_off: "",
            dp_off: "",
            dp_table: &|_| None,
            window_h: f32::INFINITY,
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
    StringCollapsed,
}
impl ChildrenKind {
    /// Whether the box draws `.cell-children`'s dotted left rule.
    pub fn rule(self) -> bool {
        matches!(
            self,
            ChildrenKind::Linear | ChildrenKind::Default | ChildrenKind::StringCollapsed
        )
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

/// A "… N more" or "show N chars" chip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MoreLayout {
    pub cell: u32,
    pub rect: Rect,
    pub count: usize,
    pub chars: bool,
    /// The owning box's opacity.
    pub opacity: f32,
}
impl MoreLayout {
    pub fn text(&self) -> String {
        if self.chars {
            format!("show {} chars", self.count)
        } else {
            format!("… {} more", self.count)
        }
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
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SectionLayout {
    pub rect: Rect,
    pub title_rect: Rect,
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
    pub internals: Option<InternalsLayout>,
}

#[derive(Debug, Clone, Default)]
pub struct MemoryLayout {
    /// `k = font / 12`.
    pub k: f32,
    pub stack: SectionLayout,
    pub heap: SectionLayout,
    /// `.panes > .divider`.
    pub divider: Rect,
    pub frames: Vec<FrameLayout>,
    pub boxes: Vec<BoxLayout>,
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
    /// The "DP view off — restore" row after the frames (same style).
    pub dp_off: Option<Rect>,
    /// Top-level heap cells left out because a shape drew them.
    pub heap_hidden: HashSet<u32>,
}
impl MemoryLayout {
    /// Whether arrows from `cell` are drawn inactive: it sits in a call
    /// frame other than the innermost (`dimmedLinkSources`).
    pub fn dimmed(&self, cell: u32) -> bool {
        let active = self.frames.iter().filter_map(|f| f.frame).max();
        self.frame_of.get(&cell).is_some_and(|f| Some(*f) != active)
    }
}

/// The cascade context of a cell: which of the site's `.cell` rules match.
#[derive(Clone, Copy)]
struct Ctx {
    in_grid: bool,
    in_kv: bool,
    in_matrix: bool,
    direct: Direct,
    force_linear: bool,
    opacity: f32,
    frame: Option<usize>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Direct {
    None,
    StackTop,
    Bento,
    Slice,
}
impl Ctx {
    fn top(direct: Direct, frame: Option<usize>) -> Self {
        Ctx {
            in_grid: false,
            in_kv: false,
            in_matrix: false,
            direct,
            force_linear: false,
            opacity: 1.,
            frame,
        }
    }
    fn child(self, direct: Direct) -> Self {
        Ctx {
            direct,
            force_linear: false,
            ..self
        }
    }
}

#[derive(Clone, Copy)]
struct BoxStyle {
    border: Border,
    pad_x: f32,
    pad_y: f32,
    caption: bool,
}
/// The `.cell` rules in cascade order. Specificity (0,3,0), in source order:
/// `.stack-pane .frame-cells > .cell`, `.cell-children.grid .cell`,
/// `.cell-children.kv .cell` (bottom only), `.cell-children.bento > .cell`;
/// then (0,2,0): `.matrix .cell`, `.matrix-slices > .cell`; then `.cell`.
fn style(ctx: Ctx) -> BoxStyle {
    let mut sides: Option<bool> = None;
    let mut bottom: Option<bool> = None;
    let mut pad: Option<(f32, f32)> = None;
    if ctx.direct == Direct::StackTop {
        (sides, bottom, pad) = (Some(true), Some(true), Some((6., 8.)));
    }
    if ctx.in_grid {
        (sides, bottom, pad) = (Some(true), Some(true), Some((2., 6.)));
    }
    if ctx.in_kv {
        bottom = Some(true);
    }
    if ctx.direct == Direct::Bento {
        (sides, bottom, pad) = (Some(true), Some(true), Some((2., 6.)));
    }
    let (mut low_sides, mut low_pad) = (None, None);
    if ctx.in_matrix {
        (low_sides, low_pad) = (Some(true), Some((2., 6.)));
    }
    if ctx.direct == Direct::Slice {
        (low_sides, low_pad) = (Some(true), Some((4., 6.)));
    }
    let sides = sides.or(low_sides).unwrap_or(false);
    let bottom = bottom.or(low_sides).unwrap_or(false);
    let (pad_y, pad_x) = pad.or(low_pad).unwrap_or((4., 2.));
    BoxStyle {
        border: if sides {
            Border::All
        } else if bottom {
            Border::Bottom
        } else {
            Border::None
        },
        pad_x,
        pad_y,
        caption: ctx.direct == Direct::Bento,
    }
}

#[derive(Clone, Copy, Debug)]
enum Margin {
    Px(f32),
    Auto,
}
#[derive(Clone, Copy, Debug)]
struct FlexItem {
    max: f32,
    min: f32,
    margin: Margin,
}
#[derive(Clone, Copy, Debug)]
struct Placed {
    x: f32,
    w: f32,
    line: usize,
}
/// `display: flex; flex-wrap: wrap` along the main axis: lines filled while
/// the items' max-content sizes and gaps fit, a lone oversized item shrunk
/// to the line (never below its min-content), then each line's free space
/// shared by its auto margins. Offsets from the container's left edge.
fn flex_row(items: &[FlexItem], width: f32, gap: f32) -> (Vec<Placed>, usize) {
    let margin = |m: Margin| match m {
        Margin::Px(v) => v,
        Margin::Auto => 0.,
    };
    let mut placed = Vec::with_capacity(items.len());
    let mut line_start = 0;
    let mut used = 0.;
    let mut line = 0;
    let finish = |placed: &mut Vec<Placed>, from: usize, to: usize| {
        let n = to - from;
        if n == 0 {
            return;
        }
        let mut widths: Vec<f32> = items[from..to].iter().map(|i| i.max).collect();
        let total = |ws: &[f32]| -> f32 {
            ws.iter()
                .zip(&items[from..to])
                .map(|(w, i)| w + margin(i.margin))
                .sum::<f32>()
                + gap * (n - 1) as f32
        };
        if total(&widths) > width && n == 1 {
            widths[0] = (width - margin(items[from].margin)).max(items[from].min);
        }
        let free = (width - total(&widths)).max(0.);
        let autos = items[from..to]
            .iter()
            .filter(|i| matches!(i.margin, Margin::Auto))
            .count();
        let share = if autos > 0 { free / autos as f32 } else { 0. };
        let mut x = 0.;
        for (k, i) in items[from..to].iter().enumerate() {
            if k > 0 {
                x += gap;
            }
            x += match i.margin {
                Margin::Px(v) => v,
                Margin::Auto => share,
            };
            let line = placed
                .last()
                .map_or(0, |p: &Placed| if k == 0 { p.line + 1 } else { p.line });
            placed.push(Placed {
                x,
                w: widths[k],
                line,
            });
            x += widths[k];
        }
    };
    for (idx, item) in items.iter().enumerate() {
        let outer = item.max + margin(item.margin);
        if idx > line_start && used + gap + outer > width + 0.01 {
            finish(&mut placed, line_start, idx);
            line_start = idx;
            used = outer;
            line += 1;
        } else {
            used += if idx > line_start { gap } else { 0. } + outer;
        }
    }
    finish(&mut placed, line_start, items.len());
    (placed, if items.is_empty() { 0 } else { line + 1 })
}
/// Cross-axis placement of [`flex_row`]'s lines: each line as tall as its
/// tallest item, `gap` between lines. Returns each item's (y, h) from the
/// container top and the container height. `stretch` sizes every item to
/// its line (`align-items: stretch`); otherwise they are centred.
fn flex_lines(
    placed: &[Placed],
    heights: &[f32],
    gap: f32,
    stretch: bool,
) -> (Vec<(f32, f32)>, f32) {
    let lines = placed.last().map_or(0, |p| p.line + 1);
    let mut line_h = vec![0f32; lines];
    for (p, h) in placed.iter().zip(heights) {
        line_h[p.line] = line_h[p.line].max(*h);
    }
    let mut tops = Vec::with_capacity(lines);
    let mut y = 0.;
    for (i, h) in line_h.iter().enumerate() {
        if i > 0 {
            y += gap;
        }
        tops.push(y);
        y += h;
    }
    let out = placed
        .iter()
        .zip(heights)
        .map(|(p, h)| {
            let lh = line_h[p.line];
            if stretch {
                (tops[p.line], lh)
            } else {
                (tops[p.line] + (lh - h) / 2., *h)
            }
        })
        .collect();
    (out, y)
}

/// Lengths of the layout's output lists at one moment.
#[derive(Clone, Copy)]
struct Mark {
    boxes: usize,
    chips: usize,
    more: usize,
    unresolved: usize,
}

struct Engine<'a, 'o> {
    m: &'a VisualMemory,
    k: f32,
    opts: &'o MemoryOptions<'o>,
    measured: Vec<Option<(f32, f32)>>,
    depth: Vec<Option<u8>>,
    out: MemoryLayout,
    right: f32,
    /// `MemoryCell noPorts` inside `.shape-detail`, whose
    /// `line-height: normal` replaces the memory view's 1.5.
    no_ports: bool,
}

fn text(m: &VisualMemory, s: Str) -> &str {
    m.cells.get(s)
}
fn kids(c: &Cell) -> Option<engine::model::CellRange> {
    c.children.filter(|r| r.len > 0)
}
fn container<'a>(m: &'a VisualMemory, c: &Cell) -> &'a str {
    c.container_kind.map(|k| text(m, k)).unwrap_or("")
}
fn indexed(c: &Cell) -> bool {
    matches!(c.kind, Kind::Array | Kind::Container)
}
/// `isBentoCell`.
fn bento(m: &VisualMemory, c: &Cell) -> bool {
    c.kind == Kind::Struct
        || (c.kind == Kind::Container && matches!(container(m, c), "pair" | "tuple"))
}

/// The value text as the site renders `.cell-value`: the display value,
/// then a space and the italic note.
pub fn value_text(m: &VisualMemory, c: &Cell) -> (String, usize) {
    let v = text(m, c.display_value);
    let n = v.chars().count();
    match c.note.map(|n| text(m, n)).filter(|n| !n.is_empty()) {
        Some(note) => (format!("{v} {note}"), n),
        None => (v.to_owned(), n),
    }
}

impl Engine<'_, '_> {
    fn px(&self, v: f32) -> f32 {
        v * self.k
    }
    /// A line box at `font` px: 1.5 in the memory view, `normal` in a
    /// shape's detail.
    fn line(&self, font: f32) -> f32 {
        if self.no_ports {
            normal_line(font * self.k)
        } else {
            self.px(font * 1.5)
        }
    }
    fn tw(&self, s: &str, px: f32) -> f32 {
        advance(s) * px * self.k
    }
    fn longest_word(&self, s: &str, px: f32) -> f32 {
        s.split(' ').map(|w| self.tw(w, px)).fold(0., f32::max)
    }
    /// `collectionDepth`.
    fn collection_depth(&mut self, i: u32) -> u8 {
        if let Some(d) = self.depth[i as usize] {
            return d;
        }
        let c = self.m.cells.cell(i);
        let d = if !indexed(c) {
            0
        } else {
            match kids(c) {
                None => 1,
                Some(r) => {
                    let nested = r
                        .indices()
                        .map(|j| self.collection_depth(j as u32))
                        .filter(|d| *d > 0)
                        .max();
                    nested.map_or(1, |d| d.saturating_add(1))
                }
            }
        };
        self.depth[i as usize] = Some(d);
        d
    }
    /// `gridShape`: rows x cols of a rectangular 2-D collection.
    fn grid_cols(&mut self, i: u32) -> Option<usize> {
        if self.collection_depth(i) != 2 {
            return None;
        }
        let rows = kids(self.m.cells.cell(i))?;
        if rows.len < 2 {
            return None;
        }
        let cells = &self.m.cells;
        if !rows.indices().all(|r| indexed(cells.cell(r as u32))) {
            return None;
        }
        let count = |r: usize| cells.cell(r as u32).children.map_or(0, |c| c.len as usize);
        let cols = count(rows.start as usize);
        (cols > 0 && rows.indices().all(|r| count(r) == cols)).then_some(cols)
    }
    /// `Children`: the layout, the children shown and the hidden count.
    fn children_mode(&mut self, i: u32, ctx: Ctx) -> Option<(ChildrenKind, usize, usize, bool)> {
        let c = *self.m.cells.cell(i);
        let all = kids(&c)?;
        let n = all.len as usize;
        let depth = self.collection_depth(i);
        let linear = ctx.force_linear || depth >= 4;
        if bento(self.m, &c) && !linear {
            return Some((ChildrenKind::Bento, n, 0, false));
        }
        let kind = container(self.m, &c);
        let kv = c.placeholders != Some(true)
            && matches!(
                kind,
                "map" | "unordered_map" | "multimap" | "unordered_multimap"
            );
        if !linear && !kv && self.grid_cols(i).is_some() {
            return Some((ChildrenKind::Matrix, n, 0, false));
        }
        let expanded = (self.opts.expanded)(i);
        let shown = if expanded { n } else { n.min(COLLAPSE_AT) };
        if kind == "string" {
            let marked = all.indices().any(|j| (self.opts.changed)(j as u32));
            return Some(if n > COLLAPSE_AT && !expanded && !marked {
                (ChildrenKind::StringCollapsed, 0, n, false)
            } else {
                (ChildrenKind::StringChars, n, 0, false)
            });
        }
        if depth == 3 && !linear {
            return Some((ChildrenKind::Slices, shown, n - shown, false));
        }
        let grid = !linear && !kv && indexed(&c);
        Some((
            if kv {
                ChildrenKind::Kv
            } else if grid {
                ChildrenKind::Grid
            } else if linear {
                ChildrenKind::Linear
            } else {
                ChildrenKind::Default
            },
            shown,
            n - shown,
            linear,
        ))
    }

    fn chips_of(&self, i: u32) -> (Option<String>, Vec<Chip>) {
        let c = self.m.cells.cell(i);
        let mut chips = Vec::new();
        if let Some(on) = (self.opts.char_view)(i) {
            chips.push(Chip::CharView(on));
        }
        let pq = container(self.m, c) == "priority_queue";
        let badge = pq.then(|| {
            match c.heap_kind {
                Some(engine::model::HeapKind::Min) => "min-heap",
                Some(engine::model::HeapKind::Max) => "max-heap",
                _ => "heap",
            }
            .to_owned()
        });
        if pq {
            chips.push(Chip::Tree);
        }
        let promotable = c.kind == Kind::Array
            || matches!(container(self.m, c), "vector" | "map" | "unordered_map");
        if promotable {
            match (self.opts.dp)(i) {
                Some(DpChip::Promote) => chips.push(Chip::Dp),
                Some(DpChip::Demote) => chips.push(Chip::Raw),
                None => {}
            }
        }
        (badge, chips)
    }

    /// The `.cell-head` flex items: name, type, value, chips and badge.
    fn head_items(&self, i: u32, st: BoxStyle) -> (Vec<FlexItem>, HeadParts) {
        let m = self.m;
        let c = m.cells.cell(i);
        let name = text(m, c.name);
        let name_px = if st.caption { CAPTION_PX } else { DATA_PX };
        let mut items = vec![FlexItem {
            max: self.tw(name, name_px),
            min: self.longest_word(name, name_px),
            margin: Margin::Px(0.),
        }];
        let ty =
            c.ty.map(|t| text(m, t))
                .filter(|_| !matches!(c.kind, Kind::Array | Kind::Container));
        if let Some(ty) = ty {
            items.push(FlexItem {
                max: self.tw(ty, TYPE_PX) + self.px(10.),
                min: self.longest_word(ty, TYPE_PX) + self.px(10.),
                margin: Margin::Px(0.),
            });
        }
        let (value, _) = value_text(m, c);
        let port = c.kind == Kind::Reference && !self.no_ports;
        let port_w = if port { self.px(15.) } else { 0. };
        items.push(FlexItem {
            max: self.tw(&value, DATA_PX) + port_w,
            min: self.longest_word(&value, DATA_PX).max(port_w),
            margin: Margin::Auto,
        });
        let (badge, chips) = self.chips_of(i);
        let mut order = Vec::new();
        for (n, chip) in chips.iter().enumerate() {
            // The badge sits between the char-view chip and the tree chip.
            if *chip == Chip::Tree {
                if let Some(b) = &badge {
                    let w = self.tw(b, BADGE_PX) + self.px(10.);
                    items.push(FlexItem {
                        max: w,
                        min: w,
                        margin: Margin::Px(self.px(6.)),
                    });
                    order.push(None);
                }
            }
            let w = self.tw(chip.text(), CHIP_PX) + self.px(14.);
            items.push(FlexItem {
                max: w,
                min: w,
                margin: if n + 1 == chips.len() {
                    Margin::Auto
                } else {
                    Margin::Px(self.px(6.))
                },
            });
            order.push(Some(*chip));
        }
        (
            items,
            HeadParts {
                has_type: ty.is_some(),
                value,
                port,
                trailing: order,
            },
        )
    }

    /// Max- and min-content border-box widths of cell `i` in `ctx`.
    fn measure(&mut self, i: u32, ctx: Ctx) -> (f32, f32) {
        if let Some(m) = self.measured[i as usize] {
            return m;
        }
        let st = style(ctx);
        let frame = 2. * self.px(st.pad_x)
            + if st.border == Border::All {
                self.px(2.)
            } else {
                0.
            };
        let (items, _) = self.head_items(i, st);
        let gap = self.px(8.);
        let margin = |m: Margin| match m {
            Margin::Px(v) => v,
            Margin::Auto => 0.,
        };
        let head_max = items.iter().map(|i| i.max + margin(i.margin)).sum::<f32>()
            + gap * (items.len().saturating_sub(1)) as f32;
        let head_min = items
            .iter()
            .map(|i| i.min + margin(i.margin))
            .fold(0., f32::max);
        let (kmax, kmin) = match self.children_mode(i, ctx) {
            None => (0., 0.),
            Some((mode, shown, hidden, linear)) => {
                self.measure_children(i, ctx, mode, shown, hidden, linear)
            }
        };
        let r = (head_max.max(kmax) + frame, head_min.max(kmin) + frame);
        self.measured[i as usize] = Some(r);
        r
    }

    fn child_ctx(ctx: Ctx, mode: ChildrenKind, linear: bool) -> Ctx {
        let mut c = ctx.child(match mode {
            ChildrenKind::Bento => Direct::Bento,
            ChildrenKind::Slices => Direct::Slice,
            _ => Direct::None,
        });
        match mode {
            ChildrenKind::Grid => c.in_grid = true,
            ChildrenKind::Kv => c.in_kv = true,
            ChildrenKind::Matrix => c.in_matrix = true,
            _ => {}
        }
        c.force_linear = linear
            && !matches!(
                mode,
                ChildrenKind::Bento | ChildrenKind::Matrix | ChildrenKind::Slices
            );
        c
    }

    fn chip_w(&self, s: &str) -> f32 {
        self.tw(s, CHIP_PX) + self.px(14.)
    }
    fn char_w(&self, s: &str) -> f32 {
        (self.tw(s, DATA_PX) + self.px(14.)).max(self.px(19.2 + 2.))
    }

    fn measure_children(
        &mut self,
        i: u32,
        ctx: Ctx,
        mode: ChildrenKind,
        shown: usize,
        hidden: usize,
        linear: bool,
    ) -> (f32, f32) {
        let c = *self.m.cells.cell(i);
        let all = kids(&c).unwrap_or_default();
        let cctx = Self::child_ctx(ctx, mode, linear);
        let more = if hidden > 0 {
            self.chip_w(&format!("… {hidden} more")) + self.px(6.)
        } else {
            0.
        };
        let ids: Vec<u32> = all.indices().take(shown).map(|j| j as u32).collect();
        match mode {
            ChildrenKind::StringCollapsed => {
                let w = self.chip_w(&format!("show {hidden} chars")) + self.px(6. + 9.);
                (w, w)
            }
            ChildrenKind::StringChars => {
                let ws: Vec<f32> = ids
                    .iter()
                    .map(|&j| {
                        self.char_w(text(self.m, self.m.cells.cell(j).display_value)) - self.px(1.)
                    })
                    .collect();
                (ws.iter().sum(), ws.iter().copied().fold(0., f32::max))
            }
            ChildrenKind::Grid | ChildrenKind::Bento => {
                let mut sum = 0.;
                let mut min: f32 = 0.;
                for (n, &j) in ids.iter().enumerate() {
                    let (a, b) = self.measure(j, cctx);
                    sum += a + if n > 0 { self.px(4.) } else { 0. };
                    min = min.max(b);
                }
                if hidden > 0 {
                    sum += self.px(4.) + more;
                    min = min.max(more);
                }
                (sum, min)
            }
            ChildrenKind::Matrix => {
                let mut cols: Vec<(f32, f32)> = Vec::new();
                for &r in &ids {
                    let row = self.m.cells.cell(r).children.unwrap_or_default();
                    for (ci, j) in row.indices().enumerate() {
                        let (a, b) = self.measure(j as u32, cctx);
                        if cols.len() <= ci {
                            cols.push((0., 0.));
                        }
                        cols[ci].0 = cols[ci].0.max(a);
                        cols[ci].1 = cols[ci].1.max(b);
                    }
                }
                let gaps = self.px(4.) * cols.len().saturating_sub(1) as f32;
                (
                    cols.iter().map(|c| c.0).sum::<f32>() + gaps,
                    cols.iter().map(|c| c.1).sum::<f32>() + gaps,
                )
            }
            ChildrenKind::Slices
            | ChildrenKind::Kv
            | ChildrenKind::Linear
            | ChildrenKind::Default => {
                let inset = if mode.rule() { self.px(9.) } else { 0. };
                let mut max: f32 = more;
                let mut min: f32 = more;
                for &j in &ids {
                    let (a, b) = self.measure(j, cctx);
                    max = max.max(a);
                    min = min.max(b);
                }
                (max + inset, min + inset)
            }
        }
    }

    /// Lays cell `i` out with its border box at (x, y), `w` wide; returns
    /// its height. Pushes its box after its descendants'.
    fn place(&mut self, i: u32, ctx: Ctx, x: f32, y: f32, w: f32) -> f32 {
        let m = self.m;
        let c = *m.cells.cell(i);
        self.out.id_to_cell.insert(c.id, i);
        if ctx.direct == Direct::StackTop {
            if let Some(spec) = (self.opts.dp_table)(i) {
                return self.dp_panel(i, &spec, x, y, w);
            }
        }
        if let Some(f) = ctx.frame {
            self.out.frame_of.insert(i, f);
        }
        let st = style(ctx);
        let b = if st.border == Border::All {
            self.px(1.)
        } else {
            0.
        };
        let bb = if st.border == Border::None {
            0.
        } else {
            self.px(1.)
        };
        let (px, py) = (self.px(st.pad_x), self.px(st.pad_y));
        let cx = x + b + px;
        let cy = y + b + py;
        let cw = (w - 2. * b - 2. * px).max(0.);
        // The head.
        let (items, parts) = self.head_items(i, st);
        let gap = self.px(8.);
        let (placed, _) = flex_row(&items, cw, gap);
        let line = self.line(DATA_PX);
        let mut heights = Vec::with_capacity(items.len());
        let mut lines_of = Vec::with_capacity(items.len());
        let name = text(m, c.name);
        for (n, p) in placed.iter().enumerate() {
            let h = if n == 0 {
                if name.is_empty() {
                    0.
                } else if st.caption {
                    self.line(CAPTION_PX)
                } else {
                    line
                }
            } else if n == 1 && parts.has_type {
                let ty = text(m, c.ty.unwrap_or_default());
                let lines = wrap_lines(ty, p.w - self.px(10.), TYPE_PX * self.k).len();
                lines_of.push(lines);
                self.line(TYPE_PX) * lines as f32 + self.px(2.)
            } else if n == 1 + parts.has_type as usize {
                let port_w = if parts.port { self.px(15.) } else { 0. };
                let mut lines = wrap_lines(&parts.value, p.w, DATA_PX * self.k);
                if parts.port {
                    let last = lines.last().cloned().unwrap_or(0..0);
                    let chars: String = parts
                        .value
                        .chars()
                        .skip(last.start)
                        .take(last.len())
                        .collect();
                    if lines.len() > 1 && self.tw(&chars, DATA_PX) + port_w > p.w + 0.01 {
                        lines.push(0..0);
                    }
                }
                if parts.value.is_empty() && !parts.port {
                    0.
                } else {
                    line * lines.len() as f32
                }
            } else {
                match parts.trailing[n - 2 - parts.has_type as usize] {
                    None => self.px(2.) + normal_line(BADGE_PX * self.k),
                    Some(_) => self.px(15.4 + 2.),
                }
            };
            heights.push(h);
        }
        let (ys, head_h) = flex_lines(&placed, &heights, gap, false);
        let at = |n: usize| Rect {
            left: cx + placed[n].x,
            top: cy + ys[n].0,
            right: cx + placed[n].x + placed[n].w,
            bottom: cy + ys[n].0 + ys[n].1,
        };
        let name_rect = at(0);
        let type_rect = parts.has_type.then(|| at(1));
        let vi = 1 + parts.has_type as usize;
        let value_rect = at(vi);
        let clamped = placed[vi].w > cw + 0.01;
        self.right = self.right.max(value_rect.right);
        let port = parts.port.then(|| {
            let line_top = value_rect.bottom - line;
            let s = self.px(9.);
            Rect {
                left: value_rect.right - s,
                top: line_top + self.px(5.21),
                right: value_rect.right,
                bottom: line_top + self.px(5.21) + s,
            }
        });
        if let Some(p) = port {
            self.out.ports.insert(i, p);
            if c.unresolved == Some(true) {
                self.out.unresolved.push((i, p));
            }
        }
        let mut badge = None;
        for (n, t) in parts.trailing.iter().enumerate() {
            let r = at(vi + 1 + n);
            match t {
                None => badge = Some(r),
                Some(chip) => self.out.chips.push(ChipLayout {
                    cell: i,
                    rect: r,
                    chip: *chip,
                    opacity: ctx.opacity,
                }),
            }
        }
        // The children.
        let mut bottom = cy + head_h;
        let mut children = None;
        if let Some((mode, shown, hidden, linear)) = self.children_mode(i, ctx) {
            let top = bottom + self.px(6.);
            let h = self.place_children(i, ctx, mode, shown, hidden, linear, cx, top, cw);
            children = Some((
                Rect {
                    left: cx,
                    top,
                    right: cx + cw,
                    bottom: top + h,
                },
                mode,
            ));
            bottom = top + h;
        }
        let rect = Rect {
            left: x,
            top: y,
            right: x + w,
            bottom: bottom + py + bb,
        };
        let composite = children.is_some();
        self.out.boxes.push(BoxLayout {
            cell: i,
            rect,
            border: st.border,
            name_rect,
            caption: st.caption,
            type_rect,
            value_rect,
            port,
            badge,
            children,
            char_box: false,
            opacity: ctx.opacity,
            tinted: !composite && (self.opts.changed)(i),
            clamped,
        });
        self.out.targets.insert(i, rect);
        rect.height()
    }

    /// A chip on its own line box after block children (`.more-toggle` is
    /// inline-block in a 12 px / 1.5 line): the box is 18.06 px tall at M
    /// and the chip 0.66 px below its top. Returns the line height.
    #[allow(clippy::too_many_arguments)]
    fn more_line(
        &mut self,
        i: u32,
        x: f32,
        y: f32,
        count: usize,
        chars: bool,
        opacity: f32,
    ) -> f32 {
        let label = if chars {
            format!("show {count} chars")
        } else {
            format!("… {count} more")
        };
        let w = self.chip_w(&label);
        let top = y + self.px(0.66);
        self.out.more.push(MoreLayout {
            cell: i,
            rect: Rect {
                left: x + self.px(6.),
                top,
                right: x + self.px(6.) + w,
                bottom: top + self.px(17.4),
            },
            count,
            chars,
            opacity,
        });
        self.px(18.06)
    }

    #[allow(clippy::too_many_arguments)]
    fn place_children(
        &mut self,
        i: u32,
        ctx: Ctx,
        mode: ChildrenKind,
        shown: usize,
        hidden: usize,
        linear: bool,
        x: f32,
        y: f32,
        w: f32,
    ) -> f32 {
        let c = *self.m.cells.cell(i);
        let all = kids(&c).unwrap_or_default();
        let ids: Vec<u32> = all.indices().take(shown).map(|j| j as u32).collect();
        let cctx = Self::child_ctx(ctx, mode, linear);
        match mode {
            ChildrenKind::StringCollapsed => {
                self.more_line(i, x + self.px(9.), y, hidden, true, ctx.opacity)
            }
            ChildrenKind::StringChars => {
                let items: Vec<FlexItem> = ids
                    .iter()
                    .map(|&j| {
                        let w = self.char_w(text(self.m, self.m.cells.cell(j).display_value))
                            - self.px(1.);
                        FlexItem {
                            max: w,
                            min: w,
                            margin: Margin::Px(0.),
                        }
                    })
                    .collect();
                let (placed, _) = flex_row(&items, w, 0.);
                let hs = vec![self.px(24.); ids.len()];
                let (ys, h) = flex_lines(&placed, &hs, 0., false);
                for (n, &j) in ids.iter().enumerate() {
                    let cell = *self.m.cells.cell(j);
                    self.out.id_to_cell.insert(cell.id, j);
                    if let Some(f) = ctx.frame {
                        self.out.frame_of.insert(j, f);
                    }
                    let rect = Rect {
                        left: x + placed[n].x,
                        top: y + ys[n].0,
                        right: x + placed[n].x + placed[n].w + self.px(1.),
                        bottom: y + ys[n].0 + ys[n].1,
                    };
                    let value = Rect {
                        left: rect.left + self.px(7.),
                        top: rect.top + self.px(3.),
                        right: rect.right - self.px(7.),
                        bottom: rect.bottom - self.px(3.),
                    };
                    self.out.boxes.push(BoxLayout {
                        cell: j,
                        rect,
                        border: Border::All,
                        name_rect: Rect {
                            right: rect.left,
                            bottom: rect.top,
                            ..rect
                        },
                        caption: false,
                        type_rect: None,
                        value_rect: value,
                        port: None,
                        badge: None,
                        children: None,
                        char_box: true,
                        opacity: ctx.opacity,
                        tinted: (self.opts.changed)(j),
                        clamped: false,
                    });
                    self.out.targets.insert(j, rect);
                }
                h
            }
            ChildrenKind::Grid | ChildrenKind::Bento => {
                let mut items = Vec::with_capacity(ids.len() + 1);
                for &j in &ids {
                    let (max, min) = self.measure(j, cctx);
                    items.push(FlexItem {
                        max,
                        min,
                        margin: Margin::Px(0.),
                    });
                }
                if hidden > 0 {
                    let mw = self.chip_w(&format!("… {hidden} more"));
                    items.push(FlexItem {
                        max: mw,
                        min: mw,
                        margin: Margin::Px(self.px(6.)),
                    });
                }
                let gap = self.px(4.);
                let (placed, _) = flex_row(&items, w, gap);
                // Heights need widths, and the first placement fixes them.
                let mut hs = Vec::with_capacity(items.len());
                let mut runs = Vec::with_capacity(ids.len());
                for (n, &j) in ids.iter().enumerate() {
                    let start = self.mark();
                    hs.push(self.place(j, cctx, x + placed[n].x, y, placed[n].w));
                    runs.push((start, self.mark()));
                }
                if hidden > 0 {
                    hs.push(self.px(17.4));
                }
                let (ys, h) = flex_lines(&placed, &hs, gap, true);
                for (n, (start, end)) in runs.into_iter().enumerate() {
                    // Move the child's subtree to its line and stretch it.
                    let own = end.boxes - 1;
                    self.shift(start, end, ys[n].0);
                    self.stretch(own, ys[n].1);
                }
                if hidden > 0 {
                    let n = ids.len();
                    let top = y + ys[n].0;
                    self.out.more.push(MoreLayout {
                        cell: i,
                        rect: Rect {
                            left: x + placed[n].x,
                            top,
                            right: x + placed[n].x + placed[n].w,
                            bottom: top + ys[n].1,
                        },
                        count: hidden,
                        chars: false,
                        opacity: ctx.opacity,
                    });
                }
                h
            }
            ChildrenKind::Matrix => {
                let mut cols: Vec<(f32, f32)> = Vec::new();
                for &r in &ids {
                    let row = self.m.cells.cell(r).children.unwrap_or_default();
                    for (ci, j) in row.indices().enumerate() {
                        let (a, b) = self.measure(j as u32, cctx);
                        if cols.len() <= ci {
                            cols.push((0., 0.));
                        }
                        cols[ci].0 = cols[ci].0.max(a);
                        cols[ci].1 = cols[ci].1.max(b);
                    }
                }
                let gap = self.px(4.);
                let n = cols.len().max(1) as f32;
                let total: f32 = cols.iter().map(|c| c.0).sum::<f32>() + gap * (n - 1.);
                let widths: Vec<f32> = if total <= w {
                    // Auto tracks stretch to share the free space evenly.
                    cols.iter().map(|c| c.0 + (w - total) / n).collect()
                } else {
                    let span: f32 = cols.iter().map(|c| c.0 - c.1).sum();
                    let excess = total - w;
                    cols.iter()
                        .map(|c| {
                            let give = if span > 0. {
                                excess * (c.0 - c.1) / span
                            } else {
                                0.
                            };
                            (c.0 - give).max(c.1)
                        })
                        .collect()
                };
                let mut top = y;
                for (ri, &r) in ids.iter().enumerate() {
                    if ri > 0 {
                        top += gap;
                    }
                    let row = self.m.cells.cell(r).children.unwrap_or_default();
                    let mut cx = x;
                    let mut owns = Vec::new();
                    let mut row_h: f32 = 0.;
                    for (ci, j) in row.indices().enumerate() {
                        row_h = row_h.max(self.place(j as u32, cctx, cx, top, widths[ci]));
                        owns.push(self.out.boxes.len() - 1);
                        cx += widths[ci] + gap;
                    }
                    for own in owns {
                        self.stretch(own, row_h);
                    }
                    top += row_h;
                }
                top - y
            }
            ChildrenKind::Slices => {
                let gap = self.px(8.);
                let mut top = y;
                for (n, &j) in ids.iter().enumerate() {
                    if n > 0 {
                        top += gap;
                    }
                    top += self.place(j, cctx, x, top, w);
                }
                if hidden > 0 {
                    if !ids.is_empty() {
                        top += gap;
                    }
                    self.out.more.push(MoreLayout {
                        cell: i,
                        rect: Rect {
                            left: x,
                            top,
                            right: x + w,
                            bottom: top + self.px(17.4),
                        },
                        count: hidden,
                        chars: false,
                        opacity: ctx.opacity,
                    });
                    top += self.px(17.4);
                }
                top - y
            }
            ChildrenKind::Kv | ChildrenKind::Linear | ChildrenKind::Default => {
                let inset = if mode.rule() { self.px(9.) } else { 0. };
                let mut top = y;
                for &j in &ids {
                    top += self.place(j, cctx, x + inset, top, w - inset);
                }
                if hidden > 0 {
                    top += self.more_line(i, x + inset, top, hidden, false, ctx.opacity);
                }
                top - y
            }
        }
    }

    /// Stretches box `own` to `h` tall (`align-items: stretch`).
    fn stretch(&mut self, own: usize, h: f32) {
        let b = &mut self.out.boxes[own];
        b.rect.bottom = b.rect.top + h;
        let (id, r) = (b.cell, b.rect);
        self.out.targets.insert(id, r);
    }

    /// How far each output list has grown: a subtree placed between two
    /// marks owns exactly the items pushed between them.
    fn mark(&self) -> Mark {
        Mark {
            boxes: self.out.boxes.len(),
            chips: self.out.chips.len(),
            more: self.out.more.len(),
            unresolved: self.out.unresolved.len(),
        }
    }

    /// Moves the subtree placed between `from` and `to` (its boxes, ports,
    /// targets, chips and more chips) down by `dy`. Linear in the
    /// subtree's size, so a long flex row stays linear overall.
    fn shift(&mut self, from: Mark, to: Mark, dy: f32) {
        if dy == 0. {
            return;
        }
        let mv = |r: &mut Rect| {
            r.top += dy;
            r.bottom += dy;
        };
        for b in &mut self.out.boxes[from.boxes..to.boxes] {
            mv(&mut b.rect);
            mv(&mut b.name_rect);
            mv(&mut b.value_rect);
            if let Some(r) = &mut b.type_rect {
                mv(r)
            }
            if let Some(r) = &mut b.port {
                mv(r)
            }
            if let Some(r) = &mut b.badge {
                mv(r)
            }
            if let Some((r, _)) = &mut b.children {
                mv(r)
            }
            if let Some(r) = self.out.ports.get_mut(&b.cell) {
                mv(r)
            }
            if let Some(r) = self.out.targets.get_mut(&b.cell) {
                mv(r)
            }
        }
        for (_, r) in &mut self.out.unresolved[from.unresolved..to.unresolved] {
            mv(r)
        }
        for ch in &mut self.out.chips[from.chips..to.chips] {
            mv(&mut ch.rect)
        }
        for mo in &mut self.out.more[from.more..to.more] {
            mv(&mut mo.rect)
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
        let scroll_h = (spec.canvas.1 + 24.).min(SHAPE_SCROLL_MAX);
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
                let a = n.translated(origin);
                self.out.targets.insert(cell, a);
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
            content: (spec.canvas.0 + 24., spec.canvas.1 + 24.),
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
            (chip_w("raw"), chip_w("raw") - 14., chip_w("raw")),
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
        if spec.headers {
            col_heads = (0..spec.cols)
                .map(|c| r(cx + pitch * (c as f32 + 1.), gy, pitch, 18.))
                .collect();
            gy += 18.;
            gx += pitch;
            row_heads = (0..spec.rows)
                .map(|rw| r(cx, gy + pitch * rw as f32, pitch, pitch))
                .collect();
        }
        let mut grid_bottom = gy + pitch * spec.rows as f32;
        let headed = spec.headers.then(|| {
            let content = (
                pitch * (spec.cols as f32 + 1.),
                18. + pitch * spec.rows as f32,
            );
            let top = gy - 18.;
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
            grid: Point { x: gx, y: gy },
            pitch,
            col_heads,
            row_heads,
            indices,
            detail,
            headed,
        });
        rect.bottom - y + 4.
    }
}

struct HeadParts {
    has_type: bool,
    value: String,
    port: bool,
    /// After the value: `None` for the badge, else a chip.
    trailing: Vec<Option<Chip>>,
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
        measured: vec![None; m.cells.len()],
        depth: vec![None; m.cells.len()],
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
    let px = |v: f32| v * k;
    // `.panes`: the stack pane (its share, with a dotted right border),
    // the 6 px divider, the heap pane.
    let width = viewport_w.max(px(2. * 164.) + shell::DIVIDER);
    let panes = shell::columns(0., width, opts.split.clamp(0.2, 0.8));
    let (stack_w, heap_x) = (panes.left, panes.right);
    let heap_w = width - heap_x;
    let title_h = px(TITLE_PX * 1.5);
    let content_top = px(10.) + title_h + px(10.);

    // The stack pane: the globals box, then one box per call frame.
    let fx = px(10.);
    let fw = stack_w - px(20.) - px(1.);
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
            if m.cells.cell(j as u32).internal == Some(true) {
                int.push(j as u32)
            } else {
                vis.push(j as u32)
            }
        }
        boxes.push((Some(fi), vis, int));
    }
    for (n, (frame, vis, int)) in boxes.into_iter().enumerate() {
        if n > 0 {
            y += px(10.);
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
            bottom: bottom + px(4. + 1.),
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
            active: frame.is_some() && frame == m.frames.len().checked_sub(1),
            internals,
        });
        y = rect.bottom;
    }
    if !opts.dp_off.is_empty() {
        // `.internals-toggle` after the frames: 11 px text, `padding: 2px 0`;
        // the last frame is no longer `:last-child`, so its 10px margin stays.
        if !e.out.frames.is_empty() {
            y += px(10.);
        }
        let h = normal_line(TITLE_PX * k) + px(4.);
        e.out.dp_off = Some(Rect {
            left: fx,
            top: y,
            right: fx + advance(opts.dp_off) * TITLE_PX * k,
            bottom: y + h,
        });
        y += h;
    }
    let stack_bottom = if e.out.frames.is_empty() && e.out.dp_off.is_none() {
        content_top + px(10.)
    } else {
        y + px(10.)
    };

    // The heap pane: shape panels (8 px apart), then its `.frame-cells`
    // (4 px 8 px padding) of the plain cells no shape drew.
    let mut hy = content_top;
    for spec in opts.shapes {
        let panel = e.shape_panel(spec, heap_x + px(10.), hy, heap_w - px(20.));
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
    let hx = heap_x + px(10. + 8.);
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
    e.out.content_size = (width.max(e.right), height);
    e.out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flex_row_wraps_and_shares_auto_margins() {
        let item = |w: f32, margin| FlexItem {
            max: w,
            min: w,
            margin,
        };
        // The pq head: name, value, badge (6 px), chip (auto) in 300 px.
        let items = [
            item(14.41, Margin::Px(0.)),
            item(280.81, Margin::Auto),
            item(67.61, Margin::Px(6.)),
            item(53.63, Margin::Auto),
        ];
        let (p, lines) = flex_row(&items, 300., 8.);
        assert_eq!(lines, 3);
        assert_eq!(p.iter().map(|p| p.line).collect::<Vec<_>>(), [0, 1, 2, 2]);
        assert!((p[1].x - 19.19).abs() < 0.01);
        assert!((p[2].x - 6.).abs() < 0.01);
        assert!((p[3].x - 246.37).abs() < 0.01);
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
