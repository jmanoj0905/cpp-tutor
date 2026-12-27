//! Freezes what the whole-trace analyses return, on kept recordings, so that a
//! change to an analysis shows up as a diff. `write_snapshot` needs Docker and
//! keeps each program's recording next to its result; `check_snapshot` reads
//! only what was kept, so it never depends on the recorder.
//!
//! It is a yardstick for one piece of work: write it before the first change,
//! check after each, delete the folder (about 250 MB) at the end. So both do
//! nothing unless `CPP_TUTOR_SNAPSHOT` is `write` or `check`.
// This test uses only `programs_recorded`; the other helpers serve other tests.
#[allow(dead_code)]
#[path = "oracle/corpus.rs"]
mod corpus;

use engine::{analysis::graph::History, Session};
use runner::{record_with, Lang, Limits, Recording, StopReason};
use std::{
    collections::{HashMap, HashSet},
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

fn snapshot_root() -> PathBuf {
    let home = std::env::var_os("HOME").expect("HOME is set");
    PathBuf::from(home).join(".cache/cpp-tutor/analysis-snapshot")
}

fn asked_to(what: &str) -> bool {
    std::env::var_os("CPP_TUTOR_SNAPSHOT").is_some_and(|v| v == what)
}

fn tests_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests")
}

/// `fixtures/recursion/x.cpp` becomes `fixtures--recursion--x`.
fn name_of(path: &Path) -> String {
    let rel = path.strip_prefix(tests_dir()).unwrap_or(path);
    rel.with_extension("").to_string_lossy().replace('/', "--")
}

fn sorted<K: Ord, V>(map: &HashMap<K, V>) -> Vec<(&K, &V)> {
    let mut v: Vec<_> = map.iter().collect();
    v.sort_by(|a, b| a.0.cmp(b.0));
    v
}

fn sorted_set<T: Ord>(set: &HashSet<T>) -> Vec<&T> {
    let mut v: Vec<_> = set.iter().collect();
    v.sort();
    v
}

/// Every result the analyses return, one line each, in a fixed order. Maps
/// and sets are printed sorted by key; the call tree is never recursed into.
fn canonical(s: &Session) -> String {
    let mut out = String::new();

    let tree = s.call_tree();
    for n in &tree.nodes {
        let children: Vec<usize> = n.children.iter().map(|c| c.id).collect();
        writeln!(
            out,
            "node {} func={:?} label={:?} written={:?} args={:?} address={:?} \
             enter={} exit={:?} return={:?} result={:?} depth={} children={:?}",
            n.id,
            n.func_name,
            n.label,
            n.written,
            n.args,
            n.address,
            n.enter_step,
            n.exit_step,
            n.return_value,
            n.result,
            n.depth,
            children,
        )
        .unwrap();
    }
    let roots: Vec<usize> = tree.roots.iter().map(|r| r.id).collect();
    writeln!(out, "roots {roots:?} has_recursion {}", tree.has_recursion).unwrap();

    let shapes = s.shape_info();
    for (name, step) in sorted(&shapes.first_seen) {
        writeln!(out, "first_seen {name:?} {step}").unwrap();
    }
    for (name, selves) in sorted(&shapes.self_names) {
        writeln!(out, "self_names {name:?} {:?}", sorted_set(selves)).unwrap();
    }
    for (name, kind) in sorted(&shapes.confirmed) {
        writeln!(out, "confirmed {name:?} {kind:?}").unwrap();
    }

    writeln!(out, "graph {:?}", History::build(s).facts()).unwrap();

    let dp = s.dp();
    for (key, t) in sorted(&dp.tables) {
        writeln!(
            out,
            "table {key:?} cell_id={:?} name={:?} max_dims={:?} writes={:?} \
             write_steps={:?} self_ref_steps={:?} write_depths={:?} \
             write_funcs={:?} self_ref_funcs={:?} keyed={} from_other_key={} \
             key_order={:?}",
            t.cell_id,
            t.name,
            t.max_dims,
            t.writes,
            sorted_set(&t.write_steps),
            sorted_set(&t.self_ref_steps),
            sorted_set(&t.write_depths),
            sorted_set(&t.write_funcs),
            sorted_set(&t.self_ref_funcs),
            t.keyed,
            t.from_other_key,
            t.key_order,
        )
        .unwrap();
    }
    for c in dp.dp_candidates() {
        writeln!(
            out,
            "candidate {:?} name={:?} dims={:?} mode={:?}",
            c.cell_id, c.name, c.dims, c.mode
        )
        .unwrap();
        let reads = dp.read_steps(s, c);
        for (cell, steps) in sorted(&*reads) {
            writeln!(out, "read {cell:?} {steps:?}").unwrap();
        }
        let cone = dp.cone(s, c);
        for (cell, edges) in sorted(&*cone) {
            writeln!(out, "cone {cell:?} {edges:?}").unwrap();
        }
    }
    out
}

