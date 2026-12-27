//! The recordings the whole-trace tests run on.
use engine::Session;
use runner::{record_compat, Lang, Limits, Recording};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

/// A checked-in file, unpacked: `fib.exe`, `fib.tlog`.
pub fn data(file: &str) -> Vec<u8> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(fs::File::open(format!("tests/data/{file}.gz")).unwrap())
        .read_to_end(&mut out)
        .unwrap();
    out
}

/// The program a checked-in recording was made from.
pub fn source_of(name: &str) -> PathBuf {
    [
        "tests/data",
        "../../tests/equivalence",
        "../../tests/fixtures/recursion",
        "../../tests/fixtures/graph",
    ]
    .iter()
    .map(|d| PathBuf::from(format!("{d}/{name}.cpp")))
    .find(|p| p.is_file())
    .unwrap()
}

pub fn open(name: &str) -> Session {
    // Tests of one binary open the same recording at the same time.
    static OPENED: AtomicUsize = AtomicUsize::new(0);
    let nth = OPENED.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("cpp-models-{name}-{}-{nth}", std::process::id()));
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
    fs::copy(source_of(name), r.dir.join("usercode.cpp")).unwrap();
    fs::write(&r.exe, data(&format!("{name}.exe"))).unwrap();
    fs::write(&r.log, data(&format!("{name}.tlog"))).unwrap();
    let s = Session::open(&r).unwrap();
    let _ = fs::remove_dir_all(&r.dir);
    s
}

/// Every checked-in recording.
pub fn recordings(mut f: impl FnMut(&str, &Session)) {
    let mut names: Vec<String> = fs::read_dir("tests/data")
        .unwrap()
        .filter_map(|f| {
            let f = f.unwrap().file_name().into_string().unwrap();
            f.strip_suffix(".tlog.gz").map(str::to_owned)
        })
        .collect();
    names.sort();
    assert!(names.len() >= 13);
    for name in names {
        f(&name, &open(&name));
    }
}

/// A program of `tests/scale`, at the limits the app uses (needs Docker or its
/// cached recording).
pub fn long_program(name: &str) -> Session {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/scale");
    let source = fs::read_to_string(root.join(format!("{name}.cpp"))).unwrap();
    let rec = runner::record_with(&source, Lang::Cpp, "", &Limits::raised()).unwrap();
    assert!(rec.compile_error.is_none(), "{:?}", rec.compile_error);
    Session::open(&rec).unwrap()
}

/// Every fixture program that runs (needs Docker or its cached recordings).
pub fn programs(mut f: impl FnMut(&str, &Session)) {
    programs_recorded(|name, s, _| f(name, s));
}

/// [`programs`], also handing over each program's recording (legacy limits).
pub fn programs_recorded(mut f: impl FnMut(&str, &Session, &Recording)) {
    if std::env::var_os("CPP_TUTOR_DOCKER").is_none() {
        return;
    }
    fn walk(dir: &Path, n: &mut usize, f: &mut dyn FnMut(&str, &Session, &Recording)) {
        for e in fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, n, f);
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
                f(p.to_str().unwrap(), &Session::open(&rec).unwrap(), &rec);
                *n += 1;
            }
        }
    }
    let own = include_str!("scopes.cpp");
    let rec = record_compat(own, Lang::Cpp, "").unwrap();
    assert!(rec.compile_error.is_none(), "{:?}", rec.compile_error);
    let session = Session::open(&rec).unwrap();
    // It runs to its end.
    let last = session.row(session.rows() - 1);
    let lines = own.lines().count() as i32;
    assert!(last.line >= lines - 1, "stopped at line {}", last.line);
    f("scopes.cpp", &session, &rec);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    let mut n = 0;
    walk(&root.join("fixtures"), &mut n, &mut f);
    walk(&root.join("equivalence"), &mut n, &mut f);
    assert!(n >= 76, "only {n} runnable cases");
}
