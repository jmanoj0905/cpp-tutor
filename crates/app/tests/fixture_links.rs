use engine::{model::CellArena, Session};
use layout::{edges, layout_memory, Metrics, Point};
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
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../frontend/tests/fixtures"),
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
            let geometry = layout_memory(&model, &Metrics::for_font_px(12.), 710., 330.);
            let drawn = edges(&geometry, &model.links, Point::default());
            let mut resolved = 0;
            for link in &model.links {
                let id = geometry.id_to_cell[&link.from_id];
                let port = layout::source_point(geometry.ports[&id]);
                // The engine can retain a freed target's former id. Its
                // unresolved flag takes precedence over that historical id.
                if model.cells.cell(id).unresolved == Some(true) {
                    assert!(
                        drawn.iter().any(|e| !e.resolved && e.from == port),
                        "{path:?} step {i}"
                    );
                } else {
                    let target =
                        layout::target_point(geometry.targets[&geometry.id_to_cell[&link.to_id]]);
                    assert!(
                        drawn
                            .iter()
                            .any(|e| e.resolved && e.from == port && e.to == target),
                        "{path:?} step {i}"
                    );
                    resolved += 1;
                }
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
