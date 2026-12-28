//! Static call-tree layout and camera transforms.

use crate::metrics::{box_width, Metrics};
use std::collections::HashMap;

/// The narrowest box. The labels of most recursions need little more, and
/// narrow boxes let more of the tree be read at once.
pub const NODE_W: f32 = 76.0;
pub const NODE_H: f32 = 34.0;
pub const H_GAP: f32 = 14.0;
pub const V_GAP: f32 = 30.0;
pub const MIN_ZOOM: f32 = 0.2;
/// The smallest that Fit goes: the shape of a tree of a few hundred calls.
pub const WHOLE_ZOOM: f32 = 0.05;
pub const MAX_ZOOM: f32 = 3.0;
const PAD_X: f32 = 10.0;
/// Text is 12px at a zoom of 1. Below 9px it is hard to read: the tree does
/// not open smaller than this, and zoomed out further its text stays 9px.
pub const READABLE_TEXT: f32 = 9.0;
pub const READABLE_ZOOM: f32 = READABLE_TEXT / 12.0;
/// Kept free around the tree; above it, room for the zoom buttons.
const MARGIN: f32 = 24.0;
const MARGIN_TOP: f32 = 44.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: usize,
    pub width: f32,
    pub children: Vec<Node>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NodePos {
    /// Box center in world coordinates.
    pub x: f32,
    /// Box top in world coordinates.
    pub y: f32,
    pub w: f32,
}

pub fn node_width(label: &str) -> f32 {
    box_width(label, NODE_W, PAD_X, &Metrics::for_font_px(12.0))
}

pub fn layout_tree(roots: &[Node]) -> HashMap<usize, NodePos> {
    let mut out = HashMap::new();
    let mut cursor = 0.0;
    for root in roots {
        cursor += place(root, 0, cursor, &mut out) + H_GAP;
    }
    out
}

fn place(node: &Node, depth: usize, x_offset: f32, out: &mut HashMap<usize, NodePos>) -> f32 {
    let mut kids_width = 0.0;
    for child in &node.children {
        kids_width += place(child, depth + 1, x_offset + kids_width, out) + H_GAP;
    }
    if !node.children.is_empty() {
        kids_width -= H_GAP;
    }
    let width = node.width.max(NODE_W);
    let band = width.max(kids_width);
    let mid = if let (Some(first), Some(last)) = (node.children.first(), node.children.last()) {
        (out[&first.id].x + out[&last.id].x) / 2.0
    } else {
        x_offset + width / 2.0
    };
    let x = mid.clamp(x_offset + width / 2.0, x_offset + band - width / 2.0);
    out.insert(
        node.id,
        NodePos {
            x,
            y: depth as f32 * (NODE_H + V_GAP),
            w: width,
        },
    );
    band
}

/// Which of `n` spans cross `left..=right`, when neither their left ends nor
/// their right ends ever go back: the boxes of one level of a tree, and the
/// lines down to them.
pub fn crossing(
    n: usize,
    span: impl Fn(usize) -> (f32, f32),
    left: f32,
    right: f32,
) -> std::ops::Range<usize> {
    let first = |past: &dyn Fn(usize) -> bool| {
        let (mut lo, mut hi) = (0, n);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if past(mid) {
                hi = mid
            } else {
                lo = mid + 1
            }
        }
        lo
    };
    let from = first(&|i| span(i).1 >= left);
    from..first(&|i| span(i).0 > right).max(from)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// World coordinate at the screen's top-left.
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            zoom: 1.0,
        }
    }
}

impl Camera {
    pub fn pan(self, dx_screen: f32, dy_screen: f32) -> Self {
        Self {
            x: self.x - dx_screen / self.zoom,
            y: self.y - dy_screen / self.zoom,
            ..self
        }
    }

