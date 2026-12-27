use crate::analysis::shapes::Role;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GraphKind {
    Adjlist,
    Matrix,
    Grid,
    Tree,
    List,
    Trie,
}
impl GraphKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Adjlist => "adjlist",
            Self::Matrix => "matrix",
            Self::Grid => "grid",
            Self::Tree => "tree",
            Self::List => "list",
            Self::Trie => "trie",
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GraphNode {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub col: Option<usize>,
    #[serde(skip_serializing_if = "is_false")]
    pub terminal: bool,
}
fn is_false(v: &bool) -> bool {
    !*v
}
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GraphEdge {
    pub from: String,
    pub to: String,
    pub directed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dangling: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot: Option<usize>,
    #[serde(rename = "onPath", skip_serializing_if = "is_false")]
    pub on_path: bool,
    #[serde(rename = "cycleBack", skip_serializing_if = "is_false")]
    pub cycle_back: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// What it is in a list.
    #[serde(skip)]
    pub role: Role,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct GraphOverlays {
    pub visited: Vec<String>,
    pub current: Vec<String>,
    pub frontier: Vec<String>,
    pub order: Vec<(String, usize)>,
    pub flashed: Vec<String>,
    pub fingers: Vec<(String, Vec<String>)>,
    pub detached: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GraphScene {
    pub kind: GraphKind,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub overlays: GraphOverlays,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cols: Option<usize>,
    #[serde(rename = "implicitNodeCount", skip_serializing_if = "Option::is_none")]
    pub implicit_node_count: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dist: Vec<(String, String)>,
    /// What the program calls the list `dist` is read from.
    #[serde(skip)]
    pub dist_name: Option<String>,
    /// The rows a list is drawn in, by node id.
    #[serde(skip)]
    pub lines: Vec<Vec<String>>,
    /// The nodes the running functions are at, until they are bound.
    #[serde(skip)]
    pub(super) at: Option<Vec<String>>,
    /// How many edges lead to each node, as the program counts them.
    #[serde(skip)]
    pub(super) degrees: Option<(String, Vec<String>)>,
    /// The nodes in the order they were finished.
    #[serde(skip)]
    pub(super) finished: Option<Vec<String>>,
}
impl GraphScene {
    pub fn empty(kind: GraphKind) -> Self {
        Self {
            kind,
            nodes: vec![],
            edges: vec![],
            overlays: GraphOverlays::default(),
            rows: None,
            cols: None,
            implicit_node_count: None,
            dist: vec![],
            dist_name: None,
            lines: vec![],
            at: None,
            degrees: None,
            finished: None,
        }
    }
}
