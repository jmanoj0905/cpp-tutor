//! The Memory tab painted headlessly: the recorded scene and the actions
//! clicks produce, for the `behaviour.md` memory rows.
use cpp_tutor_app::scene::SceneRecorder;
use cpp_tutor_app::theme::{self, Theme};
use cpp_tutor_app::views::memory_pane::{paint, MemoryAction};
use eframe::egui::{self, pos2, Event, PointerButton, Pos2, RawInput, Rect};
use engine::model::{Addr, CellRange, HeapKind, Kind, Link, VisualFrame, VisualMemory};
use layout::scene::{BorderStyle, Node};
use layout::{layout_memory, ChildrenKind, Chip, MemoryLayout, MemoryOptions};

fn css(c: egui::Color32) -> String {
    cpp_tutor_app::scene::css(c)
}

/// Builds cells into a memory.
struct B(VisualMemory);
impl B {
    fn new() -> Self {
        B(VisualMemory::default())
    }
    fn set(&mut self, i: u32, id: &str, name: &str, value: &str, ty: Option<&str>, kind: Kind) {
        let (id, name, value) = (
            self.0.cells.str(id),
            self.0.cells.str(name),
            self.0.cells.str(value),
        );
        let ty = ty.map(|t| self.0.cells.str(t));
        let c = self.0.cells.cell_mut(i);
        (c.id, c.name, c.display_value, c.ty, c.kind) = (id, name, value, ty, kind);
    }
    fn container(&mut self, i: u32, kind: &str, kids: CellRange) {
        let k = self.0.cells.str(kind);
        let c = self.0.cells.cell_mut(i);
        c.container_kind = Some(k);
        c.children = Some(kids);
    }
    fn frame(&mut self, name: &str, cells: CellRange) {
        let (id, n) = (
            self.0.cells.str(&format!("{name}#{}", self.0.frames.len())),
            self.0.cells.str(name),
        );
        self.0.frames.push(VisualFrame { id, name: n, cells });
    }
    fn link(&mut self, from: &str, to: &str) {
        // The engine's links share their cells' interned ids.
        let find = |m: &mut VisualMemory, id: &str| {
            m.cells
                .all_cells()
                .iter()
                .map(|c| c.id)
                .find(|s| m.cells.get(*s) == id)
                .unwrap_or_else(|| m.cells.str(id))
        };
        let (f, t) = (find(&mut self.0, from), find(&mut self.0, to));
        self.0.links.push(Link {
            from_id: f,
            from_name: f,
            to_id: t,
            target_address: Addr::Num(16),
        });
    }
}

struct Pane {
    ctx: egui::Context,
}
impl Pane {
    fn new() -> Self {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        // The colours spelled out below are those of the light theme.
        theme::apply(&ctx, cpp_tutor_app::settings::ThemeChoice::Light);
        Pane { ctx }
    }
    /// One frame with `events`; the recorded nodes and the click's action.
    fn frame(
        &self,
        mem: &VisualMemory,
        l: &MemoryLayout,
        step: usize,
        events: Vec<Event>,
    ) -> (Vec<Node>, Option<MemoryAction>) {
        let mut rec = SceneRecorder::on();
        let mut action = None;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(714., 800.))),
            events,
            ..Default::default()
        };
        let _ = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    action = paint(ui, mem, l, step, 0., &mut rec);
                });
        });
        (rec.take(), action)
    }
    /// A click at `at`: press, then release on the next frame.
    fn click(
        &self,
        mem: &VisualMemory,
        l: &MemoryLayout,
        step: usize,
        at: Pos2,
    ) -> Option<MemoryAction> {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        self.frame(mem, l, step, vec![Event::PointerMoved(at)]);
        self.frame(mem, l, step, vec![button(true)]);
        self.frame(mem, l, step, vec![button(false)]).1
    }
}
fn node<'a>(nodes: &'a [Node], id: &str) -> &'a Node {
    nodes.iter().find(|n| n.id == id).unwrap_or_else(|| {
        panic!(
            "no {id} in {:?}",
            nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
        )
    })
}
fn centre(n: &Node) -> Pos2 {
    pos2(n.rect[0] + n.rect[2] / 2., n.rect[1] + n.rect[3] / 2.)
}
fn lay(m: &VisualMemory) -> MemoryLayout {
    layout_memory(
        m,
        12.,
        714.,
        &MemoryOptions {
            caller_open: &|_| true,
            ..Default::default()
        },
    )
}

/// `main` with an int array `a` (3 ints) and pointers `p` (to a[1]) and
/// `q` (dangling); `place(int)` above it with `r` pointing at a[2].
fn pointers() -> B {
    let mut b = B::new();
    let main = b.0.cells.alloc(3);
    let kids = b.0.cells.alloc(3);
    let top = b.0.cells.alloc(1);
    b.set(main.start, "a", "a", "int[3]", None, Kind::Array);
    b.container(main.start, "array", kids);
    for i in 0..3 {
        b.set(
            kids.start + i,
            &format!("a/{i}"),
            &format!("[{i}]"),
            &i.to_string(),
            Some("int"),
            Kind::Scalar,
        );
    }
    b.set(
        main.start + 1,
        "p",
        "p",
        "-> 0x10",
        Some("pointer"),
        Kind::Reference,
    );
    b.set(
        main.start + 2,
        "q",
        "q",
        "-> 0x99",
        Some("pointer"),
        Kind::Reference,
    );
    b.0.cells.cell_mut(main.start + 2).unresolved = Some(true);
    b.set(
        top.start,
        "r",
        "r",
        "-> 0x18",
        Some("pointer"),
        Kind::Reference,
    );
    b.frame("main", main);
    b.frame("place(int)", top);
    b.link("p", "a/1");
    b.link("r", "a/2");
    b
}