    pub fn zoom_at(self, factor: f32, sx: f32, sy: f32) -> Self {
        let zoom = (self.zoom * factor).clamp(MIN_ZOOM.min(self.zoom), MAX_ZOOM);
        if zoom == self.zoom {
            return self;
        }
        let wx = self.x + sx / self.zoom;
        let wy = self.y + sy / self.zoom;
        Self {
            x: wx - sx / zoom,
            y: wy - sy / zoom,
            zoom,
        }
    }

    /// Fit an axis-aligned world-space content rectangle into a viewport.
    pub fn fit(rect: Rect, viewport: Size, margin: f32) -> Self {
        let zoom = ((viewport.w - 2.0 * margin) / rect.w.max(1.0))
            .min((viewport.h - 2.0 * margin) / rect.h.max(1.0))
            .clamp(MIN_ZOOM, MAX_ZOOM);
        let visible_w = viewport.w / zoom;
        let visible_h = viewport.h / zoom;
        Self {
            x: rect.x + rect.w / 2.0 - visible_w / 2.0,
            y: rect.y + rect.h / 2.0 - visible_h / 2.0,
            zoom,
        }
    }

    /// All of the tree, its root at the top and never larger than life, or
    /// `None` when it is too big even for [`WHOLE_ZOOM`].
    pub fn whole(all: Rect, viewport: Size) -> Option<Self> {
        let zoom = ((viewport.w - 2.0 * MARGIN) / all.w.max(1.0))
            .min((viewport.h - MARGIN - MARGIN_TOP) / all.h.max(1.0))
            .min(1.0);
        (zoom >= WHOLE_ZOOM).then(|| Self {
            x: all.x + (all.w - viewport.w / zoom) / 2.0,
            y: all.y - MARGIN_TOP / zoom,
            zoom,
        })
    }

    /// Where the tree opens: all of it (its root at the top, never larger
    /// than life) when that can be read, else around the current `call` and
    /// as many of its `callers`, nearest first, as fit.
    pub fn open(
        all: Rect,
        call: Rect,
        callers: impl Iterator<Item = Rect>,
        viewport: Size,
    ) -> Self {
        if let Some(c) = Self::whole(all, viewport).filter(|c| c.zoom >= READABLE_ZOOM) {
            return c;
        }
        let zoom = READABLE_ZOOM;
        let (w, h) = (viewport.w / zoom, viewport.h / zoom);
        let mut shown = call;
        for r in callers {
            let (x, y) = (shown.x.min(r.x), shown.y.min(r.y));
            let with = Rect {
                x,
                y,
                w: (shown.x + shown.w).max(r.x + r.w) - x,
                h: (shown.y + shown.h).max(r.y + r.h) - y,
            };
            if with.w > w - 2.0 * MARGIN || with.h > h - MARGIN - MARGIN_TOP {
                break;
            }
            shown = with
        }
        let around =
            |at: f32, view: f32, from: f32, to: f32| (at - view / 2.0).min(to - view).max(from);
        let (right, bottom) = (all.x + all.w + MARGIN, all.y + all.h + MARGIN);
        let (x, y) = (shown.x + shown.w / 2.0, shown.y + shown.h / 2.0);
        Self {
            x: around(x, w, all.x - MARGIN, right),
            y: around(y, h, all.y - MARGIN_TOP, bottom),
            zoom,
        }
    }

    pub fn follow_if_offscreen(self, rect: Rect, viewport: Size, margin: f32) -> Self {
        let left = (rect.x - self.x) * self.zoom;
        let top = (rect.y - self.y) * self.zoom;
        let right = left + rect.w * self.zoom;
        let bottom = top + rect.h * self.zoom;
        let dx = if left < margin {
            left - margin
        } else if right > viewport.w - margin {
            right - (viewport.w - margin)
        } else {
            0.0
        };
        let dy = if top < margin {
            top - margin
        } else if bottom > viewport.h - margin {
            bottom - (viewport.h - margin)
        } else {
            0.0
        };
        if dx == 0.0 && dy == 0.0 {
            self
        } else {
            Self {
                x: self.x + dx / self.zoom,
                y: self.y + dy / self.zoom,
                ..self
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub w: f32,
    pub h: f32,
}
