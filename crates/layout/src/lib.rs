//! Pure, UI independent geometry for the memory view and pointer connectors.
pub mod code;
mod connectors;
mod memory;
mod metrics;
pub mod scene;
pub mod shape;
pub mod shell;
pub mod tree;
pub mod vcr;

pub use connectors::{
    bezier, bezier_bounds, distance_to, edges, source_point, target_point, Edge, Point, Rect,
    UNRESOLVED_STUB,
};
pub use memory::{
    advance, bad_pointer, flex_shrink, layout_memory, most_room, normal_line, shape_room,
    shape_zoom, split_for, value_lines, value_text, wrap_lines, wrap_words, Border, BoxLayout,
    ChildrenKind, Chip, ChipLayout, DpChip, DpDetailLayout, DpLayout, DpSpec, FrameLayout, Glyph,
    InternalsLayout, MarkLayout, MemoryLayout, MemoryOptions, MoreLayout, SectionLayout,
    ShapeDetailLayout, ShapeDetailSpec, ShapeLayout, ShapeSpec, BADGE_PX, CAPTION_PX, CHIP_PX,
    COLLAPSE_AT, CONNECTOR_W, DATA_PX, MARK_PX, SHAPE_HEAD_H, SHAPE_SCROLL_MAX, TITLE_PX,
    TITLE_SPACING, TYPE_PX,
};
pub use metrics::{box_width, Metrics};
pub mod dp;
pub mod graph;
pub mod heap_tree;
pub mod panels;
