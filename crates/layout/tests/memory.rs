//! The memory view's box model against the site's numbers. Expected
//! values are the web reference's rects (`~/.cache/cpp-tutor/ui-parity/web`)
//! made relative to the memory region's top-left (726, 170.59) at 1440x900.
use engine::model::{CellRange, Kind, VisualFrame, VisualMemory};
use layout::{layout_memory, Border, ChildrenKind, MemoryOptions, Rect, DATA_PX};

/// Builds one cell; `kids` are the arena indices of its (contiguous)
/// children.
struct B<'a>(&'a mut VisualMemory);
impl B<'_> {
    fn cell(&mut self, id: &str, name: &str, value: &str, ty: Option<&str>, kind: Kind) -> u32 {
        let i = self.0.cells.alloc(1).start;
        let (id, name, value) = (
            self.0.cells.str(id),
            self.0.cells.str(name),
            self.0.cells.str(value),
        );
        let ty = ty.map(|t| self.0.cells.str(t));
        let c = self.0.cells.cell_mut(i);
        (c.id, c.name, c.display_value, c.ty, c.kind) = (id, name, value, ty, kind);
        i
    }
    fn kids(&mut self, owner: u32, range: CellRange, container: &str) {
        let k = self.0.cells.str(container);
        let c = self.0.cells.cell_mut(owner);
        c.children = Some(range);
        c.container_kind = Some(k);
    }
    /// `n` scalar children `[i]` of type `ty`, valued by `value(i)`.
    fn scalars(
        &mut self,
        owner: &str,
        n: u32,
        ty: Option<&str>,
        value: impl Fn(u32) -> String,
    ) -> CellRange {
        let range = self.0.cells.alloc(n);
        for i in 0..n {
            let j = range.start + i;
            let (id, name, v) = (
                self.0.cells.str(&format!("{owner}/{i}")),
                self.0.cells.str(&format!("[{i}]")),
                self.0.cells.str(&value(i)),
            );
            let ty = ty.map(|t| self.0.cells.str(t));
            let c = self.0.cells.cell_mut(j);
            (c.id, c.name, c.display_value, c.ty) = (id, name, v, ty);
        }
        range
    }
}
/// `main`'s frame holding the top-level cells `tops` (contiguous).
fn frame(m: &mut VisualMemory, cells: CellRange) {
    let (id, name) = (m.cells.str("main"), m.cells.str("main"));
    m.frames.push(VisualFrame { id, name, cells });
}
fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.05
}
fn assert_rect(r: Rect, x: f32, y: f32, w: f32, h: f32) {
    let (ox, oy) = (726., 170.59);
    assert!(
        near(r.left + ox, x) && near(r.top + oy, y) && near(r.width(), w) && near(r.height(), h),
        "got [{}, {}, {}, {}], want [{x}, {y}, {w}, {h}]",
        r.left + ox,
        r.top + oy,
        r.width(),
        r.height()
    );
}

/// `stl-deque`: `deque<int> d` with three ints.
fn deque() -> VisualMemory {
    let mut m = VisualMemory::default();
    let top = m.cells.alloc(1);
    let mut b = B(&mut m);
    let d = top.start;
    let range = b.scalars("d", 3, Some("int"), |i| i.to_string());
    {
        let (id, name, v) = (
            b.0.cells.str("d"),
            b.0.cells.str("d"),
            b.0.cells.str("deque<int> · 3"),
        );
        let c = b.0.cells.cell_mut(d);
        (c.id, c.name, c.display_value, c.kind) = (id, name, v, Kind::Container);
    }
    b.kids(d, range, "deque");
    frame(&mut m, top);
    m
}

