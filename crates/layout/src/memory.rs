use crate::{box_width, Metrics, Rect};
use engine::fxhash::FxHashMap as HashMap;
use engine::model::{Cell, CellRange, Str, VisualMemory};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxLayout {
    pub cell: u32,
    pub rect: Rect,
    pub name_rect: Rect,
    pub value_rect: Rect,
    pub type_rect: Option<Rect>,
    pub depth: u16,
    pub clamped: bool,
    pub composite: bool,
}
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SectionLayout {
    pub rect: Rect,
    pub title_rect: Rect,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameLayout {
    pub rect: Rect,
    pub title_rect: Rect,
    pub frame: usize,
    pub active: bool,
}
#[derive(Debug, Clone, Default)]
pub struct MemoryLayout {
    pub sections: [SectionLayout; 3],
    pub frames: Vec<FrameLayout>,
    pub boxes: Vec<BoxLayout>,
    pub ports: HashMap<u32, Rect>,
    pub targets: HashMap<u32, Rect>,
    pub id_to_cell: HashMap<Str, u32>,
    pub unresolved: Vec<Rect>,
    pub content_size: (f32, f32),
}
impl MemoryLayout {
    /// Geometry of the currently active (innermost) frame, for a caller that
    /// wants to scroll it into view on demand.
    pub fn active_frame_rect(&self) -> Option<Rect> {
        self.frames.iter().find(|f| f.active).map(|f| f.rect)
    }
    /// Return the smallest vertical scroll adjustment that reveals `rect`.
    pub fn reveal_vertical(rect: Rect, scroll_y: f32, viewport_h: f32) -> f32 {
        if rect.top < scroll_y {
            rect.top
        } else if rect.bottom > scroll_y + viewport_h {
            (rect.bottom - viewport_h).max(0.0)
        } else {
            scroll_y
        }
    }
}

#[derive(Clone, Copy)]
struct Inputs<'a> {
    m: &'a VisualMemory,
    metrics: &'a Metrics,
    max_value_w: f32,
}

pub fn layout_memory(
    m: &VisualMemory,
    metrics: &Metrics,
    viewport_w: f32,
    max_value_w: f32,
) -> MemoryLayout {
    let inputs = Inputs {
        m,
        metrics,
        max_value_w,
    };
    let mut out = MemoryLayout::default();
    let expected = m.cells.len().min(65536);
    out.boxes.reserve(expected);
    out.ports.reserve(expected);
    out.targets.reserve(expected);
    out.id_to_cell.reserve(expected);
    // The site's `.panes`: the stack half, a 6px divider, the heap.
    let panes = crate::shell::panes(viewport_w.max(2.0 * 164.0 + crate::shell::DIVIDER));
    let col_w = panes.left;
    let left_x = 0.0;
    let right_x = panes.right;
    let heap_w = viewport_w.max(2.0 * 164.0 + crate::shell::DIVIDER) - right_x;
    let title_h = 24.0;
    let mut left_y = 0.0;
    let mut heap_y = title_h;
    out.sections[0] = SectionLayout {
        rect: Rect {
            left: left_x,
            top: 0.,
            right: left_x + col_w,
            bottom: 0.,
        },
        title_rect: Rect {
            left: left_x,
            top: 0.,
            right: left_x + col_w,
            bottom: title_h,
        },
    };
    out.sections[1] = SectionLayout {
        rect: Rect {
            left: left_x,
            top: 0.,
            right: left_x + col_w,
            bottom: 0.,
        },
        title_rect: Rect {
            left: left_x,
            top: 0.,
            right: left_x + col_w,
            bottom: title_h,
        },
    };
    out.sections[2] = SectionLayout {
        rect: Rect {
            left: right_x,
            top: 0.,
            right: right_x + heap_w,
            bottom: 0.,
        },
        title_rect: Rect {
            left: right_x,
            top: 0.,
            right: right_x + heap_w,
            bottom: title_h,
        },
    };
    if m.globals.len > 0 {
        left_y = title_h + 4.0;
        left_y = layout_range(
            inputs,
            m.globals,
            left_x + 8.0,
            left_y,
            col_w - 16.0,
            0,
            &mut out,
        ) + 6.0;
        out.sections[0].rect.bottom = left_y;
    }
    let stack_top = if m.globals.len > 0 { left_y + 8.0 } else { 0.0 };
    out.sections[1].title_rect.top = stack_top;
    out.sections[1].title_rect.bottom = stack_top + title_h;
    left_y = stack_top + title_h;
    for (idx, f) in m.frames.iter().enumerate() {
        let start = left_y;
        left_y = layout_range(
            inputs,
            f.cells,
            left_x + 10.0,
            left_y + title_h,
            col_w - 20.0,
            0,
            &mut out,
        ) + 8.0;
        out.frames.push(FrameLayout {
            rect: Rect {
                left: left_x + 4.,
                top: start,
                right: left_x + col_w - 4.,
                bottom: left_y,
            },
            title_rect: Rect {
                left: left_x + 4.,
                top: start,
                right: left_x + col_w - 4.,
                bottom: start + title_h,
            },
            frame: idx,
            active: idx + 1 == m.frames.len(),
        });
    }
    out.sections[1].rect = Rect {
        left: left_x,
        top: stack_top,
        right: left_x + col_w,
        bottom: left_y,
    };
    heap_y = layout_range(
        inputs,
        m.heap,
        right_x + 8.0,
        heap_y,
        heap_w - 16.0,
        0,
        &mut out,
    ) + 6.0;
    out.sections[2].rect.bottom = heap_y;
    out.sections[0].rect.bottom = out.sections[0].rect.bottom.max(title_h);
    let height = left_y.max(heap_y).max(title_h);
    out.content_size = (viewport_w.max(right_x + heap_w), height);
    out
}

