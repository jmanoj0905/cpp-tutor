//! Containers in containers, strings and binary heaps: one line per inner
//! list, text before boxes, and a tree in the queue's own box.
use engine::model::{Addr, CellRange, Kind, Link, PointerState, VisualFrame, VisualMemory};
use layout::{layout_memory, BoxLayout, ChildrenKind, Chip, MemoryLayout, MemoryOptions, Rect};

/// A value to build cells from.
enum V {
    Int(i32),
    Text(&'static str),
    Pair(Vec<V>),
    List(&'static str, Vec<V>),
    Map(Vec<(V, V)>),
}
use V::*;
fn show(v: &V) -> String {
    let all = |x: &[V]| x.iter().map(show).collect::<Vec<_>>().join(", ");
    match v {
        Int(n) => n.to_string(),
        Text(s) => format!("\"{s}\""),
        Pair(x) => format!("({})", all(x)),
        List(k, x) => format!("{k}<…> · {}", x.len()),
        Map(x) => format!("map<…> · {}", x.len()),
    }
}
fn fill(m: &mut VisualMemory, i: u32, name: &str, id: &str, v: &V) {
    let (n, d) = (m.cells.str(name), m.cells.str(&show(v)));
    let ident = m.cells.str(id);
    let int = m.cells.str("int");
    let c = m.cells.cell_mut(i);
    (c.id, c.name, c.display_value) = (ident, n, d);
    c.address = Some(Addr::Num(0x1000 + i as u64));
    let kids = |m: &mut VisualMemory, kind: &str, names: Vec<String>, vs: Vec<&V>| {
        let r = m.cells.alloc(vs.len() as u32);
        let k = m.cells.str(kind);
        let c = m.cells.cell_mut(i);
        (c.kind, c.container_kind, c.children) = (Kind::Container, Some(k), Some(r));
        c.length = Some(vs.len() as u32);
        for (j, (n, v)) in names.iter().zip(vs).enumerate() {
            fill(m, r.start + j as u32, n, &format!("{id}/{n}"), v)
        }
    };
    let index = |n: usize| (0..n).map(|j| format!("[{j}]")).collect();
    match v {
        Int(_) => {
            let c = m.cells.cell_mut(i);
            (c.kind, c.ty) = (Kind::Scalar, Some(int))
        }
        Text(s) => {
            let chars: Vec<V> = s.bytes().map(|b| Int(b as i32)).collect();
            kids(m, "string", index(chars.len()), chars.iter().collect())
        }
        Pair(x) => kids(
            m,
            "pair",
            vec!["first".into(), "second".into()],
            x.iter().collect(),
        ),
        List(k, x) => kids(m, k, index(x.len()), x.iter().collect()),
        Map(x) => {
            let r = m.cells.alloc(x.len() as u32);
            let k = m.cells.str("map");
            let c = m.cells.cell_mut(i);
            (c.kind, c.container_kind, c.children) = (Kind::Container, Some(k), Some(r));
            for (j, (a, b)) in x.iter().enumerate() {
                let e = r.start + j as u32;
                let kv = m.cells.alloc(2);
                let (n, p) = (m.cells.str(&format!("[{j}]")), m.cells.str("pair"));
                let ident = m.cells.str(&format!("{id}/{j}"));
                let c = m.cells.cell_mut(e);
                (c.id, c.name, c.kind) = (ident, n, Kind::Container);
                (c.container_kind, c.children) = (Some(p), Some(kv));
                fill(m, kv.start, "key", &format!("{id}/{j}/k"), a);
                fill(m, kv.start + 1, "value", &format!("{id}/{j}/v"), b);
            }
        }
    }
}
/// A frame of each group of variables, the last one running.
fn memory(frames: &[(&str, Vec<(&str, V)>)]) -> VisualMemory {
    let mut m = VisualMemory::default();
    for (f, vars) in frames {
        let cells: CellRange = m.cells.alloc(vars.len() as u32);
        for (j, (n, v)) in vars.iter().enumerate() {
            fill(&mut m, cells.start + j as u32, n, &format!("{f}/{n}"), v)
        }
        let (id, name) = (m.cells.str(f), m.cells.str(f));
        m.frames.push(VisualFrame { id, name, cells });
    }
    m
}
fn cell(m: &VisualMemory, id: &str) -> u32 {
    let all = m.cells.all_cells();
    let i = all.iter().position(|c| m.cells.get(c.id) == id);
    i.unwrap_or_else(|| panic!("no {id}")) as u32
}
fn of(l: &MemoryLayout, i: u32) -> &BoxLayout {
    let b = l.boxes.iter().find(|b| b.cell == i);
    b.unwrap_or_else(|| panic!("cell {i} is not drawn"))
}
fn within(a: &Rect, b: &Rect) -> bool {
    a.left >= b.left - 0.1
        && a.right <= b.right + 0.1
        && a.top >= b.top - 0.1
        && a.bottom <= b.bottom + 0.1
}
fn point(m: &mut VisualMemory, from: u32, to: u32) {
    let c = m.cells.cell_mut(from);
    c.kind = Kind::Reference;
    c.is_reference = true;
    c.pointer = PointerState::Target(to);
    let (from_id, from_name) = (c.id, c.name);
    let (to_id, target_address) = (m.cells.cell(to).id, m.cells.cell(to).address.unwrap());
    m.links.push(Link {
        from_id,
        from_name,
        to_id,
        target_address,
    });
}

/// The graph of the shortest-path example.
fn graph() -> V {
    let p = |a, b| Pair(vec![Int(a), Int(b)]);
    let row = |x| List("vector", x);
    List(
        "vector",
        vec![
            row(vec![p(1, 4), p(2, 1)]),
            row(vec![p(3, 1)]),
            row(vec![p(1, 2), p(3, 5)]),
            row(vec![p(4, 3)]),
            row(vec![]),
        ],
    )
}

#[test]
fn an_inner_list_is_one_line_and_a_pair_one_tile() {
    let m = memory(&[("main", vec![("graph", graph())])]);
    let l = layout_memory(&m, 12., 714., &MemoryOptions::default());
    let top = of(&l, cell(&m, "main/graph"));
    assert_eq!(l.value(top), "5 lists of (first, second)");
    assert_eq!(l.type_name(top), Some("vector<…>"));
    assert_eq!(top.children.unwrap().1, ChildrenKind::Matrix);
    let tile = |id: &str| l.targets[&cell(&m, &format!("main/graph/{id}"))];
    // Side by side, and under each other from row to row.
    assert_eq!(tile("[0]/[0]").top, tile("[0]/[1]").top);
    assert_eq!(tile("[0]/[0]").left, tile("[2]/[0]").left);
    assert_eq!(tile("[0]/[1]").left, tile("[2]/[1]").left);
    let (first, second) = (tile("[2]/[1]/first"), tile("[2]/[1]/second"));
    assert!(within(&first, &tile("[2]/[1]")) && within(&second, &tile("[2]/[1]")));
    assert!(first.right < second.left);
    let text = |id: &str| l.value(of(&l, cell(&m, &format!("main/graph/{id}"))));
    assert_eq!((text("[2]/[1]/first"), text("[2]/[1]/second")), ("3", "5"));
    let words: Vec<_> = l.glyphs.iter().map(|g| g.text).collect();
    assert_eq!(words.iter().filter(|t| **t == "(").count(), 6);
    assert_eq!(words.iter().filter(|t| **t == "empty").count(), 1);
    // It was 21 lines.
    assert!(top.rect.height() < 9. * 18., "{}", top.rect.height());
}

#[test]
fn only_the_changed_field_of_a_tile_is_marked() {
    let m = memory(&[("main", vec![("graph", graph())])]);
    let i = cell(&m, "main/graph/[0]/[1]/second");
    let opts = MemoryOptions {
        changed: &|j| i == j,
        ..Default::default()
    };
    let l = layout_memory(&m, 12., 714., &opts);
    let tinted: Vec<_> = l.boxes.iter().filter(|b| b.tinted).collect();
    assert_eq!(tinted.iter().map(|b| b.cell).collect::<Vec<_>>(), [i]);
}

#[test]
fn an_arrow_into_a_row_a_tile_or_a_field_keeps_the_rows() {
    for to in ["[2]", "[2]/[1]", "[2]/[1]/first"] {
        let mut m = memory(&[
            ("main", vec![("graph", graph())]),
            ("f", vec![("r", Int(0))]),
        ]);
        let (from, to) = (cell(&m, "f/r"), cell(&m, &format!("main/graph/{to}")));
        point(&mut m, from, to);
        let l = layout_memory(&m, 12., 714., &MemoryOptions::default());
        let top = of(&l, cell(&m, "main/graph"));
        assert_eq!(top.children.unwrap().1, ChildrenKind::Matrix);
        let (_, address) = *l.addresses.iter().find(|a| a.0 == to).unwrap();
        // The address has a line to itself.
        for b in l.boxes.iter().filter(|b| b.value_rect.width() > 0.) {
            let v = b.value_rect;
            assert!(
                v.bottom <= address.top + 0.1
                    || v.top >= address.bottom - 0.1
                    || v.left >= address.right
                    || v.right <= address.left,
                "{v:?} on {address:?}"
            );
        }
        let e = &layout::edges(&l, &m.links, Default::default())[0];
        let r = l.targets[&to];
        assert!(e.to.x >= r.left && e.to.x <= r.right && e.to.y >= r.top && e.to.y <= r.bottom);
    }
}

#[test]
fn a_table_has_rows_and_columns() {
    let row = |x: [i32; 3]| List("vector", x.map(Int).into());
    let grid = List("vector", vec![row([1, 2, 3]), row([4, 5, 6])]);
    let m = memory(&[("main", vec![("g", grid)])]);
    let l = layout_memory(&m, 12., 714., &MemoryOptions::default());
    assert_eq!(l.value(of(&l, cell(&m, "main/g"))), "2 rows, 3 columns");
    let heads = |b: &&BoxLayout| b.index.is_some() && b.name_rect.height() > 0.;
    assert_eq!(l.boxes.iter().filter(heads).count(), 3);
}

#[test]
fn a_map_to_lists_reads_across() {
    let row = |x: &[i32]| List("vector", x.iter().copied().map(Int).collect());
    let adj = Map(vec![
        (Int(1), row(&[2, 3])),
        (Int(2), row(&[])),
        (Text("b"), Pair(vec![Int(7), Int(8)])),
    ]);
    let m = memory(&[("main", vec![("adj", adj)])]);
    let l = layout_memory(&m, 12., 714., &MemoryOptions::default());
    let r = |id: &str| l.targets[&cell(&m, &format!("main/adj/{id}"))];
    let line = |a: Rect, b: Rect| (a.top - b.top).abs() < 4.;
    assert!(line(r("0/k"), r("0/v/[0]")) && line(r("0/v/[0]"), r("0/v/[1]")));
    assert!(line(r("2/k"), r("2/v/first")) && line(r("2/v/first"), r("2/v/second")));
    assert_eq!(l.value(of(&l, cell(&m, "main/adj/2/k"))), "\"b\"");
    assert!(l.glyphs.iter().any(|g| g.text == "empty"));
}

#[test]
fn a_pair_in_a_pair_stays_on_the_line_of_its_item() {
    let item = Pair(vec![Int(0), Pair(vec![Int(2), Int(1)])]);
    let m = memory(&[("main", vec![("q", List("priority_queue", vec![item]))])]);
    let l = layout_memory(&m, 12., 714., &MemoryOptions::default());
    let r = |id: &str| l.targets[&cell(&m, &format!("main/q/[0]/{id}"))];
    assert!((r("first").top - r("second/first").top).abs() < 4.);
    assert!((r("first").top - r("second/second").top).abs() < 4.);
}

#[test]
fn a_string_is_text_until_its_letters_are_wanted() {
    let m = memory(&[("main", vec![("s", Text("abc"))])]);
    let s = cell(&m, "main/s");
    let marks = [engine::analysis::indices::Marks {
        array: s,
        first: vec![("i".into(), 1)],
        second: vec![],
        cell: None,
    }];
    let lay = |asked: Option<bool>, pointed: bool| {
        let opts = MemoryOptions {
            char_chip: &|i| i == s,
            chars: &|i| asked.filter(|_| i == s),
            marks: if pointed { &marks } else { &[] },
            ..Default::default()
        };
        let l = layout_memory(&m, 12., 714., &opts);
        (of(&l, s).children.is_some(), l.chips[0].chip)
    };
    assert_eq!(lay(None, false), (false, Chip::CharView(false)));
    assert_eq!(lay(Some(true), false), (true, Chip::CharView(true)));
    // An index variable opens it; closing it by hand still wins.
    assert_eq!(lay(None, true), (true, Chip::CharView(true)));
    assert_eq!(lay(Some(false), true), (false, Chip::CharView(false)));
    assert_eq!(Chip::CharView(false).text(), "chars");
    assert_eq!(Chip::CharView(true).text(), "text");
}

#[test]
fn words_stand_side_by_side_and_open_as_a_board() {
    let words = List("vector", vec![Text("ab"), Text("cd")]);
    let m = memory(&[("main", vec![("w", words)])]);
    let (a, b) = (cell(&m, "main/w/[0]"), cell(&m, "main/w/[1]"));
    let l = layout_memory(&m, 12., 714., &MemoryOptions::default());
    assert_eq!(l.targets[&a].top, l.targets[&b].top);
    assert_eq!(l.value(of(&l, a)), "\"ab\"");
    let opts = MemoryOptions {
        chars: &|_| Some(true),
        ..Default::default()
    };
    let l = layout_memory(&m, 12., 714., &opts);
    let kind = of(&l, cell(&m, "main/w")).children.unwrap().1;
    assert_eq!(kind, ChildrenKind::Matrix);
    assert!(of(&l, cell(&m, "main/w/[1]/[0]")).char_box);
}

#[test]
fn an_arrow_to_a_letter_of_a_closed_string_ends_at_the_string() {
    let mut m = memory(&[("main", vec![("s", Text("abc")), ("p", Int(0))])]);
    let (p, letter) = (cell(&m, "main/p"), cell(&m, "main/s/[1]"));
    point(&mut m, p, letter);
    let l = layout_memory(&m, 12., 714., &MemoryOptions::default());
    assert!(of(&l, letter).char_box, "a pointer opens it");
    let opts = MemoryOptions {
        chars: &|_| Some(false),
        ..Default::default()
    };
    let l = layout_memory(&m, 12., 714., &opts);
    assert_eq!(l.targets[&letter], l.targets[&cell(&m, "main/s")]);
}

#[test]
fn callers_are_open_until_closed_by_hand() {
    let m = memory(&[("main", vec![("n", Int(3))]), ("f", vec![("x", Int(1))])]);
    let n = cell(&m, "main/n");
    let l = layout_memory(&m, 12., 714., &MemoryOptions::default());
    assert!(l.targets.contains_key(&n));
    let opts = MemoryOptions {
        caller_open: &|_| false,
        ..Default::default()
    };
    let l = layout_memory(&m, 12., 714., &opts);
    assert!(!l.boxes.iter().any(|b| b.cell == n));
    assert!(l.frames[1].folded);
}

#[test]
fn a_closed_caller_stays_closed_when_something_points_into_it() {
    let mut m = memory(&[("main", vec![("n", Int(3))]), ("f", vec![("r", Int(1))])]);
    let (r, n) = (cell(&m, "f/r"), cell(&m, "main/n"));
    point(&mut m, r, n);
    let opts = MemoryOptions {
        caller_open: &|_| false,
        ..Default::default()
    };
    let l = layout_memory(&m, 12., 714., &opts);
    assert!(!l.boxes.iter().any(|b| b.cell == n));
    assert_eq!(l.targets[&n], l.frames[1].title_rect);
}

#[test]
fn a_queue_turns_into_a_tree_in_its_own_box() {
    let item = |i: i32| Pair(vec![Int(i), Int(i * 10)]);
    let q = List("priority_queue", (0..6).map(item).collect());
    let m = memory(&[("main", vec![("pq", q), ("after", Int(1))])]);
    let pq = cell(&m, "main/pq");
    let opts = MemoryOptions {
        tree: &|i| i == pq,
        ..Default::default()
    };
    let l = layout_memory(&m, 12., 714., &opts);
    assert_eq!(l.chips[0].chip, Chip::Tree(true));
    assert_eq!(Chip::Tree(true).text(), "list");
    let whole = of(&l, pq).rect;
    assert_eq!(of(&l, pq).children.unwrap().1, ChildrenKind::Tree);
    assert_eq!(l.tree_edges.len(), 5);
    let at = |i: usize| l.targets[&cell(&m, &format!("main/pq/[{i}]"))];
    for i in 0..6 {
        assert!(within(&at(i), &whole));
        if i > 0 {
            assert!(at((i - 1) / 2).bottom < at(i).top);
        }
        for j in 0..i {
            let (a, b) = (at(i), at(j));
            assert!(
                a.right <= b.left || b.right <= a.left || a.top >= b.bottom || b.top >= a.bottom
            );
        }
    }
    assert!(whole.bottom <= of(&l, cell(&m, "main/after")).rect.top + 0.1);
}

/// Wide items close up, and then lose their last level, before they pass the
/// edge of their box.
#[test]
fn a_tree_of_wide_items_stays_in_its_box() {
    for n in [3, 7] {
        let item = |i: i32| Pair(vec![Int(i), Int(1_000_000 + i)]);
        let q = List("priority_queue", (0..n).map(item).collect());
        let m = memory(&[("main", vec![("pq", q)])]);
        let opts = MemoryOptions {
            tree: &|_| true,
            ..Default::default()
        };
        let l = layout_memory(&m, 12., 270., &opts);
        let whole = of(&l, cell(&m, "main/pq")).rect;
        let shown = (0..n).filter_map(|i| l.targets.get(&cell(&m, &format!("main/pq/[{i}]"))));
        let shown: Vec<_> = shown.collect();
        assert_eq!(shown.len(), 3);
        for r in shown {
            assert!(within(r, &whole), "{r:?} in {whole:?}");
        }
    }
}

/// The blocks of a list that is being written belong to it before it is a
/// variable.
#[test]
fn a_block_of_an_unfinished_variable_is_no_puzzle() {
    let mut m = memory(&[("main", vec![("k", Int(2))])]);
    (m.heap_use.ever, m.heap_use.live) = (true, 3);
    let note = |m: &_| layout_memory(m, 12., 714., &MemoryOptions::default()).heap_note;
    assert_eq!(note(&m), "3 blocks on the heap that nothing here points to");
    let k = cell(&m, "main/k");
    m.cells.cell_mut(k).display_value = m.cells.str("<UNINITIALIZED>");
    assert_eq!(note(&m), "3 blocks on the heap that nothing here points to");
    m.cells.cell_mut(k).ty = Some(m.cells.str("vector<int>"));
    assert_eq!(note(&m), "3 blocks on the heap, not in a variable yet");
}

#[test]
fn a_big_tree_shows_the_levels_that_fit() {
    let q = List("priority_queue", (0..200).map(Int).collect());
    let m = memory(&[("main", vec![("pq", q)])]);
    let lay = |open: bool| {
        let opts = MemoryOptions {
            tree: &|_| true,
            expanded: &|_| open,
            ..Default::default()
        };
        layout_memory(&m, 12., 714., &opts)
    };
    let l = lay(false);
    assert_eq!(l.content_size.0, 714.);
    let drawn = 200 - l.more[0].count;
    assert!(drawn >= 7 && (drawn + 1).is_power_of_two(), "{drawn}");
    let l = lay(true);
    assert!(l.more.is_empty() && l.content_size.0 > 714.);
}

#[test]
fn what_has_no_value_yet_is_not_marked_as_changed() {
    let mut m = memory(&[("main", vec![("k", Int(2)), ("n", Int(3))])]);
    let k = cell(&m, "main/k");
    let unset = m.cells.str("<UNINITIALIZED>");
    m.cells.cell_mut(k).display_value = unset;
    let opts = MemoryOptions {
        changed: &|_| true,
        ..Default::default()
    };
    let l = layout_memory(&m, 12., 714., &opts);
    assert!(!of(&l, k).tinted);
    assert!(of(&l, cell(&m, "main/n")).tinted);
}