#[test]
fn cell_padding_is_4_2() {
    // A plain `.cell` (a heap object's) is padded 4px 2px and unbordered.
    let mut m = VisualMemory::default();
    let mut b = B(&mut m);
    let x = b.cell("heap-x", "x", "1", Some("int"), Kind::Scalar);
    m.heap = CellRange { start: x, len: 1 };
    let l = layout_memory(&m, DATA_PX, 714., &MemoryOptions::default());
    let bx = l.boxes.iter().find(|b| b.cell == x).unwrap();
    assert_eq!(bx.border, Border::None);
    assert!(near(bx.name_rect.left - bx.rect.left, 2.));
    assert!(near(bx.name_rect.top - bx.rect.top, 4.));
    assert!(near(bx.rect.height(), 4. + 18. + 4.));
    // The heap pane's `.frame-cells` starts 10 + 16.5 + 10 + 4 down and
    // 10 + 8 in from the heap pane.
    assert!(near(bx.rect.top, 40.5));
    assert!(near(bx.rect.left, l.heap.rect.left + 18.));
    // A stack frame's top-level cell is the bordered 6px 8px bento box.
    let l = layout_memory(&deque(), DATA_PX, 714., &MemoryOptions::default());
    let d = l.boxes.last().unwrap();
    assert_eq!(d.border, Border::All);
    assert_rect(d.rect, 745., 237.59, 318., 62.);
    assert_rect(d.name_rect, 754., 244.59, 7.2, 18.);
}

#[test]
fn cell_value_left_aligned_after_tag() {
    // `stl-deque` d/[0]: in a grid tile the value follows the type tag
    // (8px gaps) instead of being pushed to the right edge.
    let l = layout_memory(&deque(), DATA_PX, 714., &MemoryOptions::default());
    let tile = l.boxes[0];
    assert_rect(tile.rect, 754., 268.59, 86.81, 24.);
    assert_rect(tile.name_rect, 761., 271.59, 21.6, 18.);
    assert_rect(tile.type_rect.unwrap(), 790.61, 272.09, 28., 17.);
    assert_rect(tile.value_rect, 826.61, 271.59, 7.2, 18.);
    // The container's own summary is the line's auto margin: right-aligned.
    let d = l.boxes.last().unwrap();
    assert_rect(d.value_rect, 953.19, 244.59, 100.8, 18.);
    let (children, kind) = d.children.unwrap();
    assert_eq!(kind, ChildrenKind::Grid);
    assert_rect(children, 754., 268.59, 300., 24.);
    assert_rect(l.boxes[2].rect, 935.63, 268.59, 86.81, 24.);
}

#[test]
fn frame_header_white_with_blue_name() {
    // `.frame-name` spans the frame inside its border, 4px 8px padding
    // round an 11px x 1.5 line, then its dotted bottom rule; the current
    // frame is the solid blue one. (The view paints no fill: white panel,
    // blue name; pinned in crates/app/tests/scene.rs.)
    let l = layout_memory(&deque(), DATA_PX, 714., &MemoryOptions::default());
    let f = l.frames[0];
    assert!(f.active);
    assert_eq!(f.frame, Some(0));
    assert_rect(f.rect, 736., 207.09, 336., 97.5);
    assert_rect(f.title_rect, 737., 208.09, 334., 25.5);
    assert_rect(l.stack.title_rect, 736., 180.59, 336., 16.5);
    assert_rect(l.stack.rect, 726., 170.59, 357., 144.);
    assert_rect(l.divider, 1083., 170.59, 6., 144.);
    assert_rect(l.heap.rect, 1089., 170.59, 351., 144.);
}