fn layout_range(
    inputs: Inputs<'_>,
    range: CellRange,
    x: f32,
    y: f32,
    w: f32,
    depth: u16,
    out: &mut MemoryLayout,
) -> f32 {
    let mut cy = y;
    for id in range.indices() {
        cy = layout_cell(inputs, id as u32, x, cy, w, depth, out) + 5.0;
    }
    cy
}

fn leaf(c: &Cell) -> bool {
    c.children.is_none_or(|r| r.len == 0)
}
fn layout_cell(
    inputs: Inputs<'_>,
    id: u32,
    x: f32,
    y: f32,
    w: f32,
    depth: u16,
    out: &mut MemoryLayout,
) -> f32 {
    let Inputs {
        m,
        metrics,
        max_value_w,
    } = inputs;
    let c = m.cells.cell(id);
    let name = m.cells.get(c.name);
    let value = m.cells.get(c.display_value);
    out.id_to_cell.insert(c.id, id);
    let hline = metrics.line_h.max(15.0);
    let pad = metrics.pad_x.max(6.0);
    let hidden_string_children = c.container_kind.is_some_and(|k| m.cells.get(k) == "string");
    let visible_children = if hidden_string_children {
        None
    } else {
        c.children.filter(|r| r.len > 0)
    };
    let has_children = visible_children.is_some();
    let base_h = if has_children {
        hline + 2.0 * metrics.pad_y + 4.0
    } else {
        hline + 2.0 * metrics.pad_y
    };
    let row_h = if has_children {
        hline + 2.0 * metrics.pad_y
    } else {
        base_h
    };
    let value_w = value.chars().count() as f32 * metrics.char_w;

    let value_rect = Rect {
        left: x + pad,
        top: y + metrics.pad_y,
        right: x + w - pad,
        bottom: y + row_h - metrics.pad_y,
    };
    let name_chars = name.chars().count() as f32;
    let name_rect = Rect {
        left: x + pad,
        top: y + metrics.pad_y,
        right: (x + pad + name_chars * metrics.char_w).min(x + w - pad),
        bottom: y + row_h - metrics.pad_y,
    };
    // A full C++ type can be hundreds of characters. Only draw the badge
    // when both it and the value fit. The tooltip always has the full type.
    let tx = name_rect.right + metrics.char_w;
    let type_rect = c.ty.and_then(|t| {
        let right = tx + box_width(m.cells.get(t), 0., 3., metrics);
        (right + metrics.char_w + value_w <= value_rect.right
            && !has_children
            && !hidden_string_children)
            .then_some(Rect {
                left: tx,
                top: value_rect.top,
                right,
                bottom: value_rect.bottom,
            })
    });
    let value_start = type_rect.map(|r| r.right).unwrap_or(name_rect.right) + metrics.char_w;
    let clamped = value_w > max_value_w.min(value_rect.right - value_start);
    let mut bottom = y + base_h;
    if let Some(kids) = visible_children {
        let start = bottom;
        let all_leaf = kids.indices().all(|j| leaf(m.cells.cell(j as u32)));
        if all_leaf && kids.len > 1 && c.container_kind.is_some() {
            let max_label = kids
                .indices()
                .map(|j| {
                    let k = m.cells.cell(j as u32);
                    box_width(m.cells.get(k.name), 0., pad, metrics)
                        + box_width(m.cells.get(k.display_value), 0., 4., metrics)
                })
                .fold(metrics.char_w * 12., f32::max);
            let n = (kids.len as usize).min(((w - 4.) / (max_label + 4.)).floor().max(1.) as usize);
            let cw = ((w - 8.0 - (n.saturating_sub(1) as f32 * 4.0)) / n as f32).max(24.0);
            for (i, j) in kids.indices().enumerate() {
                let row = i / n;
                let col = i % n;
                let cx = x + 4.0 + col as f32 * (cw + 4.0);
                let cy = start + row as f32 * (hline + 2.0 * metrics.pad_y + 4.0);
                bottom = bottom.max(layout_cell(
                    inputs,
                    j as u32,
                    cx,
                    cy,
                    cw,
                    depth.saturating_add(1),
                    out,
                ));
            }
            bottom = start
                + ((kids.len as usize).div_ceil(n) as f32) * (hline + 2.0 * metrics.pad_y + 4.0);
        } else {
            bottom = layout_range(
                inputs,
                kids,
                x + 8.0,
                start,
                (w - 16.0).max(108.),
                depth.saturating_add(1),
                out,
            );
        }
        bottom += metrics.pad_y;
    }
    let rect = Rect {
        left: x,
        top: y,
        right: x + w,
        bottom,
    };
    let b = BoxLayout {
        cell: id,
        rect,
        name_rect,
        value_rect,
        type_rect,
        depth,
        clamped,
        composite: has_children,
    };
    out.boxes.push(b);
    out.ports.insert(id, rect);
    out.targets.insert(id, rect);
    if hidden_string_children {
        // A pointer to an individual character still has a visible owner.
        for j in c.children.unwrap_or_default().indices() {
            out.id_to_cell.insert(m.cells.cell(j as u32).id, id);
        }
    }
    if c.unresolved == Some(true) {
        out.unresolved.push(Rect {
            left: x + w,
            top: y,
            right: x + w,
            bottom,
        });
    }

    bottom
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::model::{CellArena, Kind, Source};
    fn fixture(value: &str) -> VisualMemory {
        let mut a = CellArena::default();
        let range = a.alloc(1);
        let id = a.str("stack-main-x");
        let name = a.str("x");
        let val = a.str(value);
        let c = a.cell_mut(range.start);
        c.id = id;
        c.name = name;
        c.display_value = val;
        c.kind = Kind::Scalar;
        c.source = Source::Stack;
        VisualMemory {
            globals: CellRange::default(),
            frames: vec![],
            heap: range,
            links: vec![],
            cells: a,
        }
    }
    #[test]
    fn wide_values_are_clamped_and_scroll() {
        let m = fixture(&"x".repeat(1000));
        let l = layout_memory(&m, &Metrics::for_font_px(12.), 360., 120.);
        assert!(l.boxes[0].clamped);
        assert!(l.boxes[0].rect.width() <= 172.);
    }
    #[test]
    fn boxes_do_not_overlap_within_section() {
        let mut m = fixture("1");
        let r = m.cells.alloc(1);
        let id = m.cells.str("stack-y");
        let name = m.cells.str("y");
        let val = m.cells.str("2");
        let c = m.cells.cell_mut(r.start);
        c.id = id;
        c.name = name;
        c.display_value = val;
        m.heap.len = 2;
        let l = layout_memory(&m, &Metrics::for_font_px(12.), 360., 120.);
        let mut b = l.boxes.clone();
        b.sort_by(|a, b| a.rect.top.total_cmp(&b.rect.top));
        assert!(b[1].rect.top >= b[0].rect.bottom);
    }
}
