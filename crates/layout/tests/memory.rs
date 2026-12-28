//! Geometry contracts for responsive memory rows and disclosure.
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
fn cell_padding_is_4_8() {
    // A plain `.cell` (a heap object's) is padded 4px 8px and unbordered.
    let mut m = VisualMemory::default();
    let mut b = B(&mut m);
    let x = b.cell("heap-x", "x", "1", Some("int"), Kind::Scalar);
    m.heap = CellRange { start: x, len: 1 };
    let l = layout_memory(&m, DATA_PX, 714., &MemoryOptions::default());
    let bx = l.boxes.iter().find(|b| b.cell == x).unwrap();
    assert_eq!(bx.border, Border::None);
    assert!(near(bx.name_rect.left - bx.rect.left, 8.));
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
    assert!(near(d.name_rect.left - d.rect.left, 8.));
}

#[test]
fn equal_tiles_and_indices_replace_repeated_type_tags() {
    let l = layout_memory(&deque(), 12., 714., &MemoryOptions::default());
    let parent = l.boxes.last().unwrap();
    let (children, kind) = parent.children.unwrap();
    assert_eq!(kind, ChildrenKind::Grid);
    for (j, t) in l.boxes[..3].iter().enumerate() {
        assert_eq!(t.index, Some(j));
        assert_eq!(t.type_rect, None);
        assert!(near(t.rect.left, children.left + j as f32 * t.rect.width()));
        assert!(near(t.name_rect.bottom, t.rect.top));
        assert!(near(t.value_rect.width(), t.rect.width()));
    }
    assert_eq!(l.value(parent), "deque<int>, 3 items");
}

#[test]
fn active_header_spans_full_width_without_heap() {
    let l = layout_memory(&deque(), 12., 714., &MemoryOptions::default());
    let f = l.frames[0];
    assert!(f.active && !f.folded);
    assert_eq!(f.frame, Some(0));
    assert_eq!(f.title_rect.width(), f.rect.width() - 2.);
    assert_eq!(l.stack.rect.width(), 714.);
    assert_eq!(l.divider.width(), 0.);
    assert_eq!(l.heap.rect.width(), 0.);
}

#[test]
fn wide_strings_stay_inside_the_frame() {
    // `stl/wide-values` at line 9: `string s(1000, 'x')` with s[999] just
    // changed, so its glyphs show. The full text remains available on hover.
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
        chars: &|i| (i == s).then_some(true),
        changed: &|i| i == last,
        ..Default::default()
    };
    let l = layout_memory(&m, DATA_PX, 714., &opts);
    let bx = l.boxes.iter().find(|b| b.cell == s).unwrap();
    assert!(bx.clamped);
    assert!(bx.value_rect.right <= bx.rect.right);
    assert_eq!(l.value(bx), quoted);
    assert_eq!(bx.children.unwrap().1, ChildrenKind::StringChars);
    assert!(l.boxes.iter().any(|b| b.cell == last && b.tinted));
    assert_eq!(l.content_size.0, 714.);
    // Without the changed glyph, the first complete row stays visible.
    let opts = MemoryOptions {
        changed: &|_| false,
        ..opts
    };
    let l = layout_memory(&m, DATA_PX, 714., &opts);
    assert_eq!(l.more.len(), 1);
    let shown = l.boxes.len() - 1;
    assert!(shown > 8 && shown < 1000);
    assert_eq!(l.more[0].count, 1000 - shown);
    assert_eq!(l.boxes[shown - 1].index, Some(shown - 1));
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
fn containers_fold_only_at_whole_rows() {
    let mut m = VisualMemory::default();
    let top = m.cells.alloc(1);
    let mut b = B(&mut m);
    let v = top.start;
    let range = b.scalars("v", 60, Some("bool"), |_| "true".into());
    {
        let (id, name, val) = (
            b.0.cells.str("v"),
            b.0.cells.str("test"),
            b.0.cells.str("vector<bool> · 60"),
        );
        let c = b.0.cells.cell_mut(v);
        (c.id, c.name, c.display_value, c.kind) = (id, name, val, Kind::Container);
    }
    b.kids(v, range, "vector");
    frame(&mut m, top);
    let l = layout_memory(&m, DATA_PX, 714., &MemoryOptions::default());
    let shown = l.boxes.len() - 1;
    assert!(shown >= 8 && shown < 60);
    assert_eq!(l.more[0].count, 60 - shown);
    assert!(l.more[0].rect.top >= l.boxes[shown - 1].rect.bottom);
    let opts = MemoryOptions {
        expanded: &|i| i == v,
        ..Default::default()
    };
    let l = layout_memory(&m, DATA_PX, 714., &opts);
    assert_eq!(l.boxes.len(), 61);
    assert!(l.more.is_empty());
}