#[test]
fn frames_are_named_and_the_current_one_marked() {
    let b = pointers();
    let l = layout_memory(&b.0, 12., 714., &MemoryOptions::default());
    let pane = Pane::new();
    let (nodes, _) = pane.frame(&b.0, &l, 0, vec![]);
    // The caller shows its variables too.
    assert!(l.frames[0].active && !l.frames[1].folded);
    node(&nodes, "frame[0:main]/a/[2]");
    node(&nodes, "frame[0:main]/p");
    let caller = node(&nodes, "frame[0:main]/header");
    assert!(matches!(
        pane.click(&b.0, &l, 0, centre(caller)),
        Some(MemoryAction::Caller(_))
    ));
    let head = node(&nodes, "frame[1:place(int)]/header");
    // `.frame-name`: no fill, blue function name, dotted rule below.
    assert_eq!(head.fill, None);
    assert_eq!(head.text.as_deref(), Some("place()"));
    assert_eq!(head.color.as_deref(), Some(css(Theme::blue()).as_str()));
    assert_eq!(head.font.as_ref().unwrap().size, 11.);
    let current = node(&nodes, "frame[1:place(int)]").border.clone().unwrap();
    assert_eq!(
        (current.style, current.color.as_str()),
        (BorderStyle::Solid, "#2452cc")
    );
    let older = node(&nodes, "frame[0:main]").border.clone().unwrap();
    assert_eq!(older.style, BorderStyle::Dotted);
    assert_eq!(node(&nodes, "stack.title").text.as_deref(), Some("STACK"));
    node(&nodes, "heap.empty");
    assert!(nodes.iter().all(|n| n.id != "divider.memory"));
}

#[test]
fn data_text_follows_the_font_size_setting() {
    // R16: S/M/L draw data text at 11, 12 and 14 px (`--fs-data`) and the
    // whole memory view scales with it.
    use cpp_tutor_app::settings::FontSize;
    let b = pointers();
    let pane = Pane::new();
    let at = |size: FontSize| {
        let px = size.px();
        let l = layout_memory(
            &b.0,
            px,
            714. * px / 12.,
            &MemoryOptions {
                caller_open: &|_| true,
                ..Default::default()
            },
        );
        pane.frame(&b.0, &l, 0, vec![]).0
    };
    let base = at(FontSize::M);
    for (size, px) in [(FontSize::S, 11.), (FontSize::M, 12.), (FontSize::L, 14.)] {
        let nodes = at(size);
        let k = px / 12.;
        for id in ["frame[0:main]/a/[1]/value", "frame[0:main]/p/value"] {
            let (n, m) = (node(&nodes, id), node(&base, id));
            assert_eq!(n.font.as_ref().unwrap().size, px, "{id} at {size:?}");
            for i in 0..4 {
                assert!(
                    (n.rect[i] - m.rect[i] * k).abs() < 0.5,
                    "{id} at {size:?}: {:?} vs {:?} x {k}",
                    n.rect,
                    m.rect
                );
            }
        }
    }
}

#[test]
fn arrows_run_from_ports_to_targets() {
    let b = pointers();
    let l = lay(&b.0);
    let (nodes, _) = Pane::new().frame(&b.0, &l, 0, vec![]);
    let conn = node(&nodes, "conn[frame[0:main]/p]");
    assert_eq!(conn.text.as_deref(), Some("frame[0:main]/a/[1]"));
    let border = conn.border.clone().unwrap();
    assert_eq!(
        (border.style, border.width, border.color.as_str()),
        (BorderStyle::Solid, 1.5, "#2452cc")
    );
    let port = node(&nodes, "frame[0:main]/p/port");
    assert_eq!(port.fill.as_deref(), Some("#2452cc"));
    assert_eq!((port.rect[2], port.rect[3]), (9., 9.));
    // The curve starts at the port's right edge.
    assert!((conn.rect[0] + conn.rect[2] - (port.rect[0] + port.rect[2])).abs() < 60.);
    // A link whose target is not drawn is skipped (`Connectors`).
    let mut b2 = pointers();
    b2.link("p", "nowhere");
    let (nodes, _) = Pane::new().frame(&b2.0, &lay(&b2.0), 0, vec![]);
    assert_eq!(
        nodes
            .iter()
            .filter(|n| n.id == "conn[frame[0:main]/p]")
            .count(),
        1
    );
}

#[test]
fn unresolved_pointer_keeps_a_dashed_red_stub_and_an_ink_label() {
    // Desktop-only (the site draws no arrow): a short dashed red tail from
    // the dangling pointer's port. Only the value is red, as on the site.
    let b = pointers();
    let (nodes, _) = Pane::new().frame(&b.0, &lay(&b.0), 0, vec![]);
    let stub = node(&nodes, "conn[frame[0:main]/q]");
    let border = stub.border.clone().unwrap();
    assert_eq!(
        (border.style, border.color.as_str()),
        (BorderStyle::Dashed, "#d6322a")
    );
    assert_eq!(stub.rect[2], layout::UNRESOLVED_STUB);
    assert_eq!(stub.text, None);
    assert_eq!(
        node(&nodes, "frame[0:main]/q/label").color.as_deref(),
        Some("#111111")
    );
    assert_eq!(
        node(&nodes, "frame[0:main]/q/value").color.as_deref(),
        Some("#d6322a")
    );
    let port = node(&nodes, "frame[0:main]/q/port").border.clone().unwrap();
    assert_eq!((port.style, port.width), (BorderStyle::Dashed, 2.));
}

