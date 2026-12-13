//! `cpp-tutor bench [--runs n] [file...]`: per program (the six timing
//! fixtures by default), the old pipeline against the new one.
//!
//! - `old s`: today's tracer image end to end, as the backend runs it
//!   (`docker run … cpp-tutor-tracer:dev python run_cpp_backend.py … --jsondump`:
//!   compile, Valgrind, the Python postprocessor, the JSON on stdout);
//! - `record s`: an uncached `cpp-tutor record` (docker, compile, recorder);
//! - `load ms`: the executable's DWARF, symbols and seed image;
//! - `index ms`: indexing the log (step table, checkpoints);
//! - `steps ms`: the visible step sequence (a program cut at `MAX_STEPS`
//!   also decodes the rows its loop check fingerprints);
//! - `seek+decode µs`: the mean `seek` + decode of one visible step;
//! - `json ms`: the visual JSON of every visible step;
//! - `engine ms`: load + index + steps + json.
//!
//! Wall times are the median of `--runs` (default 3) for the docker
//! columns and of 5 for the engine's.

use crate::record::{record, record_uncached, Lang};
use engine::decode::{Inputs, StepDecoder};
use engine::frames::CallSites;
use engine::json::JsonWriter;
use engine::model::{write_memory_json, CellArena};
use engine::program::Program;
use engine::steps::build_model_steps;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The spec's timing fixtures.
pub const FIXTURES: [&str; 6] = [
    "frontend/tests/fixtures/trie.cpp",
    "frontend/tests/fixtures/graph/shortestPathDAG.cpp",
    "frontend/tests/fixtures/graph/islands.cpp",
    "frontend/tests/fixtures/graph/dijkstra.cpp",
    "frontend/tests/fixtures/dp/coin-change.cpp",
    "frontend/tests/fixtures/recursion/nqueens.cpp",
];

/// The old pipeline's image and the backend's container flags.
const OLD_IMAGE: &str = "cpp-tutor-tracer:dev";
const OLD_FLAGS: [&str; 9] = [
    "--net=none",
    "--cap-drop",
    "all",
    "--user=netuser",
    "--memory=4g",
    "--cpus=1",
    "--pids-limit=128",
    "--rm",
    "-i",
];

/// One program's row.
pub struct Row {
    pub name: String,
    pub rows: usize,
    pub raw_steps: usize,
    pub old: Option<Duration>,
    pub record: Duration,
    pub load: Duration,
    pub index: Duration,
    pub steps: Duration,
    pub seek_decode: Duration,
    pub json: Duration,
    pub analysis: [Duration; 6],
}

fn median(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[v.len() / 2]
}

fn time<T>(f: impl FnOnce() -> T) -> (Duration, T) {
    let t = Instant::now();
    let r = f();
    (t.elapsed(), r)
}

