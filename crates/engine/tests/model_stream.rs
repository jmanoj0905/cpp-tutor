//! A streamed model is the fully decoded one, on every recording at hand.
use engine::{
    model::{Addr, Cell, CellRange, Kind, VisualMemory},
    stream::{Change, ModelStream, SLOTS},
    Session,
};
use runner::{record_compat, Lang, Limits, Recording};
use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

fn addr(m: &VisualMemory, a: Option<Addr>) -> Option<String> {
    a.map(|a| match a {
        Addr::Num(n) => n.to_string(),
        Addr::Text(s) => m.cells.get(s).to_owned(),
    })
}
/// Everything of a cell but its raw value.
fn check(a: &VisualMemory, b: &VisualMemory, x: &Cell, y: &Cell, at: &str) {
    let (sa, sb) = (|s| a.cells.get(s), |s| b.cells.get(s));
    assert_eq!(sa(x.id), sb(y.id), "{at}");
    let id = sa(x.id);
    assert_eq!(sa(x.display_value), sb(y.display_value), "{at} {id}");
    assert_eq!(sa(x.name), sb(y.name), "{at} {id}");
    assert_eq!((x.kind, x.source), (y.kind, y.source), "{at} {id}");
    assert_eq!(addr(a, x.address), addr(b, y.address), "{at} {id}");
    assert_eq!(
        addr(a, x.target_address),
        addr(b, y.target_address),
        "{at} {id}"
    );
    assert_eq!(x.target_id.map(sa), y.target_id.map(sb), "{at} {id}");
    assert_eq!(x.ty.map(sa), y.ty.map(sb), "{at} {id}");
    assert_eq!(
        x.container_kind.map(sa),
        y.container_kind.map(sb),
        "{at} {id}"
    );
    assert_eq!(x.element_type.map(sa), y.element_type.map(sb), "{at} {id}");
    assert_eq!(
        (x.length, x.unresolved, x.placeholders),
        (y.length, y.unresolved, y.placeholders),
        "{at} {id}"
    );
    match (x.children, y.children) {
        (Some(p), Some(q)) => ranges(a, b, p, q, at),
        (p, q) => assert_eq!(p.is_some(), q.is_some(), "{at} {id}"),
    }
}
fn ranges(a: &VisualMemory, b: &VisualMemory, p: CellRange, q: CellRange, at: &str) {
    assert_eq!(p.len, q.len, "{at}");
    for (x, y) in a.cells.cells(p).iter().zip(b.cells.cells(q)) {
        check(a, b, x, y, at);
    }
}
fn same(a: &VisualMemory, b: &VisualMemory, at: &str) {
    ranges(a, b, a.globals, b.globals, at);
    ranges(a, b, a.heap, b.heap, at);
    assert_eq!(a.frames.len(), b.frames.len(), "{at}");
    for (x, y) in a.frames.iter().zip(&b.frames) {
        assert_eq!(a.cells.get(x.id), b.cells.get(y.id), "{at}");
        ranges(a, b, x.cells, y.cells, at);
    }
    assert_eq!(a.links.len(), b.links.len(), "{at}");
}
fn numbers(m: &VisualMemory) -> HashMap<(String, String), (u32, String)> {
    fn walk(m: &VisualMemory, r: CellRange, out: &mut HashMap<(String, String), (u32, String)>) {
        for i in r.indices() {
            let c = m.cells.cell(i as u32);
            if let (Kind::Scalar, Some(a)) = (c.kind, addr(m, c.address)) {
                let v = m.cells.get(c.display_value).to_owned();
                out.insert((a, m.cells.get(c.id).to_owned()), (i as u32, v));
            }
            if let Some(k) = c.children {
                walk(m, k, out);
            }
        }
    }
    let mut out = HashMap::new();
    for r in [m.globals, m.heap]
        .into_iter()
        .chain(m.frames.iter().map(|f| f.cells))
    {
        walk(m, r, &mut out);
    }
    out
}
/// Rows followed, and rows in all.
fn compare(s: &Session, name: &str) -> (usize, usize) {
    let mut followed = 0;
    for stride in [1, 3] {
        let mut stream = ModelStream::new(s);
        let mut arena = Default::default();
        // What each slot's cells showed, and what the last row's numbers did.
        let mut slots: Vec<Vec<String>> = vec![vec![]; SLOTS];
        let mut last = HashMap::new();
        let mut slot = 0;
        for i in (0..s.rows()).step_by(stride) {
            let at = format!("{name} row {i} by {stride}");
            let changed = match stream.advance_to(i) {
                Change::Whole => None,
                Change::Values(v) => Some(v.to_vec()),
            };
            let m = stream.model();
            let full = s.model_at(i, &mut arena);
            same(m, &full, &at);
            arena = full.into_arena();
            let shown: Vec<String> = m
                .cells
                .all_cells()
                .iter()
                .map(|c| m.cells.get(c.display_value).to_owned())
                .collect();
            let now = numbers(m);
            if let Some(changed) = changed {
                assert!(changed.is_sorted(), "{at}");
                for k in 0..shown.len() as u32 {
                    if shown[k as usize] != slots[stream.slot()][k as usize] {
                        assert!(changed.contains(&k), "{at} cell {k}");
                    }
                }
                for (key, (k, v)) in &now {
                    let scoped = slot != stream.slot() && key.1.starts_with("stack-");
                    if !scoped && last.get(key).is_some_and(|(_, w)| w != v) {
                        assert!(changed.contains(k), "{at} {key:?}");
                    }
                }
            }
            slot = stream.slot();
            slots[slot] = shown;
            last = now;
        }
        if stride == 1 {
            followed = s.rows() - stream.decoded();
        }
    }
    (followed, s.rows())
}