#[test]
fn arrows_from_suspended_frames_are_inactive_unless_selected() {
    let b = pointers();
    let l = lay(&b.0);
    let pane = Pane::new();
    let (nodes, _) = pane.frame(&b.0, &l, 0, vec![]);
    assert!((node(&nodes, "conn[frame[0:main]/p]").opacity - 0.38).abs() < 1e-6);
    assert_eq!(node(&nodes, "conn[frame[1:place(int)]/r]").opacity, 0.38);
    // Clicking the arrow selects it: both ends outlined, 3px, full opacity.
    let edge = layout::edges(&l, &b.0.links, layout::Point::default())
        .into_iter()
        .find(|e| e.resolved && e.inactive)
        .unwrap();
    let at = pos2(edge.ctrl[0].x, edge.ctrl[0].y);
    assert_eq!(pane.click(&b.0, &l, 0, at), None);
    let (nodes, _) = pane.frame(&b.0, &l, 0, vec![]);
    let conn = node(&nodes, "conn[frame[0:main]/p]");
    assert_eq!((conn.opacity, conn.border.clone().unwrap().width), (1., 3.));
    node(&nodes, "frame[0:main]/p.outline");
    node(&nodes, "frame[0:main]/a/[1].outline");
    // A step clears the selection, for good: stepping back to the step it
    // was made on (0 -> 1 -> 0) does not bring it back.
    let (nodes, _) = pane.frame(&b.0, &l, 1, vec![Event::PointerMoved(pos2(1., 1.))]);
    assert!(nodes.iter().all(|n| !n.id.ends_with(".outline")));
    let (nodes, _) = pane.frame(&b.0, &l, 0, vec![]);
    assert!(nodes.iter().all(|n| !n.id.ends_with(".outline")));
    assert_eq!(
        node(&nodes, "conn[frame[0:main]/p]")
            .border
            .clone()
            .unwrap()
            .width,
        1.5
    );
    // So does a click elsewhere.
    pane.click(&b.0, &l, 0, at);
    pane.click(&b.0, &l, 0, pos2(700., 790.));
    let (nodes, _) = pane.frame(&b.0, &l, 0, vec![]);
    assert!(nodes.iter().all(|n| !n.id.ends_with(".outline")));
}

#[test]
fn changed_leaves_are_tinted_never_a_container_body() {
    let b = pointers();
    let a = b.0.frames[0].cells.start;
    let kid = b.0.cells.cell(a).children.unwrap().start;
    let changed = |i: u32| i == kid || i == a;
    let l = layout_memory(
        &b.0,
        12.,
        714.,
        &MemoryOptions {
            changed: &changed,
            ..Default::default()
        },
    );
    let (nodes, _) = Pane::new().frame(&b.0, &l, 0, vec![]);
    let tile = node(&nodes, "frame[0:main]/a/[0]");
    assert_eq!(tile.fill.as_deref(), Some(css(Theme::changed()).as_str()));
    let bar = node(&nodes, "frame[0:main]/a/[0].inset");
    assert_eq!((bar.rect[2], bar.fill.as_deref()), (2., Some("#f2b100")));
    assert_eq!(node(&nodes, "frame[0:main]/a").fill, None);
    assert!(nodes.iter().all(|n| n.id != "frame[0:main]/a.inset"));
    // No previous step, nothing changed: nothing tinted.
    let (nodes, _) = Pane::new().frame(&b.0, &lay(&b.0), 0, vec![]);
    assert!(nodes.iter().all(|n| !n.id.ends_with(".inset")));
}

#[test]
fn internals_hide_behind_a_per_frame_toggle() {
    let mut b = B::new();
    let cells = b.0.cells.alloc(2);
    b.set(cells.start, "x", "x", "1", Some("int"), Kind::Scalar);
    b.set(
        cells.start + 1,
        "__range",
        "__range",
        "0",
        Some("int"),
        Kind::Scalar,
    );
    b.0.cells.cell_mut(cells.start + 1).internal = Some(true);
    b.frame("main", cells);
    let pane = Pane::new();
    let l = lay(&b.0);
    let (nodes, _) = pane.frame(&b.0, &l, 0, vec![]);
    let row = node(&nodes, "frame[0:main]/internals");
    assert_eq!(row.text.as_deref(), Some("▸ 1 internal"));
    assert!(nodes
        .iter()
        .all(|n| !n.id.starts_with("frame[0:main]/__range")));
    let fid = b.0.cells.get(b.0.frames[0].id).to_owned();
    assert_eq!(
        pane.click(&b.0, &l, 0, centre(row)),
        Some(MemoryAction::Internals(fid))
    );
    let l = layout_memory(
        &b.0,
        12.,
        714.,
        &MemoryOptions {
            internals: &|f| f == 0,
            ..Default::default()
        },
    );
    let (nodes, _) = pane.frame(&b.0, &l, 0, vec![]);
    assert_eq!(
        node(&nodes, "frame[0:main]/internals").text.as_deref(),
        Some("▾ 1 internal")
    );
    assert!((node(&nodes, "frame[0:main]/__range").opacity - 0.55).abs() < 1e-6);
    // A frame without internals has no toggle.
    let b = pointers();
    let (nodes, _) = pane.frame(&b.0, &lay(&b.0), 0, vec![]);
    assert!(nodes.iter().all(|n| !n.id.ends_with("/internals")));
}

