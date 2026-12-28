use engine::{model::CellArena, Session};
use layout::{edges, layout_memory, MemoryOptions, Point};
use runner::{CancelToken, Lang, RecordRequest, WarmContainer};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn collect(path: &Path, files: &mut Vec<PathBuf>) {
    for child in fs::read_dir(path).unwrap() {
        let p = child.unwrap().path();
        if p.is_dir() {
            collect(&p, files)
        } else if p.extension().is_some_and(|ext| ext == "cpp" || ext == "c") {
            files.push(p)
        }
    }
}
#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn every_visible_link_has_a_port_and_target() {
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let warm = WarmContainer::start().unwrap();
    let mut files = vec![];
    collect(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures"),
        &mut files,
    );
    files.sort();
    let mut checked = 0;
    let mut links = 0;
    for path in files {
        let req = RecordRequest {
            src: fs::read_to_string(&path).unwrap(),
            lang: Lang::from_path(&path),
            stdin: String::new(),
            limits: runner::Limits::legacy(),
        };
        let rec = warm.record(&req, &CancelToken::new(), &|_| {}).unwrap();
        if rec.compile_error.is_some() {
            continue;
        }
        let s = Session::open(&rec).unwrap();
        if s.rows() == 0 {
            continue;
        }
        let mut arena = CellArena::default();
        for i in [s.rows() / 2, s.rows() - 1] {
            let model = s.model_at(i, &mut arena);
            // Every container opened, as after clicking each "… N more".
            let opts = MemoryOptions {
                expanded: &|_| true,
                caller_open: &|_| true,
                internals: &|_| true,
                ..Default::default()
            };
            let geometry = layout_memory(&model, 12., 710., &opts);
            let drawn = edges(&geometry, &model.links, Point::default());
            let mut resolved = 0;
            for link in &model.links {
                // With every container and internals row open, every
                // pointer is drawn with its port (none is skipped across the
                // fixtures; a matrix row or a string's char is never a link
                // source).
                let from = model.cells.get(link.from_id);
                let id = *geometry
                    .id_to_cell
                    .get(&link.from_id)
                    .unwrap_or_else(|| panic!("{path:?} step {i}: source {from} not drawn"));
                use engine::model::PointerState;
                let source = model.cells.cell(id);
                if matches!(
                    source.pointer,
                    PointerState::OnePast | PointerState::Unnamed
                ) {
                    assert!(!drawn.iter().any(|e| e.from_cell == id));
                    continue;
                }
                let port = geometry
                    .ports
                    .get(&id)
                    .unwrap_or_else(|| panic!("{path:?} step {i}: no port for {from}"));
                let edge = drawn
                    .iter()
                    .find(|e| e.from_cell == id)
                    .unwrap_or_else(|| panic!("{path:?} step {i}: missing arrow for {from}"));
                assert_eq!(
                    edge.from,
                    if port.left >= geometry.heap.rect.left {
                        layout::target_point(*port)
                    } else {
                        layout::source_point(*port)
                    }
                );
                let PointerState::Target(j) = source.pointer else {
                    assert!(!edge.resolved);
                    continue;
                };
                assert_eq!(source.target_address, model.cells.cell(j).address);
                assert_eq!(edge.to_cell, Some(j));
                let r = geometry.targets[&j];
                // Several references can meet the same border. Each has
                // its own point on the edge of the exact addressed cell.
                if geometry.vertical.contains(&j) {
                    assert_eq!(edge.to.y, r.bottom);
                    assert!(r.left < edge.to.x && edge.to.x < r.right);
                } else {
                    let side = if r.left >= geometry.heap.rect.left {
                        r.left
                    } else {
                        r.right
                    };
                    assert_eq!(edge.to.x, side);
                    assert!(r.top < edge.to.y && edge.to.y < r.bottom);
                }
                for p in edge.points() {
                    assert!(
                        (0.0..=geometry.content_size.0).contains(&p.x),
                        "{path:?} {from} {p:?}"
                    );
                }
                resolved += 1;
            }
            assert_eq!(
                drawn.iter().filter(|e| e.resolved).count(),
                resolved,
                "{path:?} step {i}"
            );
            links += model.links.len();
            arena = model.into_arena();
        }
        checked += 1;
    }
    eprintln!("Checked {links} links across {checked} recordings");
    assert!(checked > 40 && links > 0);
}
