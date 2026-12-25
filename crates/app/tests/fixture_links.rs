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
                let port = geometry
                    .ports
                    .get(&id)
                    .map(|r| layout::source_point(*r))
                    .unwrap_or_else(|| panic!("{path:?} step {i}: source {from} has no port"));
                // The engine can retain a freed target's former id. Its
                // unresolved flag takes precedence over that historical id.
                if model.cells.cell(id).unresolved == Some(true) {
                    assert!(
                        drawn.iter().any(|e| !e.resolved && e.from == port),
                        "{path:?} step {i}"
                    );
                    continue;
                }
                // `Connectors` skips a link whose target is not drawn (a
                // matrix row, say); every other link gets its arrow.
                let Some(target) = geometry
                    .id_to_cell
                    .get(&link.to_id)
                    .and_then(|t| geometry.targets.get(t))
                else {
                    continue;
                };
                let target = layout::target_point(*target);
                assert!(
                    drawn
                        .iter()
                        .any(|e| e.resolved && e.from == port && e.to == target),
                    "{path:?} step {i}"
                );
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