/// `main` holding `v`, a vector of `n` ints.
fn vector(n: u32) -> B {
    let mut b = B::new();
    let top = b.0.cells.alloc(1);
    let kids = b.0.cells.alloc(n);
    b.set(
        top.start,
        "v",
        "v",
        &format!("vector<int> · {n}"),
        None,
        Kind::Container,
    );
    b.container(top.start, "vector", kids);
    for i in 0..n {
        b.set(
            kids.start + i,
            &format!("v/{i}"),
            &format!("[{i}]"),
            "7",
            Some("int"),
            Kind::Scalar,
        );
    }
    b.frame("main", top);
    b
}

#[test]
fn more_chip_expands_a_long_container() {
    let b = vector(40);
    let pane = Pane::new();
    let l = lay(&b.0);
    let (nodes, _) = pane.frame(&b.0, &l, 0, vec![]);
    let more = node(&nodes, "frame[0:main]/v/more");
    assert_eq!(more.text.as_deref(), Some(l.more[0].text().as_str()));
    assert!(nodes.iter().all(|n| n.id != "frame[0:main]/v/[39]"));
    assert_eq!(
        pane.click(&b.0, &l, 0, centre(more)),
        Some(MemoryAction::Expand("v".into()))
    );
    let l = layout_memory(
        &b.0,
        12.,
        714.,
        &MemoryOptions {
            expanded: &|_| true,
            ..Default::default()
        },
    );
    let (nodes, _) = pane.frame(&b.0, &l, 0, vec![]);
    node(&nodes, "frame[0:main]/v/[39]");
}

/// `main` holding `s`, a string of `text`.
fn string(text: &str) -> B {
    let mut b = B::new();
    let n = text.chars().count() as u32;
    let top = b.0.cells.alloc(1);
    let kids = b.0.cells.alloc(n);
    b.set(
        top.start,
        "s",
        "s",
        &format!("\"{text}\""),
        None,
        Kind::Container,
    );
    b.container(top.start, "string", kids);
    for (i, c) in text.chars().enumerate() {
        b.set(
            kids.start + i as u32,
            &format!("s/{i}"),
            "",
            &c.to_string(),
            Some("char"),
            Kind::Scalar,
        );
    }
    b.frame("main", top);
    b
}

#[test]
fn a_string_is_text_and_its_chip_opens_the_letters() {
    let b = string("abc");
    let s = b.0.frames[0].cells.start;
    let lay = |open: bool| {
        let opts = MemoryOptions {
            char_chip: &|i| i == s,
            chars: &|i| (i == s).then_some(open),
            ..Default::default()
        };
        layout_memory(&b.0, 12., 714., &opts)
    };
    let pane = Pane::new();
    let l = lay(false);
    let (nodes, _) = pane.frame(&b.0, &l, 0, vec![]);
    assert_eq!(
        node(&nodes, "frame[0:main]/s/value").text.as_deref(),
        Some("\"abc\"")
    );
    assert!(!nodes.iter().any(|n| n.id == "frame[0:main]/s/[1]"));
    let chip = node(&nodes, "frame[0:main]/s/chip");
    assert_eq!(
        (chip.text.as_deref(), chip.color.as_deref()),
        (Some("chars"), Some("#555555"))
    );
    assert_eq!(
        pane.click(&b.0, &l, 0, centre(chip)),
        Some(MemoryAction::Chip(s, Chip::CharView(false)))
    );
    // Open: one box per letter under its index. It is still a string.
    let (nodes, _) = pane.frame(&b.0, &lay(true), 0, vec![]);
    assert_eq!(
        node(&nodes, "frame[0:main]/s/value").text.as_deref(),
        Some("\"abc\"")
    );
    let glyph = node(&nodes, "frame[0:main]/s/[1]");
    let index = node(&nodes, "frame[0:main]/s/[1]/label");
    assert_eq!(index.text.as_deref(), Some("1"));
    assert!(index.rect[1] < glyph.rect[1]);
    assert_eq!(
        (glyph.text.as_deref(), glyph.font.as_ref().unwrap().weight),
        (Some("b"), 400)
    );
    let chip = node(&nodes, "frame[0:main]/s/chip");
    assert_eq!(chip.text.as_deref(), Some("text"));
    assert_eq!(chip.border.clone().unwrap().color, "#2452cc");
    // A long string folds on a row boundary. Opening it or changing
    // the final character exposes its original index.
    let b = string(&"z".repeat(80));
    let last = b.0.cells.cell(s).children.unwrap().start + 79;
    for (expand, change, end) in [
        (false, false, None),
        (false, true, Some(79)),
        (true, false, Some(79)),
    ] {
        let opts = MemoryOptions {
            chars: &|_| Some(true),
            changed: &|i| change && i == last,
            expanded: &|_| expand,
            ..Default::default()
        };
        let l = layout_memory(&b.0, 12., 714., &opts);
        let (nodes, _) = pane.frame(&b.0, &l, 0, vec![]);
        assert_eq!(l.more.is_empty(), end.is_some());
        let end = end.unwrap_or_else(|| 80 - l.more[0].count - 1);
        assert_eq!(
            node(&nodes, &format!("frame[0:main]/s/[{end}]/label")).text,
            Some(end.to_string())
        );
    }
}