/// The old pipeline once, end to end; None when its image is missing or
/// the run fails.
fn old_run(src: &str, lang: Lang) -> Option<Duration> {
    let t = Instant::now();
    let ok = Command::new("docker")
        .arg("run")
        .args(OLD_FLAGS)
        .arg(OLD_IMAGE)
        .args([
            "python",
            "/opt/tracer/run_cpp_backend.py",
            src,
            lang.arg(),
            "--jsondump",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()?
        .success();
    ok.then(|| t.elapsed())
}

/// Times the engine's phases on one recording (see the module docs).
fn engine_times(
    exe: &[u8],
    log: &[u8],
    src: &str,
    end_error: Option<&str>,
    row: &mut Row,
) -> Result<(), String> {
    let (mut load, mut index, mut steps, mut sd, mut json) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for _ in 0..5 {
        let (t, prog) = time(|| Program::load(exe, log));
        let prog = prog.map_err(|e| e.to_string())?;
        load.push(t);
        let (t, trace) = time(|| prog.trace(log));
        let trace = trace.map_err(|e| e.to_string())?;
        index.push(t);
        let t0 = Instant::now();
        let sites = CallSites::build(&trace, &prog.syms);
        let inp = Inputs {
            trace: &trace,
            model: &prog.model,
            syms: &prog.syms,
            sites: &sites,
        };
        let seq = build_model_steps(inp, src, end_error);
        steps.push(t0.elapsed());
        row.rows = seq.rows.len();
        row.raw_steps = trace.len();

        let mut dec = StepDecoder::default();
        let mut arena = CellArena::default();
        let t0 = Instant::now();
        for r in &seq.rows {
            let m = dec.decode_row(inp, r, &mut arena);
            arena = m.into_arena();
        }
        sd.push(t0.elapsed() / seq.rows.len().max(1) as u32);

        let mut w = JsonWriter::new();
        let t0 = Instant::now();
        w.begin_array();
        for r in &seq.rows {
            let m = dec.decode_row(inp, r, &mut arena);
            write_memory_json(&m, &mut w);
            arena = m.into_arena();
        }
        w.end_array();
        json.push(t0.elapsed());
    }
    row.load = median(load);
    row.index = median(index);
    row.steps = median(steps);
    row.seek_decode = median(sd);
    row.json = median(json);
    Ok(())
}

/// Benchmarks one program.
pub fn bench_one(file: &Path, runs: usize) -> Result<Row, String> {
    let src = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let lang = Lang::from_path(file);
    let name = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut row = Row {
        name,
        rows: 0,
        raw_steps: 0,
        old: None,
        record: Duration::ZERO,
        load: Duration::ZERO,
        index: Duration::ZERO,
        steps: Duration::ZERO,
        seek_decode: Duration::ZERO,
        json: Duration::ZERO,
        analysis: Default::default(),
    };
    let mut recs = Vec::new();
    let mut olds = Vec::new();
    for _ in 0..runs.max(1) {
        let (t, rec) = time(|| record_uncached(&src, lang, ""));
        let rec = rec.map_err(|e| e.to_string())?;
        let _ = std::fs::remove_dir_all(&rec.dir);
        recs.push(t);
        if let Some(t) = old_run(&src, lang) {
            olds.push(t);
        }
    }
    row.record = median(recs);
    row.old = (!olds.is_empty()).then(|| median(olds));

    let rec = record(&src, lang, "").map_err(|e| e.to_string())?;
    if rec.compile_error.is_some() {
        return Err(format!("{}: compile error", file.display()));
    }
    let exe = std::fs::read(&rec.exe).map_err(|e| format!("{}: {e}", rec.exe.display()))?;
    let log = std::fs::read(&rec.log).map_err(|e| format!("{}: {e}", rec.log.display()))?;
    engine_times(&exe, &log, &src, rec.end_error.as_deref(), &mut row)?;
    let mut samples: [Vec<Duration>; 6] = Default::default();
    for _ in 0..5 {
        let s = engine::Session::open(&rec).map_err(|e| e.to_string())?;
        let start = Instant::now();
        let calls = time(|| s.call_tree()).0;
        let shapes = time(|| (s.shape_info(), s.graph_history())).0;
        let (dp, a) = time(|| s.dp());
        let mut reads = Duration::ZERO;
        for c in &a.candidates {
            let elapsed = time(|| (a.read_steps(&s, c), a.cone(&s, c))).0;
            reads = reads.max(elapsed);
        }
        let all = start.elapsed();
        let mut view = Duration::ZERO;
        for step in 0..s.rows() {
            view = view.max(time(|| engine::analysis::shapes::shapes_at(&s, step)).0);
            view = view.max(time(|| engine::analysis::graph::graph_at(&s, step)).0);
            for c in &a.candidates {
                view = view.max(time(|| a.dp_view(&s, c, step)).0);
            }
        }
        for (sample, t) in samples
            .iter_mut()
            .zip([calls, shapes, dp, reads, view, all])
        {
            sample.push(t);
        }
    }
    row.analysis = samples.map(median);
    Ok(row)
}

fn ms(d: Duration) -> String {
    format!("{:.1}", d.as_secs_f64() * 1e3)
}

/// The Markdown table of `rows`.
pub fn table(rows: &[Row]) -> String {
    let mut s = String::from(
        "| program | raw steps | visible | old s | record s | load ms | index ms | steps ms | seek+decode µs/step | json ms | engine ms |\n\
         |---|---|---|---|---|---|---|---|---|---|---|\n",
    );
    for r in rows {
        let engine = r.load + r.index + r.steps + r.json;
        s.push_str(&format!(
            "| {} | {} | {} | {} | {:.2} | {} | {} | {} | {:.0} | {} | {} |\n",
            r.name,
            r.raw_steps,
            r.rows,
            r.old
                .map_or("-".to_string(), |d| format!("{:.2}", d.as_secs_f64())),
            r.record.as_secs_f64(),
            ms(r.load),
            ms(r.index),
            ms(r.steps),
            r.seek_decode.as_secs_f64() * 1e6,
            ms(r.json),
            ms(engine),
        ));
    }
    s.push_str("\n| analyses (ms) | calls | shapes | DP detection | reads + cone max | view max | background total |\n|---|---|---|---|---|---|---|\n");
    for r in rows {
        let times = r.analysis.map(|t| format!("{:.3}", t.as_secs_f64() * 1e3));
        s.push_str(&format!("| {} | {} |\n", r.name, times.join(" | ")));
    }
    s
}

/// `cpp-tutor bench`: `files` (or the six fixtures, under `repo`).
pub fn run(repo: &Path, files: &[PathBuf], runs: usize) -> Result<String, String> {
    let files: Vec<PathBuf> = if files.is_empty() {
        FIXTURES.iter().map(|f| repo.join(f)).collect()
    } else {
        files.to_vec()
    };
    let mut rows = Vec::new();
    for f in &files {
        eprintln!("bench: {}", f.display());
        rows.push(bench_one(f, runs)?);
    }
    Ok(table(&rows))
}