#[test]
fn heap_wrapper_and_object_land_on_the_same_shape_node() {
    let mut m = VisualMemory::default();
    let mut b = B(&mut m);
    let root = b.cell("heap-x", "0xa", "Node[1]", None, Kind::Array);
    let object = b.cell("obj", "[0]", "Node", Some("Node"), Kind::Struct);
    m.heap = CellRange {
        start: root,
        len: 1,
    };
    m.cells.cell_mut(root).children = Some(CellRange {
        start: object,
        len: 1,
    });
    let nodes = [(
        root,
        Rect {
            left: 0.,
            top: 0.,
            right: 80.,
            bottom: 42.,
        },
    )];
    let shapes = [layout::ShapeSpec {
        zoom: 1.,
        title: "Node",
        canvas: (80., 42.),
        nodes: &nodes,
        detail: None,
    }];
    let l = layout_memory(
        &m,
        12.,
        714.,
        &MemoryOptions {
            shapes: &shapes,
            consumed: &|i| i == root,
            ..Default::default()
        },
    );
    assert_eq!(l.targets.get(&object), Some(&l.targets[&root]));
    assert!(l.vertical.contains(&object));
}

#[test]
fn pointer_addresses_do_not_resize_or_rewrap_indexed_values() {
    use engine::model::{Addr, PointerState};
    let mut m = VisualMemory::default();
    let tops = m.cells.alloc(2);
    let mut b = B(&mut m);
    let ch = b.scalars("a", 40, Some("int"), |i| i.to_string());
    b.kids(tops.start, ch, "vector");
    let p = tops.start + 1;
    m.cells.cell_mut(p).kind = Kind::Reference;
    frame(&mut m, tops);
    let lay = |m: &VisualMemory| {
        layout_memory(
            m,
            12.,
            350.,
            &MemoryOptions {
                expanded: &|_| true,
                ..Default::default()
            },
        )
    };
    let first = lay(&m);
    for j in [ch.start, ch.start + 12, ch.start + 39] {
        m.cells.cell_mut(j).address = Some(Addr::Num(0x1fff000abc));
        m.cells.cell_mut(p).pointer = PointerState::Target(j);
        let l = lay(&m);
        for (a, b) in first
            .boxes
            .iter()
            .zip(&l.boxes)
            .filter(|(a, _)| a.index.is_some())
        {
            assert_eq!(a.rect.width(), b.rect.width());
            assert_eq!(a.rect.left, b.rect.left);
            assert_eq!(a.rect.height(), b.rect.height());
        }
        let r = l.addresses.iter().find(|(i, _)| *i == j).unwrap().1;
        assert!(r.width() >= 72.);
        assert!(r.top > l.targets[&j].bottom);
        assert!(r.right <= l.stack.rect.right);
    }
}