#[test]
fn container_shapes_keep_labels_and_hierarchy() {
    // pair -> bento tiles with dimmed captions.
    let mut b = B::new();
    let top = b.0.cells.alloc(1);
    let kids = b.0.cells.alloc(2);
    b.set(top.start, "pr", "pr", "(3, 4)", None, Kind::Container);
    b.container(top.start, "pair", kids);
    b.set(kids.start, "pr/f", "first", "3", Some("int"), Kind::Scalar);
    b.set(
        kids.start + 1,
        "pr/s",
        "second",
        "4",
        Some("int"),
        Kind::Scalar,
    );
    b.frame("main", top);
    let l = lay(&b.0);
    assert_eq!(
        l.boxes.last().unwrap().children.unwrap().1,
        ChildrenKind::Bento
    );
    let (nodes, _) = Pane::new().frame(&b.0, &l, 0, vec![]);
    let cap = node(&nodes, "frame[0:main]/pr/first/label");
    assert_eq!(
        (cap.font.as_ref().unwrap().size, cap.color.as_deref()),
        (10., Some("#555555"))
    );
    // 2-D -> matrix (row index as a segment), 3-D -> slices, 4-D -> linear.
    fn nested(dims: &[u32]) -> B {
        let mut b = B::new();
        let top = b.0.cells.alloc(1);
        b.set(top.start, "m", "m", "vector", None, Kind::Container);
        fn fill(b: &mut B, owner: u32, id: &str, dims: &[u32]) {
            let kids = b.0.cells.alloc(dims[0]);
            b.container(owner, "vector", kids);
            for i in 0..dims[0] {
                let cid = format!("{id}/{i}");
                if dims.len() > 1 {
                    b.set(
                        kids.start + i,
                        &cid,
                        &format!("[{i}]"),
                        "vector",
                        None,
                        Kind::Container,
                    );
                    fill(b, kids.start + i, &cid, &dims[1..]);
                } else {
                    b.set(
                        kids.start + i,
                        &cid,
                        &format!("[{i}]"),
                        "1",
                        Some("int"),
                        Kind::Scalar,
                    );
                }
            }
        }
        fill(&mut b, top.start, "m", dims);
        b.frame("main", top);
        b
    }
    let kind = |dims: &[u32]| {
        let b = nested(dims);
        let l = lay(&b.0);
        l.boxes
            .iter()
            .find(|x| x.cell == b.0.frames[0].cells.start)
            .unwrap()
            .children
            .unwrap()
            .1
    };
    assert_eq!(kind(&[2, 3]), ChildrenKind::Matrix);
    assert_eq!(kind(&[2, 2, 2]), ChildrenKind::Slices);
    assert_eq!(kind(&[2, 2, 2, 2]), ChildrenKind::Linear);
    let b = nested(&[2, 3]);
    let (nodes, _) = Pane::new().frame(&b.0, &lay(&b.0), 0, vec![]);
    node(&nodes, "frame[0:main]/m/[1]/[2]");
    node(&nodes, "frame[0:main]/m/[1]/label");
    node(&nodes, "frame[0:main]/m/[0]/[2]/label");
    assert!(!nodes
        .iter()
        .any(|n| n.id == "frame[0:main]/m/[1]/[2]/label"));
    let mut jagged = nested(&[2, 3]);
    let second = jagged.0.cells.cell(0).children.unwrap().start + 1;
    jagged
        .0
        .cells
        .cell_mut(second)
        .children
        .as_mut()
        .unwrap()
        .len = 2;
    let (nodes, _) = Pane::new().frame(&jagged.0, &lay(&jagged.0), 0, vec![]);
    // Columns of rows that differ in length are not columns of a table.
    node(&nodes, "frame[0:main]/m/[1]/[1]");
    assert!(!nodes
        .iter()
        .any(|n| n.id == "frame[0:main]/m/[1]/[1]/label"));
    let wide = nested(&[2, 40]);
    let l = layout_memory(
        &wide.0,
        12.,
        300.,
        &MemoryOptions {
            expanded: &|_| true,
            ..Default::default()
        },
    );
    let headers = l
        .boxes
        .iter()
        .filter(|b| b.index.is_some() && b.name_rect.height() > 0.)
        .count();
    assert_eq!(headers, 40);
    let a = wide.0.cells.cell(1).children.unwrap().start;
    let b = wide.0.cells.cell(2).children.unwrap().start;
    assert!(l.targets[&b].top < l.targets[&(a + 39)].top);
    assert_eq!(l.targets[&(a + 39)].left, l.targets[&(b + 39)].left);
    // A map -> key/value rows with a bottom rule.
    let mut b = B::new();
    let top = b.0.cells.alloc(1);
    let rows = b.0.cells.alloc(1);
    let kv = b.0.cells.alloc(2);
    b.set(
        top.start,
        "mp",
        "mp",
        "map<int,int> · 1",
        None,
        Kind::Container,
    );
    b.container(top.start, "map", rows);
    b.set(rows.start, "mp/0", "[0]", "(1, 10)", None, Kind::Container);
    b.container(rows.start, "pair", kv);
    b.set(kv.start, "mp/0/k", "key", "1", Some("int"), Kind::Scalar);
    b.set(
        kv.start + 1,
        "mp/0/v",
        "value",
        "10",
        Some("int"),
        Kind::Scalar,
    );
    b.frame("main", top);
    let (nodes, _) = Pane::new().frame(&b.0, &lay(&b.0), 0, vec![]);
    let row = node(&nodes, "frame[0:main]/mp/[0]").border.clone().unwrap();
    assert_eq!(row.sides.unwrap()[2].style, BorderStyle::Dotted);
    node(&nodes, "frame[0:main]/mp/[0]/@value");
}