fn limits_label(limits: &Limits) -> &'static str {
    let (legacy, raised) = (Limits::legacy(), Limits::raised());
    let key = (limits.max_steps, limits.display_cap);
    if key == (legacy.max_steps, legacy.display_cap) {
        "legacy"
    } else if key == (raised.max_steps, raised.display_cap) {
        "raised"
    } else {
        panic!("unknown limits: {key:?}")
    }
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            other => panic!("bad escape {other:?}"),
        }
    }
    out
}

/// The `limits` file: the limits' name, how the run stopped, and its end error.
fn limits_file(rec: &Recording) -> String {
    let end = match &rec.end_error {
        None => "end_error none".to_owned(),
        Some(text) => format!("end_error some {}", escape(text)),
    };
    format!(
        "{}\nstopped {:?}\n{end}\n",
        limits_label(&rec.limits),
        rec.stopped
    )
}

/// Rebuilds the recording a snapshot folder was written from.
fn restore(dir: &Path) -> Recording {
    let text = fs::read_to_string(dir.join("limits")).unwrap();
    let mut lines = text.lines();
    let limits = match lines.next() {
        Some("legacy") => Limits::legacy(),
        Some("raised") => Limits::raised(),
        other => panic!("{}: bad limits {other:?}", dir.display()),
    };
    let stopped = match lines.next().and_then(|l| l.strip_prefix("stopped ")) {
        Some("None") => None,
        Some("Some(User)") => Some(StopReason::User),
        Some("Some(DisplayCap)") => Some(StopReason::DisplayCap),
        other => panic!("{}: bad stop reason {other:?}", dir.display()),
    };
    let end_error = match lines.next() {
        Some("end_error none") => None,
        Some(line) => match line.strip_prefix("end_error some ") {
            Some(text) => Some(unescape(text)),
            None => panic!("{}: bad end error line {line:?}", dir.display()),
        },
        None => panic!("{}: limits file is short", dir.display()),
    };
    Recording {
        dir: dir.to_path_buf(),
        exe: dir.join("usercode.exe"),
        log: dir.join("run.tlog"),
        compile_error: None,
        end_error,
        stages: None,
        limits,
        stopped,
    }
}

/// Keeps one program: its source, executable, log, limits and result.
/// Refuses to replace a folder that already exists.
fn save(name: &str, rec: &Recording, s: &Session) {
    let dir = snapshot_root().join(name);
    assert!(
        !dir.exists(),
        "{} exists: delete it to record the snapshot again",
        dir.display()
    );
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("usercode.cpp"), s.source()).unwrap();
    fs::copy(&rec.exe, dir.join("usercode.exe")).unwrap();
    fs::copy(&rec.log, dir.join("run.tlog")).unwrap();
    fs::write(dir.join("limits"), limits_file(rec)).unwrap();
    fs::write(dir.join("result.txt"), canonical(s)).unwrap();
}

fn scale_files() -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(tests_dir().join("scale"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "cpp"))
        .collect();
    files.sort();
    files
}

fn first_difference(want: &str, got: &str) -> String {
    for (i, (w, g)) in want.lines().zip(got.lines()).enumerate() {
        if w != g {
            return format!("line {}: want {w:?}, got {g:?}", i + 1);
        }
    }
    format!(
        "length differs: want {} lines, got {}",
        want.lines().count(),
        got.lines().count()
    )
}

#[test]
#[ignore = "analysis snapshot: set CPP_TUTOR_SNAPSHOT"]
fn write_snapshot() {
    if !asked_to("write") {
        return;
    }
    let started = Instant::now();
    fs::create_dir_all(snapshot_root()).unwrap();
    let mut n = 0;
    corpus::programs_recorded(|path, s, rec| {
        save(&name_of(Path::new(path)), rec, s);
        n += 1;
    });
    for file in scale_files() {
        let src = fs::read_to_string(&file).unwrap();
        let rec = record_with(&src, Lang::Cpp, "", &Limits::raised()).unwrap();
        assert!(
            rec.compile_error.is_none(),
            "{}: {:?}",
            file.display(),
            rec.compile_error
        );
        let s = Session::open(&rec).unwrap();
        save(&name_of(&file), &rec, &s);
        n += 1;
    }
    assert!(n >= 82, "only {n} programs");
    println!(
        "wrote {n} programs to {} in {:.1} s",
        snapshot_root().display(),
        started.elapsed().as_secs_f64()
    );
}

#[test]
#[ignore = "analysis snapshot: set CPP_TUTOR_SNAPSHOT"]
fn check_snapshot() {
    if !asked_to("check") {
        return;
    }
    let mut dirs: Vec<PathBuf> = fs::read_dir(snapshot_root())
        .expect("no snapshot: write it first")
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    assert!(!dirs.is_empty(), "the snapshot is empty");
    let mut failures = Vec::new();
    for dir in &dirs {
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        let s =
            Session::open(&restore(dir)).unwrap_or_else(|e| panic!("{name}: cannot open: {e:?}"));
        let got = canonical(&s);
        let want = fs::read_to_string(dir.join("result.txt")).unwrap();
        if got != want {
            failures.push(format!("{name}: {}", first_difference(&want, &got)));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} programs differ:\n{}",
        failures.len(),
        dirs.len(),
        failures.join("\n")
    );
    println!("checked {} programs", dirs.len());
}
