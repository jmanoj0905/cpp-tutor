//! Records what the views draw as a UI parity scene (`layout::scene`), for
//! `--dump-scene` and `cpp-tutor ui-diff`. Off by default: then `node` is one
//! branch, its id closure never runs and nothing allocates.
use eframe::egui::{Color32, Galley, Pos2, Rect, TextStyle, Ui};
use layout::scene::{Border, BorderStyle, Edge, Font, Node};

/// One border edge as drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub style: BorderStyle,
    pub width: f32,
    pub color: Color32,
}
impl Line {
    pub const NONE: Line = Line {
        style: BorderStyle::None,
        width: 0.,
        color: Color32::TRANSPARENT,
    };
    pub const fn dotted(color: Color32) -> Self {
        Line {
            style: BorderStyle::Dotted,
            width: 1.,
            color,
        }
    }
    pub const fn solid(width: f32, color: Color32) -> Self {
        Line {
            style: BorderStyle::Solid,
            width,
            color,
        }
    }
    pub const fn dashed(width: f32, color: Color32) -> Self {
        Line {
            style: BorderStyle::Dashed,
            width,
            color,
        }
    }
}

/// A node's border: the same on every side, or per side (top, right,
/// bottom, left).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outline {
    All(Line),
    Sides([Line; 4]),
}

/// The font face drawn: JetBrains Mono at 400, 500 or 700 (both egui
/// families draw the 400 face). Paint with [`FontSpec::id`] so the face drawn
/// is the one recorded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontSpec {
    pub size: f32,
    pub weight: u16,
}
impl FontSpec {
    pub const fn new(size: f32, weight: u16) -> Self {
        FontSpec { size, weight }
    }
    pub const fn mono(size: f32) -> Self {
        FontSpec { size, weight: 400 }
    }
    pub const fn body(size: f32) -> Self {
        FontSpec { size, weight: 400 }
    }
    pub fn id(self) -> eframe::egui::FontId {
        crate::theme::font(self.size, self.weight)
    }
    /// The size `ui.monospace()` / `RichText::monospace()` uses.
    pub fn ui_mono(ui: &Ui) -> Self {
        Self::mono(ui.style().text_styles[&TextStyle::Monospace].size)
    }
    /// The size `ui.label()` uses.
    pub fn ui_body(ui: &Ui) -> Self {
        Self::body(ui.style().text_styles[&TextStyle::Body].size)
    }
}

/// What a node looks like. Colours are `Theme` colours; the recorder writes
/// them as `#rrggbb` (or `rgba(...)` when translucent).
#[derive(Clone, Copy, Debug)]
pub struct NodeStyle<'a> {
    pub fill: Option<Color32>,
    pub border: Option<Outline>,
    pub text: Option<&'a str>,
    pub font: Option<FontSpec>,
    pub color: Option<Color32>,
    pub opacity: f32,
    pub z: i32,
}
impl Default for NodeStyle<'_> {
    fn default() -> Self {
        NodeStyle {
            fill: None,
            border: None,
            text: None,
            font: None,
            color: None,
            opacity: 1.,
            z: 0,
        }
    }
}
impl<'a> NodeStyle<'a> {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn fill(mut self, c: Color32) -> Self {
        self.fill = Some(c);
        self
    }
    pub fn fill_if(mut self, on: bool, c: Color32) -> Self {
        if on {
            self.fill = Some(c)
        }
        self
    }
    pub fn border(mut self, l: Line) -> Self {
        self.border = Some(Outline::All(l));
        self
    }
    pub fn sides(mut self, top: Line, right: Line, bottom: Line, left: Line) -> Self {
        self.border = Some(Outline::Sides([top, right, bottom, left]));
        self
    }
    pub fn text(mut self, text: &'a str, font: FontSpec, color: Color32) -> Self {
        self.text = Some(text);
        self.font = Some(font);
        self.color = Some(color);
        self
    }
    /// CSS `opacity` on the element (not its colours).
    pub fn opacity(mut self, o: f32) -> Self {
        self.opacity = o;
        self
    }
    pub fn z(mut self, z: i32) -> Self {
        self.z = z;
        self
    }
}

pub struct SceneRecorder {
    nodes: Option<Vec<Node>>,
    clip: Rect,
}
impl Default for SceneRecorder {
    fn default() -> Self {
        Self::off()
    }
}
impl SceneRecorder {
    pub fn off() -> Self {
        SceneRecorder {
            nodes: None,
            clip: Rect::EVERYTHING,
        }
    }
    pub fn on() -> Self {
        SceneRecorder {
            nodes: Some(Vec::new()),
            clip: Rect::EVERYTHING,
        }
    }
    #[inline]
    pub fn recording(&self) -> bool {
        self.nodes.is_some()
    }
    /// Sets the scroll viewport that later nodes are clipped by and returns
    /// the previous one, for the caller to restore.
    #[inline]
    pub fn clip(&mut self, viewport: Rect) -> Rect {
        std::mem::replace(&mut self.clip, viewport)
    }
    /// Records one node. A node entirely outside the current viewport is
    /// left out; a partly visible one keeps its full rect.
    #[inline]
    pub fn node(&mut self, id: impl FnOnce() -> String, rect: Rect, style: NodeStyle) {
        if let Some(nodes) = &mut self.nodes {
            if visible(rect, self.clip) {
                nodes.push(to_node(id(), rect, &style))
            }
        }
    }
    /// The nodes recorded since the last `take`, in paint order.
    pub fn take(&mut self) -> Vec<Node> {
        self.nodes.as_mut().map(std::mem::take).unwrap_or_default()
    }
}