#[test]
fn wide_values_clamp_like_site() {
    // `stl/wide-values` at line 9: `string s(1000, 'x')` with s[999] just
    // changed, so its glyphs show. The box keeps the column width (318);
    // the value takes a line of its own and overflows it at full width,
    // so the pane scrolls sideways (the site's `.mem-region` overflow).
    let mut m = VisualMemory::default();
    let top = m.cells.alloc(1);
    let mut b = B(&mut m);
    let s = top.start;
    let quoted = format!("\"{}y\"", "x".repeat(999));
    let range = b.scalars("s", 1000, None, |i| {
        if i == 999 {
            "y".into()
        } else {
            "x".into()
        }
    });
    {
        let (id, name, v) = (
            b.0.cells.str("s"),
            b.0.cells.str("s"),
            b.0.cells.str(&quoted),
        );
        let c = b.0.cells.cell_mut(s);
        (c.id, c.name, c.display_value, c.kind) = (id, name, v, Kind::Container);
    }
    b.kids(s, range, "string");
    frame(&mut m, top);
    let last = range.start + 999;
    let opts = MemoryOptions {
        char_view: &|i| (i == s).then_some(false),
        changed: &|i| i == last,
        ..Default::default()
    };
    let l = layout_memory(&m, DATA_PX, 714., &opts);
    let bx = l.boxes.iter().find(|b| b.cell == s).unwrap();
    assert_rect(bx.rect, 745., 237.59, 318., 1817.39);
    assert!(bx.clamped);
    assert_rect(bx.value_rect, 754., 270.59, 7214.4, 18.);
    assert_rect(l.chips[0].rect, 993.77, 296.59, 60.23, 17.4);
    let (children, kind) = bx.children.unwrap();
    assert_eq!(kind, ChildrenKind::StringChars);
    assert_rect(children, 754., 319.99, 300., 1728.);
    let glyph = |n: u32| {
        l.boxes
            .iter()
            .find(|b| b.cell == range.start + n)
            .unwrap()
            .rect
    };
    assert_rect(glyph(1), 774.2, 319.99, 21.2, 24.);
    assert_rect(glyph(14), 754., 343.99, 21.2, 24.);
    assert!(l.content_size.0 > 7000.);
    // Without the changed glyph, a long string stays behind its chip.
    let opts = MemoryOptions {
        changed: &|_| false,
        ..opts
    };
    let l = layout_memory(&m, DATA_PX, 714., &opts);
    assert_eq!(l.more.len(), 1);
    assert_eq!(l.more[0].text(), "show 1000 chars");
    assert_eq!(l.boxes.len(), 1);
}

#[test]
fn data_text_scales_with_the_font_setting() {
    // R16: S/M/L draw data text at 11, 12 and 14 px, and every length
    // scales with it.
    let m = deque();
    let at = |px: f32| layout_memory(&m, px, 714. * px / 12., &MemoryOptions::default());
    let base = at(12.);
    for px in [11., 12., 14.] {
        let l = at(px);
        let k = px / 12.;
        assert!(near(l.k * DATA_PX, px));
        assert_eq!(l.boxes.len(), base.boxes.len());
        for (a, b) in l.boxes.iter().zip(&base.boxes) {
            for (p, q) in [
                (a.rect, b.rect),
                (a.value_rect, b.value_rect),
                (a.name_rect, b.name_rect),
            ] {
                assert!(near(p.left, q.left * k) && near(p.top, q.top * k));
                assert!(near(p.width(), q.width() * k) && near(p.height(), q.height() * k));
            }
        }
    }
}

#[test]
fn containers_collapse_past_eight_children() {
    let mut m = VisualMemory::default();
    let top = m.cells.alloc(1);
    let mut b = B(&mut m);
    let v = top.start;
    let range = b.scalars("v", 10, Some("bool"), |_| "true".into());
    {
        let (id, name, val) = (
            b.0.cells.str("v"),
            b.0.cells.str("test"),
            b.0.cells.str("vector<bool> · 10"),
        );
        let c = b.0.cells.cell_mut(v);
        (c.id, c.name, c.display_value, c.kind) = (id, name, val, Kind::Container);
    }
    b.kids(v, range, "vector");
    frame(&mut m, top);
    let l = layout_memory(&m, DATA_PX, 714., &MemoryOptions::default());
    assert_eq!(l.boxes.len(), 9);
    assert_eq!(l.more[0].text(), "… 2 more");
    // stl-vector-bool: the chip is its own flex line, 6px in.
    assert!(near(l.more[0].rect.left + 726., 760.));
    let opts = MemoryOptions {
        expanded: &|i| i == v,
        ..Default::default()
    };
    let l = layout_memory(&m, DATA_PX, 714., &opts);
    assert_eq!(l.boxes.len(), 11);
    assert!(l.more.is_empty());
}