#[test]
fn variables_stand_over_the_elements_they_point_at() {
    use engine::analysis::indices::Marks;
    let mut m = deque();
    let array = m.frames[0].cells.start;
    let r = m.cells.cell(array).children.unwrap();
    let at = |names: &[(&str, usize)]| {
        vec![Marks {
            array,
            first: names.iter().map(|x| (x.0.to_owned(), x.1)).collect(),
            second: vec![],
            cell: None,
        }]
    };
    let lay = |m: &VisualMemory, marks: &[Marks]| {
        let opts = MemoryOptions {
            marks,
            ..Default::default()
        };
        layout_memory(m, DATA_PX, 714., &opts)
    };
    let l = lay(&m, &at(&[("lo", 0), ("mid", 2), ("hi", 2)]));
    let names: Vec<_> = l.marks.iter().map(|x| (x.cell, x.text.as_str())).collect();
    assert_eq!(names, [(r.start, "lo"), (r.start + 2, "mid hi")]);
    let mark = l.marks[0].rect;
    let cell = l.targets[&r.start];
    assert!(near(mark.left + mark.right, cell.left + cell.right));
    assert!(mark.bottom <= cell.top);
    // Too close to stand side by side: one goes over the other.
    let l = lay(&m, &at(&[("window_start", 0), ("window_end", 1)]));
    assert!(l.marks[1].rect.bottom <= l.marks[0].rect.top);
    // Their line stays while none of them is in range, so nothing jumps.
    let cell_top = |marks: &[Marks]| lay(&m, marks).targets[&r.start].top;
    assert_eq!(cell_top(&at(&[])), cell_top(&at(&[("lo", 0)])));
    assert!(cell_top(&[]) < cell_top(&at(&[])));

    // A long array is drawn as far as something points.
    m = VisualMemory::default();
    let top = m.cells.alloc(1);
    let mut b = B(&mut m);
    let range = b.scalars("d", 100, Some("int"), |i| i.to_string());
    b.0.cells.cell_mut(top.start).kind = Kind::Array;
    b.kids(top.start, range, "");
    frame(&mut m, top);
    let l = lay(&m, &at(&[("i", 60)]));
    assert!(l.targets.contains_key(&(range.start + 60)));
    assert!(!l.targets.contains_key(&(range.start + 99)));
}

/// `heap`, a queue of pairs that hold a pointer, 300 wide or so.
fn pairs() -> VisualMemory {
    let mut m = VisualMemory::default();
    let top = m.cells.alloc(1);
    let mut b = B(&mut m);
    let dv = "priority_queue<pair<int, Node*>> · 1";
    let v = b.scalars("q", 1, None, |_| "(2, -> 0x4E53570)".into());
    let parts = b.scalars("q/0", 2, Some("int"), |i| i.to_string());
    b.kids(v.start, parts, "pair");
    let (id, dv) = (b.0.cells.str("minHeap"), b.0.cells.str(dv));
    let c = b.0.cells.cell_mut(top.start);
    (c.id, c.name, c.display_value, c.kind) = (id, id, dv, Kind::Container);
    b.kids(top.start, v, "priority_queue");
    b.0.cells.cell_mut(v.start).kind = Kind::Container;
    // Something points at it, so it keeps its own rows.
    frame(&mut m, top);
    m
}

#[test]
fn a_long_type_wraps_and_a_pair_is_written_once() {
    let m = pairs();
    let l = layout_memory(&m, 12., 230., &MemoryOptions::default());
    let q = l.boxes.iter().find(|b| b.cell == 0).unwrap();
    let text = l.value(q);
    assert!(text.starts_with("priority_queue<pair<int, Node*>>, 1 item"));
    let per = (q.value_rect.width() / (DATA_PX * 0.6)).floor() as usize;
    let lines = (q.value_rect.height() / 18.).round() as usize;
    assert!(
        per * lines >= text.len(),
        "{per} × {lines} for {}",
        text.len()
    );
    let pair = l.boxes.iter().find(|b| b.cell == 1).unwrap();
    if !pair.hide_head {
        assert_eq!(l.value(pair), "");
    }
}

#[test]
fn addresses_inside_a_pair_read_like_any_other() {
    let m = pairs();
    let (text, _) = layout::value_text(&m, m.cells.cell(1));
    assert_eq!(text, "(2, 0x4e53570)");
}