#[test]
fn priority_queue_has_a_badge_and_a_tree_chip() {
    let mut b = vector(3);
    let v = b.0.frames[0].cells.start;
    let k = b.0.cells.str("priority_queue");
    b.0.cells.cell_mut(v).container_kind = Some(k);
    b.0.cells.cell_mut(v).heap_kind = Some(HeapKind::Max);
    let l = lay(&b.0);
    let pane = Pane::new();
    let (nodes, _) = pane.frame(&b.0, &l, 0, vec![]);
    assert_eq!(
        node(&nodes, "frame[0:main]/v/badge").text.as_deref(),
        Some("max-heap")
    );
    let chip = node(&nodes, "frame[0:main]/v/chip");
    assert_eq!(chip.text.as_deref(), Some("tree"));
    assert_eq!(
        pane.click(&b.0, &l, 0, centre(chip)),
        Some(MemoryAction::Chip(v, Chip::Tree(false)))
    );
}

#[test]
fn divider_drags_the_stack_heap_split() {
    let mut b = vector(2);
    b.0.heap = b.0.cells.alloc(1);
    let l = lay(&b.0);
    let pane = Pane::new();
    let (nodes, _) = pane.frame(&b.0, &l, 0, vec![]);
    let start = centre(node(&nodes, "divider.memory"));
    let to = pos2(start.x - 120., start.y);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    pane.frame(&b.0, &l, 0, vec![Event::PointerMoved(start)]);
    pane.frame(&b.0, &l, 0, vec![button(start, true)]);
    let mut last = None;
    for i in 1..=10 {
        let p = pos2(start.x - 12. * i as f32, start.y);
        if let (_, Some(a)) = pane.frame(&b.0, &l, 0, vec![Event::PointerMoved(p)]) {
            last = Some(a);
        }
    }
    pane.frame(&b.0, &l, 0, vec![button(to, false)]);
    let Some(MemoryAction::Split(Some(f))) = last else {
        panic!("{last:?}")
    };
    assert!((f - to.x / 714.).abs() < 0.01, "{f}");
    let l = layout_memory(
        &b.0,
        12.,
        714.,
        &MemoryOptions {
            split: f,
            ..Default::default()
        },
    );
    assert!((l.divider.left - to.x).abs() < 1.);
}

/// `main` holding `v`, a vector of `n` strings, "ab" and "a" in turn
/// (ragged, so it is a grid of string boxes, not a char matrix).
fn strings(n: u32) -> B {
    let mut b = B::new();
    let top = b.0.cells.alloc(1);
    let rows = b.0.cells.alloc(n);
    b.set(
        top.start,
        "v",
        "v",
        &format!("vector<string> · {n}"),
        None,
        Kind::Container,
    );
    b.container(top.start, "vector", rows);
    for i in 0..n {
        let s = rows.start + i;
        let text: &[&str] = if i % 2 == 0 { &["a", "b"] } else { &["a"] };
        let chars = b.0.cells.alloc(text.len() as u32);
        let quoted = format!("\"{}\"", text.concat());
        b.set(
            s,
            &format!("v/{i}"),
            &format!("[{i}]"),
            &quoted,
            None,
            Kind::Container,
        );
        b.container(s, "string", chars);
        for (j, c) in text.iter().enumerate() {
            b.set(
                chars.start + j as u32,
                &format!("v/{i}/{j}"),
                "",
                c,
                Some("char"),
                Kind::Scalar,
            );
        }
    }
    b.frame("main", top);
    b
}

#[test]
fn ten_thousand_expanded_strings_stay_cheap() {
    // Opened past "… N more", 10k strings must lay out in linear time and
    // paint only what is on screen, as words and as letters.
    let b = strings(10_000);
    for open in [false, true] {
        let opts = MemoryOptions {
            char_chip: &|_| true,
            chars: &|_| Some(open),
            expanded: &|_| true,
            ..Default::default()
        };
        let t = std::time::Instant::now();
        let l = layout_memory(&b.0, 12., 714., &opts);
        let layout_ms = t.elapsed().as_secs_f64() * 1000.;
        assert!(l.boxes.len() > 10_000);
        // One chip for all of them.
        assert_eq!(l.chips.len(), 1);
        let pane = Pane::new();
        pane.frame(&b.0, &l, 0, vec![]);
        let t = std::time::Instant::now();
        let (nodes, _) = pane.frame(&b.0, &l, 0, vec![]);
        let paint_ms = t.elapsed().as_secs_f64() * 1000.;
        eprintln!("10k strings: layout {layout_ms:.1} ms, paint {paint_ms:.1} ms");
        // An 800pt viewport holds a few dozen rows, not 10k.
        assert!(nodes.len() < 2_000, "{} painted", nodes.len());
        assert!(layout_ms < 80., "layout {layout_ms:.1} ms");
        assert!(paint_ms < 40., "paint {paint_ms:.1} ms");
    }
}

#[test]
fn full_width_running_frame_and_dense_indices() {
    let b = vector(12);
    let l = lay(&b.0);
    assert_eq!(l.stack.rect.width(), 714.);
    let (nodes, _) = Pane::new().frame(&b.0, &l, 0, vec![]);
    assert_eq!(
        node(&nodes, "heap.empty").text.as_deref(),
        Some("Nothing on the heap yet")
    );
    for i in 0..12 {
        let id = format!("frame[0:main]/v/[{i}]");
        let caption = node(&nodes, &format!("{id}/label"));
        assert_eq!(caption.text.as_deref(), Some(i.to_string().as_str()));
        assert!(caption.rect[1] < node(&nodes, &format!("{id}/value")).rect[1]);
        assert!(!nodes.iter().any(|n| n.id == format!("{id}/type")));
    }
}

