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
