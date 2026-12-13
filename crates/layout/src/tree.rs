//! Static call-tree layout and camera transforms.

use crate::metrics::{box_width, Metrics};
use std::collections::HashMap;

pub const NODE_W: f32 = 132.0;
pub const NODE_H: f32 = 34.0;
pub const H_GAP: f32 = 14.0;
pub const V_GAP: f32 = 30.0;
pub const MIN_ZOOM: f32 = 0.2;
pub const MAX_ZOOM: f32 = 3.0;
const PAD_X: f32 = 10.0;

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
        let zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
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
