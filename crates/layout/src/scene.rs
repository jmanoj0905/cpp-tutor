//! The UI scene format: a flat list of visible nodes in points, emitted by
//! both the web capture and the desktop dump and compared by `cpp-tutor ui-diff`.
//! Types only; field names are the JSON field names.
use serde::{Deserialize, Serialize};

fn one() -> f32 {
    1.0
}

fn is_one(v: &f32) -> bool {
    *v == 1.0
}

fn is_zero(v: &i32) -> bool {
    *v == 0
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum BorderStyle {
    Dotted,
    Solid,
    Dashed,
    None,
}

/// One side of a border.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Edge {
    pub style: BorderStyle,
    pub width: f32,
    pub color: String,
}

/// A border. `sides` (top, right, bottom, left) is recorded only when the four
/// sides differ; the top-level fields then copy the top edge.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Border {
    pub style: BorderStyle,
    pub width: f32,
    pub color: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sides: Option<[Edge; 4]>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Font {
    pub size: f32,
    pub weight: u16,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: String,
    /// `[x, y, w, h]` in points.
    pub rect: [f32; 4],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<Border>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<Font>,
    /// Text colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub opacity: f32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub z: i32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub case: String,
    pub window: [f32; 2],
    pub scale: f32,
    pub nodes: Vec<Node>,
}
