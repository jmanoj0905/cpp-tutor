//! Opens a recording of `tests/data` and reads it as the memory view does.
#![allow(dead_code)]
use engine::model::{CellArena, VisualMemory};
use engine::Session;
use std::io::Read;
use std::path::PathBuf;

fn gunzip(file: &str) -> Vec<u8> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/data/{file}.gz"));
    let gz = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(&gz[..])
        .read_to_end(&mut out)
        .unwrap();
    out
}

pub fn session(name: &str, source: &str) -> Session {
    session_ending(name, source, None)
}

/// The recording of a run that ended with Valgrind's message `end_error`.
pub fn session_ending(name: &str, source: &str, end_error: Option<&str>) -> Session {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "cpp-tutor-{name}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("usercode.cpp"), source).unwrap();
    let (exe, log) = (dir.join("usercode.exe"), dir.join("run.tlog"));
    std::fs::write(&exe, gunzip(&format!("{name}.exe"))).unwrap();
    std::fs::write(&log, gunzip(&format!("{name}.tlog"))).unwrap();
    let s = Session::open(&runner::Recording {
        dir: dir.clone(),
        exe,
        log,
        compile_error: None,
        end_error: end_error.map(str::to_owned),
        stages: None,
        limits: runner::Limits::raised(),
        stopped: None,
    })
    .unwrap();
    let _ = std::fs::remove_dir_all(dir);
    s
}

/// The first step on the source line holding `marker`.
pub fn step_on(s: &Session, marker: &str) -> usize {
    let line = s
        .source()
        .lines()
        .position(|l| l.contains(marker))
        .unwrap_or_else(|| panic!("no {marker}"))
        + 1;
    (0..s.rows())
        .find(|&i| s.row(i).line == line as i32)
        .unwrap_or_else(|| panic!("no step on {marker}"))
}

/// A step as the memory view reads it. Values are named by path from the
/// running function: `words.[0].key`.
pub struct Shown(pub VisualMemory);

impl Shown {
    pub fn at(s: &Session, marker: &str) -> Shown {
        Shown::step(s, step_on(s, marker))
    }
    pub fn step(s: &Session, i: usize) -> Shown {
        Shown(s.memory_page(i, 0..usize::MAX, &[], &mut CellArena::default()))
    }
    pub fn find_in(&self, frame: usize, path: &str) -> Option<u32> {
        let m = &self.0;
        let mut among = m.frames[frame].cells;
        let mut found = None;
        for part in path.split('.') {
            let i = among
                .indices()
                .map(|i| i as u32)
                .find(|&i| m.cells.get(m.cells.cell(i).name) == part)?;
            found = Some(i);
            among = m.cells.cell(i).children.unwrap_or_default();
        }
        found
    }
    pub fn find(&self, path: &str) -> Option<u32> {
        self.find_in(self.0.frames.len() - 1, path)
    }
    fn cell(&self, path: &str) -> &engine::model::Cell {
        let i = self.find(path).unwrap_or_else(|| panic!("no {path}"));
        self.0.cells.cell(i)
    }
    pub fn text(&self, path: &str) -> &str {
        self.0.cells.get(self.cell(path).display_value)
    }
    pub fn kind(&self, path: &str) -> &str {
        self.0
            .cells
            .get(self.cell(path).container_kind.unwrap_or_default())
    }
    /// Every visible name that belongs to the library and not the program.
    pub fn library_parts(&self) -> Vec<String> {
        let m = &self.0;
        fn walk(m: &VisualMemory, i: u32, path: String, out: &mut Vec<String>) {
            let c = m.cells.cell(i);
            if c.internal == Some(true) {
                return;
            }
            let name = m.cells.get(c.name);
            let path = format!("{path}.{name}");
            if name.starts_with('_') || name.starts_with("<anon") {
                return out.push(path);
            }
            for j in c.children.unwrap_or_default().indices() {
                walk(m, j as u32, path.clone(), out);
            }
        }
        let mut out = Vec::new();
        for f in &m.frames {
            for i in f.cells.indices() {
                walk(m, i as u32, String::new(), &mut out);
            }
        }
        for i in m.heap.indices() {
            walk(m, i as u32, "heap".into(), &mut out);
        }
        out
    }
}
