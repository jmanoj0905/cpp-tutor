use engine::model::Kind;
use engine::model::{Addr, CellRange, Link, VisualMemory};
use layout::{edges, layout_memory, MemoryOptions, Point};
#[test]
fn ports_and_targets_move_together_and_unresolved_links_are_dashed() {
    let mut m = VisualMemory::default();
    let cells = m.cells.alloc(3);
    m.globals = CellRange {
        start: cells.start,
        len: 2,
    };
    m.heap = CellRange {
        start: cells.start + 2,
        len: 1,
    };
    let from = m.cells.str("ptr");
    let dangling = m.cells.str("dangling");
    let to = m.cells.str("target");
    m.cells.cell_mut(0).id = from;
    m.cells.cell_mut(1).id = dangling;
    m.cells.cell_mut(1).unresolved = Some(true);
    m.cells.cell_mut(0).kind = Kind::Reference;
    m.cells.cell_mut(1).kind = Kind::Reference;
    m.cells.cell_mut(2).id = to;
    m.links.push(Link {
        from_id: from,
        to_id: to,
        from_name: from,
        target_address: Addr::Num(12),
    });
    let layout = layout_memory(&m, 12., 680., &MemoryOptions::default());
    // The globals box heads the stack pane, under its title.
    assert!(layout.frames[0].frame.is_none());
    assert!(layout.frames[0].rect.top >= layout.stack.title_rect.bottom);
    let e = edges(&layout, &m.links, Point::default());
    assert_eq!(e.len(), 2);
    assert!(e[0].resolved);
    assert!(!e[1].resolved);
    assert_eq!(e[0].from.x, layout.ports[&0].right);
    assert_eq!(e[0].to.x, layout.targets[&2].left);
    let shifted = edges(&layout, &m.links, Point { x: 12., y: 20. });
    for (a, b) in e.iter().zip(&shifted) {
        assert_eq!(a.from.x - 12., b.from.x);
        assert_eq!(a.to.y - 20., b.to.y);
        assert_eq!(a.ctrl[0].x - 12., b.ctrl[0].x);
    }
}
#[test]
fn ten_thousand_values() {
    let mut m = VisualMemory::default();
    m.globals = m.cells.alloc(1);
    let range = m.cells.alloc(10000);
    m.cells.cell_mut(0).children = Some(range);
    m.cells.cell_mut(0).container_kind = Some(m.cells.str("vector"));
    let val = m.cells.str("42");
    for i in range.indices() {
        let name = m.cells.fmt(format_args!("[{i}]"));
        let c = m.cells.cell_mut(i as u32);
        c.id = name;
        c.name = name;
        c.display_value = val;
    }
    let mut times = Vec::new();
    for _ in 0..15 {
        let start = std::time::Instant::now();
        // Opened past its "… N more" chip: every value is laid out.
        let opts = MemoryOptions {
            expanded: &|_| true,
            ..Default::default()
        };
        let result = layout_memory(&m, 12., 710., &opts);
        times.push(start.elapsed());
        assert_eq!(result.boxes.len(), 10001);
    }
    times.sort();
    eprintln!("10k layout median {:?}", times[7]);
}

fn assert_distinct_lanes(arrows: &[layout::Edge]) {
    for (n, a) in arrows.iter().enumerate() {
        for b in &arrows[..n] {
            for pair in a.points().windows(2) {
                for other in b.points().windows(2) {
                    let (p, q, r, s) = (pair[0], pair[1], other[0], other[1]);
                    let overlap = |a: f32, b: f32, c: f32, d: f32| {
                        a.min(b).max(c.min(d)) < a.max(b).min(c.max(d))
                    };
                    assert!(
                        !(p.x == q.x && r.x == s.x && p.x == r.x && overlap(p.y, q.y, r.y, s.y)
                            || p.y == q.y
                                && r.y == s.y
                                && p.y == r.y
                                && overlap(p.x, q.x, r.x, s.x)),
                        "shared segment from {} and {}: {pair:?} and {other:?}",
                        a.from_cell,
                        b.from_cell
                    );
                }
            }
        }
    }
}

#[test]
fn independent_channels_for_stack_heap_tiles_and_diagrams() {
    use engine::model::PointerState;
    use layout::{Rect, ShapeSpec};
    for kind in ["heap", "stack", "tiles", "shape"] {
        for count in [8, 13] {
            let mut m = VisualMemory::default();
            let stack = m.cells.alloc(
                count
                    + if kind == "stack" {
                        count
                    } else {
                        u32::from(kind == "tiles")
                    },
            );
            m.globals = stack;
            let start = if kind == "stack" {
                count
            } else {
                m.cells.alloc(count).start
            };
            let targets = CellRange { start, len: count };
            if kind == "tiles" {
                let id = m.cells.str("a");
                let c = m.cells.cell_mut(count);
                c.id = id;
                c.kind = Kind::Array;
                c.children = Some(targets);
            } else if kind != "stack" {
                m.heap = targets;
            }
            let mut nodes = Vec::new();
            for i in 0..count {
                let id = m.cells.fmt(format_args!("item{i}"));
                m.cells.cell_mut(start + i).id = id;
                let x = i as f32 * 48.;
                nodes.push((
                    start + i,
                    Rect {
                        left: x,
                        top: 0.,
                        right: x + 40.,
                        bottom: 42.,
                    },
                ));
            }
            for i in 0..count {
                let j = start + if i < 3 { 0 } else { count - i };
                let from = m.cells.fmt(format_args!("p{i}"));
                let c = m.cells.cell_mut(i);
                c.id = from;
                c.kind = Kind::Reference;
                c.pointer = PointerState::Target(j);
                m.links.push(Link {
                    from_id: from,
                    from_name: from,
                    to_id: m.cells.cell(j).id,
                    target_address: Addr::Num(j as u64),
                });
            }
            let shapes = [ShapeSpec {
                zoom: 1.,
                title: "List",
                canvas: (48. * count as f32, 42.),
                nodes: &nodes,
                detail: None,
            }];
            let l = layout_memory(
                &m,
                12.,
                1536.,
                &MemoryOptions {
                    shapes: if kind == "shape" { &shapes } else { &[] },
                    consumed: &|_| kind == "shape",
                    expanded: &|_| true,
                    ..Default::default()
                },
            );
            let arrows = edges(&l, &m.links, Point::default());
            assert_eq!(arrows.len(), count as usize, "{kind}");
            assert_distinct_lanes(&arrows);
            for a in arrows {
                let target = l.targets[&a.to_cell.unwrap()];
                assert!(
                    a.to.x >= target.left
                        && a.to.x <= target.right
                        && a.to.y >= target.top
                        && a.to.y <= target.bottom
                );
                if kind == "shape" {
                    assert!(a.ctrl[2].y < l.shapes[0].scroll.bottom);
                }
                if kind == "tiles" {
                    assert!(a.ctrl[2].y < l.boxes.last().unwrap().rect.bottom);
                }
            }
        }
    }
}