fn open(name: &str) -> Session {
    let gz = |file: String| {
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(fs::File::open(format!("tests/data/{file}.gz")).unwrap())
            .read_to_end(&mut out)
            .unwrap();
        out
    };
    let dir = std::env::temp_dir().join(format!("cpp-models-{name}-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let r = Recording {
        exe: dir.join("usercode.exe"),
        log: dir.join("run.tlog"),
        dir,
        compile_error: None,
        end_error: None,
        stages: None,
        limits: Limits::legacy(),
        stopped: None,
    };
    let src = [
        "tests/data",
        "../../tests/equivalence",
        "../../tests/fixtures/recursion",
        "../../tests/fixtures/graph",
    ]
    .iter()
    .map(|d| PathBuf::from(format!("{d}/{name}.cpp")))
    .find(|p| p.is_file())
    .unwrap();
    fs::copy(src, r.dir.join("usercode.cpp")).unwrap();
    fs::write(&r.exe, gz(format!("{name}.exe"))).unwrap();
    fs::write(&r.log, gz(format!("{name}.tlog"))).unwrap();
    let s = Session::open(&r).unwrap();
    let _ = fs::remove_dir_all(&r.dir);
    s
}

#[test]
fn every_streamed_model_equals_its_full_decode() {
    let mut names: Vec<String> = fs::read_dir("tests/data")
        .unwrap()
        .filter_map(|f| {
            let f = f.unwrap().file_name().into_string().unwrap();
            f.strip_suffix(".tlog.gz").map(str::to_owned)
        })
        .collect();
    names.sort();
    assert!(names.len() >= 13);
    let (mut followed, mut rows) = (0, 0);
    for name in names {
        let (f, n) = compare(&open(&name), &name);
        eprintln!("{name}: {f} of {n} rows followed");
        followed += f;
        rows += n;
    }
    // It has to be worth it: most steps only change numbers.
    assert!(followed * 2 > rows, "{followed} of {rows}");
}

#[test]
#[ignore = "Docker corpus"]
fn every_streamed_model_equals_its_full_decode_on_the_corpus() {
    if std::env::var_os("CPP_TUTOR_DOCKER").is_none() {
        return;
    }
    fn walk(dir: &Path, n: &mut usize) {
        for e in fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, n);
                continue;
            }
            let ext = p.extension().and_then(|e| e.to_str());
            let text = || fs::read_to_string(&p).unwrap();
            let source = match ext {
                Some("cpp") => text(),
                Some("json") if !p.with_extension("cpp").is_file() => {
                    let j = jsonv::parse(&text()).unwrap();
                    match j.get("code").and_then(jsonv::Json::as_str) {
                        Some(code) => code.to_owned(),
                        None => continue,
                    }
                }
                _ => continue,
            };
            let rec = record_compat(&source, Lang::Cpp, "").unwrap();
            if rec.compile_error.is_none() {
                compare(&Session::open(&rec).unwrap(), p.to_str().unwrap());
                *n += 1;
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    let mut n = 0;
    walk(&root.join("fixtures"), &mut n);
    walk(&root.join("equivalence"), &mut n);
    assert!(n >= 76, "only {n} runnable cases");
}