#[test]
fn folded_target_retains_address_identity_and_exact_landing_after_expand() {
    let mut b = vector(64);
    let v = b.0.frames[0].cells.start;
    let last = b.0.cells.cell(v).children.unwrap().start + 63;
    b.0.cells.cell_mut(last).address = Some(Addr::Num(0xface));
    let top = b.0.cells.alloc(1);
    b.set(
        top.start,
        "ref",
        "ref",
        "-> 0xFACE",
        Some("pointer"),
        Kind::Reference,
    );
    b.frame("take(int&)", top);
    b.link("ref", "v/63");
    let r = b.0.cells.cell_mut(top.start);
    r.is_reference = true;
    r.is_param = true;
    r.target_address = Some(Addr::Num(0xface));
    r.pointer = engine::model::PointerState::Target(last);
    let pane = Pane::new();
    let l = layout_memory(&b.0, 12., 714., &MemoryOptions::default());
    let (nodes, _) = pane.frame(&b.0, &l, 0, vec![]);
    let value = node(&nodes, "frame[1:take(int&)]/ref/value");
    assert_eq!(value.text.as_deref(), Some("refers to v[63] in main()"));
    assert_eq!(
        pane.click(&b.0, &l, 0, centre(value)),
        Some(MemoryAction::Address("ref".into()))
    );
    assert_eq!(
        node(&nodes, "frame[0:main]/v/[63]/address").text.as_deref(),
        Some("0xface")
    );
    assert_eq!(l.targets[&last], l.more[0].rect);
    let expanded = layout_memory(
        &b.0,
        12.,
        714.,
        &MemoryOptions {
            expanded: &|_| true,
            address: &|_| true,
            ..Default::default()
        },
    );
    let (nodes, _) = pane.frame(&b.0, &expanded, 1, vec![]);
    assert_eq!(
        node(&nodes, "frame[1:take(int&)]/ref/value")
            .text
            .as_deref(),
        Some("refers to v[63] in main() 0xface")
    );
    let e = layout::edges(&expanded, &b.0.links, layout::Point::default())[0];
    let target = expanded.targets[&last];
    assert_eq!(e.to.y, target.bottom);
    assert!(e.to.x > target.left && e.to.x < target.right);
    for b in &expanded.boxes {
        let r = b.value_rect;
        for a in e.points().windows(2) {
            assert!(
                a[0].x.max(a[1].x) <= r.left
                    || a[0].x.min(a[1].x) >= r.right
                    || a[0].y.max(a[1].y) <= r.top
                    || a[0].y.min(a[1].y) >= r.bottom,
                "{a:?} intersects {r:?}"
            );
        }
    }
}

#[test]
fn this_shows_its_arrow_only_when_selected_and_lands_on_an_address() {
    let mut b = pointers();
    let i = b.0.frames[1].cells.start;
    b.0.cells.cell_mut(i).name = b.0.cells.str("this");
    let j =
        b.0.cells
            .cell(b.0.frames[0].cells.start)
            .children
            .unwrap()
            .start
            + 2;
    b.0.cells.cell_mut(j).address = Some(Addr::Num(24));
    let l = layout_memory(&b.0, 12., 714., &Default::default());
    let pane = Pane::new();
    let (nodes, _) = pane.frame(&b.0, &l, 0, vec![]);
    let arrow = "conn[frame[1:place(int)]/this]";
    assert!(!nodes.iter().any(|n| n.id == arrow));
    let hit = centre(node(&nodes, "frame[1:place(int)]/this/value"));
    pane.click(&b.0, &l, 0, hit);
    let (nodes, _) = pane.frame(&b.0, &l, 0, vec![]);
    assert_eq!(
        node(&nodes, arrow).text.as_deref(),
        Some("frame[0:main]/a/[2]")
    );
    assert_eq!(
        node(&nodes, "frame[0:main]/a/[2]/address").text.as_deref(),
        Some("[2] 0x18")
    );
}

/// `priority_queue<pair<int, int>> v` with `rows` of (first, second).
fn pair_queue(rows: &[(&str, &str)]) -> B {
    let n = rows.len() as u32;
    let mut b = vector(n);
    let v = b.0.frames[0].cells.start;
    let kind = b.0.cells.str("priority_queue");
    let value =
        b.0.cells
            .str(&format!("priority_queue<pair<int, int>> · {n}"));
    let note = b.0.cells.str("heap; top = [0]");
    let c = b.0.cells.cell_mut(v);
    c.container_kind = Some(kind);
    c.display_value = value;
    c.length = Some(n);
    c.note = Some(note);
    c.heap_kind = Some(HeapKind::Min);
    let first = c.children.unwrap().start;
    for (i, (a, z)) in rows.iter().enumerate() {
        let i = i as u32;
        let kids = b.0.cells.alloc(2);
        let id = format!("v/{i}");
        b.set(
            first + i,
            &id,
            &format!("[{i}]"),
            &format!("({a}, {z})"),
            None,
            Kind::Struct,
        );
        b.container(first + i, "pair", kids);
        for (j, name, x) in [(0, "first", a), (1, "second", z)] {
            b.set(
                kids.start + j,
                &format!("{id}.{name}"),
                name,
                x,
                Some("int"),
                Kind::Scalar,
            );
        }
    }
    b
}