/// `Node* p = new Node`: the block is headed `Node`, its fields under it.
#[test]
fn a_block_of_one_object_is_no_list() {
    let mut m = VisualMemory::default();
    let mut b = B(&mut m);
    let root = b.cell("heap-x", "0x4e53080", "Node[], 1 item", None, Kind::Array);
    let object = b.cell("heap-x/0", "[0]", "Node", Some("Node"), Kind::Struct);
    let fields = b.scalars("n", 2, Some("int"), |i| i.to_string());
    let one = |start| CellRange { start, len: 1 };
    m.heap = one(root);
    let c = m.cells.cell_mut(root);
    (c.children, c.length) = (Some(one(object)), Some(1));
    c.source = engine::model::Source::Heap;
    m.cells.cell_mut(object).children = Some(fields);
    let l = layout_memory(&m, 12., 714., &MemoryOptions::default());
    let bx = |i: u32| l.boxes.iter().find(|b| b.cell == i).unwrap();
    assert_eq!(l.value(bx(root)), "Node");
    assert!(bx(object).hide_head, "no `[0]` row");
    let gap = bx(fields.start).rect.top - bx(root).rect.top;
    assert!(gap < 40., "{gap}");
}

/// The leak's words sit beside `HEAP`, so a narrow heap gets fewer.
#[test]
fn a_leak_is_told_in_the_room_there_is() {
    let mut m = VisualMemory::default();
    m.heap = B(&mut m).scalars("0x4e53080", 1, Some("int"), |i| i.to_string());
    m.heap_use.ever = true;
    m.heap_use.live = 6;
    let ended = MemoryOptions {
        ended: true,
        ..Default::default()
    };
    let note = |w| layout_memory(&m, 12., w, &ended).heap_note;
    assert_eq!(note(900.), "6 blocks were never freed: a memory leak");
    assert_eq!(note(500.), "6 blocks never freed");
}

/// The names that point into a table are clear of its numbers and of each
/// other, and the table does not move when one comes or goes.
#[test]
fn names_beside_a_table_cover_none_of_its_numbers() {
    let m = deque();
    let d = m.frames[0].cells.start;
    let lay = |marks: [Vec<(String, usize)>; 2]| {
        let table = |i: u32| {
            (i == d).then(|| layout::DpSpec {
                name: "dp".into(),
                mode: "bottom-up".into(),
                rows: 3,
                cols: 5,
                headers: true,
                marks: marks.clone(),
                ..Default::default()
            })
        };
        let opts = MemoryOptions {
            dp_table: &table,
            ..Default::default()
        };
        layout_memory(&m, 12., 714., &opts).dp[0].clone()
    };
    let name = |n: &str, i| (n.to_owned(), i);
    let l = lay([vec![name("day", 1)], vec![name("last", 1), name("task", 2)]]);
    let apart = |a: &Rect, b: &Rect| {
        a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top
    };
    let names: Vec<Rect> = l
        .row_marks
        .iter()
        .chain(&l.col_marks)
        .map(|m| m.1)
        .collect();
    assert_eq!(names.len(), 3);
    for (k, a) in names.iter().enumerate() {
        for b in l
            .col_heads
            .iter()
            .chain(&l.row_heads)
            .chain(&names[k + 1..])
        {
            assert!(apart(a, b), "{a:?} on {b:?}");
        }
        assert!(a.left >= l.rect.left && a.right <= l.rect.right);
    }
    let one = lay([vec![name("i", 1)], vec![name("j", 1)]]);
    assert_eq!(lay(Default::default()).grid, one.grid);
}

/// Nobody can see where an arrow from a variable that is not shown ends.
#[test]
fn only_what_is_shown_points() {
    use engine::model::{Addr, PointerState};
    let mut m = VisualMemory::default();
    let tops = m.cells.alloc(2);
    let mut b = B(&mut m);
    let ch = b.scalars("a", 3, Some("int"), |i| i.to_string());
    b.kids(tops.start, ch, "vector");
    m.cells.cell_mut(ch.start + 1).address = Some(Addr::Num(0x1fff000abc));
    let p = m.cells.cell_mut(tops.start + 1);
    p.kind = Kind::Reference;
    p.pointer = PointerState::Target(ch.start + 1);
    frame(&mut m, tops);
    let addresses = |m: &VisualMemory| {
        let opts = MemoryOptions {
            show_internals: false,
            ..Default::default()
        };
        layout_memory(m, 12., 714., &opts).addresses.len()
    };
    assert_eq!(addresses(&m), 1);
    m.cells.cell_mut(tops.start + 1).internal = Some(true);
    assert_eq!(addresses(&m), 0);
}