fn visible(r: Rect, clip: Rect) -> bool {
    (r.width() > 0. || r.height() > 0.)
        && r.max.x > clip.min.x
        && r.min.x < clip.max.x
        && r.max.y > clip.min.y
        && r.min.y < clip.max.y
}

fn round(v: f32) -> f32 {
    let r = (v * 100.).round() / 100.;
    if r == 0. {
        0.
    } else {
        r
    }
}

/// `#rrggbb`, or `rgba(r, g, b, a)` when translucent.
pub fn css(c: Color32) -> String {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    if a == 255 {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        format!("rgba({r}, {g}, {b}, {})", round(a as f32 / 255.))
    }
}

fn edge(l: Line) -> Edge {
    Edge {
        style: l.style,
        width: round(l.width),
        color: css(l.color),
    }
}

fn border(o: Outline) -> Border {
    match o {
        Outline::Sides(s) if s.iter().any(|l| *l != s[0]) => {
            let top = edge(s[0]);
            Border {
                style: top.style,
                width: top.width,
                color: top.color.clone(),
                sides: Some(s.map(edge)),
            }
        }
        Outline::All(l) | Outline::Sides([l, ..]) => {
            let e = edge(l);
            Border {
                style: e.style,
                width: e.width,
                color: e.color,
                sides: None,
            }
        }
    }
}

fn to_node(id: String, r: Rect, s: &NodeStyle) -> Node {
    Node {
        id,
        rect: [
            round(r.min.x),
            round(r.min.y),
            round(r.width()),
            round(r.height()),
        ],
        fill: s.fill.map(css),
        border: s.border.map(border),
        text: s
            .text
            .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")),
        font: s.font.map(|f| Font {
            size: round(f.size),
            weight: f.weight,
        }),
        color: s.color.map(css),
        opacity: s.opacity,
        z: s.z,
    }
}

/// The scene id segment of a memory cell: its visible label, `@label` when
/// that label is a part name, or `[i]` by position when it has none.
pub fn segment(label: &str, position: usize) -> String {
    const PARTS: [&str; 10] = [
        "label",
        "type",
        "value",
        "port",
        "badge",
        "chip",
        "children",
        "more",
        "header",
        "internals",
    ];
    if label.is_empty() {
        format!("[{position}]")
    } else if PARTS.contains(&label) {
        format!("@{label}")
    } else {
        label.to_owned()
    }
}

/// [`crate::theme::button`] plus its node: dotted border, 12 px label, the
/// hover fill over `fill` (what was painted under it).
pub fn button(
    ui: &mut Ui,
    rec: &mut SceneRecorder,
    id: impl FnOnce() -> String,
    r: Rect,
    label: &str,
    fill: Option<Color32>,
) -> bool {
    use crate::theme::Theme;
    let response = crate::theme::button_response(ui, r, label);
    let mut style = NodeStyle::new().border(Line::dotted(Theme::ink())).text(
        label,
        FontSpec::mono(12.),
        Theme::ink(),
    );
    style.fill = if response.hovered() {
        Some(Theme::blue_pale())
    } else {
        fill
    };
    rec.node(id, r, style);
    response.clicked()
}

/// The drawn extent of glyphs `chars` (char indices) of a one-row galley
/// painted at `origin`: from the first glyph's left to the last one's
/// advance, the full row height.
pub fn glyph_span(origin: Pos2, galley: &Galley, chars: std::ops::Range<usize>) -> Rect {
    let full = Rect::from_min_size(origin, galley.size());
    let Some(row) = galley.rows.first() else {
        return full;
    };
    let glyphs = &row.glyphs[chars.start.min(row.glyphs.len())..chars.end.min(row.glyphs.len())];
    match (glyphs.first(), glyphs.last()) {
        (Some(a), Some(b)) => Rect::from_x_y_ranges(
            origin.x + row.pos.x + a.pos.x..=origin.x + row.pos.x + b.pos.x + b.advance_width,
            full.y_range(),
        ),
        _ => Rect::from_min_size(origin, eframe::egui::Vec2::ZERO),
    }
}

impl SceneRecorder {
    /// Hands back `s` for a label to consume, plus a copy to record when
    /// recording: no clone when off.
    #[inline]
    pub fn keep(&self, s: String) -> (String, Option<String>) {
        let kept = self.recording().then(|| s.clone());
        (s, kept)
    }
}