#[test]
fn a_queue_of_pairs_reads_one_line_per_item() {
    let b = pair_queue(&[("3", "1"), ("16", "0")]);
    let l = lay(&b.0);
    let (nodes, _) = Pane::new().frame(&b.0, &l, 0, vec![]);
    let at = |id: &str| node(&nodes, &format!("frame[0:main]/v/{id}")).clone();
    assert_eq!(
        at("value").text.as_deref(),
        Some("priority_queue<pair<int, int>>, 2 items, top is [0]")
    );
    // The pair's own text would repeat its fields.
    assert!(nodes.iter().all(|n| n.text.as_deref() != Some("(3, 1)")));
    let (a, z) = (at("[0]/first/value"), at("[0]/second/value"));
    assert_eq!(
        (a.text.as_deref(), z.text.as_deref()),
        (Some("3"), Some("1"))
    );
    assert_eq!(at("[0]/first/label").text.as_deref(), Some("first"));
    assert_eq!(a.rect[1], z.rect[1]);
    assert_eq!(a.rect[1], at("[0]/label").rect[1]);
    // Fields line up down the rows, and rows follow each other closely.
    let next = at("[1]/second/value");
    assert_eq!(next.rect[0], z.rect[0]);
    assert!(next.rect[1] - z.rect[1] <= 26.);
}

#[test]
fn only_the_changed_field_of_a_queue_item_is_marked() {
    let b = pair_queue(&[("3", "1"), ("16", "0")]);
    let second =
        b.0.cells
            .all_cells()
            .iter()
            .position(|c| b.0.cells.get(c.id) == "v/0.second")
            .unwrap() as u32;
    let l = layout_memory(
        &b.0,
        12.,
        714.,
        &MemoryOptions {
            changed: &|i| i == second,
            ..Default::default()
        },
    );
    let tinted: Vec<_> = l
        .boxes
        .iter()
        .filter(|b| b.tinted)
        .map(|b| b.cell)
        .collect();
    assert_eq!(tinted, [second]);
}

#[test]
fn a_changed_mark_does_not_touch_the_name() {
    let b = pointers();
    let l = lay(&b.0);
    let (nodes, _) = Pane::new().frame(&b.0, &l, 0, vec![]);
    // Bordered and plain rows share one text edge.
    let array = node(&nodes, "frame[0:main]/a/label").rect[0];
    let plain = node(&nodes, "frame[0:main]/p/label").rect[0];
    assert_eq!(array, plain);
    assert!(plain - node(&nodes, "frame[0:main]/p").rect[0] >= 6.);
}

#[test]
fn a_folded_caller_separates_its_name_from_its_values() {
    let mut b = B::new();
    let main = b.0.cells.alloc(2);
    let top = b.0.cells.alloc(1);
    b.set(main.start, "n", "n", "3", Some("int"), Kind::Scalar);
    b.set(
        main.start + 1,
        "k",
        "k",
        "<UNINITIALIZED>",
        Some("int"),
        Kind::Scalar,
    );
    b.set(top.start, "x", "x", "1", Some("int"), Kind::Scalar);
    b.frame("main", main);
    b.frame("f(int)", top);
    let l = layout_memory(
        &b.0,
        12.,
        714.,
        &MemoryOptions {
            caller_open: &|_| false,
            ..Default::default()
        },
    );
    let (nodes, _) = Pane::new().frame(&b.0, &l, 0, vec![]);
    let head = node(&nodes, "frame[0:main]/header");
    assert_eq!(head.text.as_deref(), Some("▸ main()"));
    assert_eq!(head.color.as_deref(), Some(css(Theme::blue()).as_str()));
    let known = node(&nodes, "frame[0:main]/summary[n]");
    assert_eq!(known.text.as_deref(), Some("n = 3"));
    assert_eq!(known.color.as_deref(), Some(css(Theme::ink()).as_str()));
    let unset = node(&nodes, "frame[0:main]/summary[k]");
    assert_eq!(unset.text.as_deref(), Some("k = not set yet"));
    assert_eq!(unset.color.as_deref(), Some(css(Theme::gutter()).as_str()));
    // Its own box already closes the line.
    assert!(head.border.is_none());
}

#[test]
fn folded_calls_of_one_function_say_first_what_tells_them_apart() {
    let mut b = B::new();
    for (n, limit, amount) in [(0, "9", "5"), (1, "9", "3"), (2, "9", "1")] {
        let r = b.0.cells.alloc(4);
        let vars = [
            ("res", "0"),
            ("best", "7"),
            ("limit", limit),
            ("amount", amount),
        ];
        for (i, (name, value)) in vars.iter().enumerate() {
            let i = r.start + i as u32;
            b.set(
                i,
                &format!("{n}-{name}"),
                name,
                value,
                Some("int"),
                Kind::Scalar,
            );
            b.0.cells.cell_mut(i).is_param = matches!(*name, "limit" | "amount");
        }
        b.frame("pay(int, int)", r);
    }
    let l = layout_memory(
        &b.0,
        12.,
        714.,
        &MemoryOptions {
            caller_open: &|_| false,
            ..Default::default()
        },
    );
    let (nodes, _) = Pane::new().frame(&b.0, &l, 0, vec![]);
    for (frame, amount) in [(0, 5), (1, 3)] {
        let of =
            |n: &Node| n.id.starts_with(&format!("frame[{frame}:")) && n.id.contains("/summary");
        let summary: Vec<_> = nodes.iter().filter(|n| of(n)).collect();
        let text: Vec<_> = summary.iter().filter_map(|n| n.text.as_deref()).collect();
        assert_eq!(
            text,
            [&format!("amount = {amount}"), "limit = 9", "res = 0"]
        );
    }
}

#[test]
fn no_pane_rule_without_a_heap() {
    let b = vector(2);
    let (nodes, _) = Pane::new().frame(&b.0, &lay(&b.0), 0, vec![]);
    let stack = node(&nodes, "stack");
    assert!(stack.border.is_none());
}
