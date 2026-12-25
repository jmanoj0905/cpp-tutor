//! `cpp-tutor bench --scale [limits] [file...]`: how the engine copes with
//! long runs (`tests/scale` at the raised limits by default).
//!
//! - `log MB`, `B/step`: the recording, and its size a recorded step
//!   without the first one, which carries the program's starting memory;
//! - `feed kstep/s`: indexing and filtering the log as it would arrive
//!   live, in 256 KiB pieces with a snapshot after each;
//! - `open ms`: opening the finished recording;
//! - `jump ms`: seek and decode of rows far apart, median / worst (a fresh
//!   decoder each time);
//! - `calls`, `shapes`, `graph`, `dp ms`: each whole-trace analysis;
//! - `RSS MB`: this process after opening, and after the analyses.
//!
//! Times are of one run after the recording is in the page cache.

use crate::record::{from_path, record_with};
use engine::{decode::StepDecoder, model::CellArena, LiveSession, Session};
use runner::{Limits, LiveFiles};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};
use tracelog::{Parsed, Record};

/// The process's resident memory in MB, now.
fn rss() -> u64 {
    std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok()?.trim().parse::<u64>().ok())
        .unwrap_or(0)
        / 1024
}

pub fn run(repo: &Path, files: &[PathBuf], limits: Limits) -> Result<String, String> {
    let mut files = files.to_vec();
    if files.is_empty() {
        let dir = fs::read_dir(repo.join("tests/scale")).map_err(|e| e.to_string())?;
        files.extend(dir.flatten().map(|e| e.path()));
        files.sort();
    }
    let mut out = String::from(
        "| program | raw steps | rows | log MB | B/step | feed kstep/s | open ms | jump ms | calls ms | shapes ms | graph ms | dp ms | RSS MB |\n|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|\n",
    );
    for file in &files {
        let src = fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let rec = record_with(&src, from_path(file), "", &limits).map_err(|e| e.to_string())?;
        if let Some(e) = &rec.compile_error {
            return Err(format!("{}: {}", file.display(), e.message));
        }
        let ms = |t: Instant| t.elapsed().as_secs_f64() * 1e3;
        let io = |e: std::io::Error| e.to_string();
        let log = fs::read(&rec.log).map_err(io)?;
        let first = first_step_len(&log);
        let bytes = log.len();
        drop(log);

        let files = Arc::new(LiveFiles {
            exe: fs::read(&rec.exe).map_err(io)?,
            log: fs::File::open(&rec.log).map_err(io)?,
        });
        let t = Instant::now();
        let mut live = LiveSession::new(src.as_str().into(), files, limits);
        let mut at = 0;
        while at < bytes as u64 {
            at = (at + (256 << 10)).min(bytes as u64);
            let now = live.advance(at).map_err(|e| e.to_string())?;
            live.publish();
            if now.cap_reached {
                break;
            }
        }
        let fed = live.advance(at).map_err(|e| e.to_string())?.raw_steps;
        let feed = fed as f64 / ms(t);
        drop(live);

        let t = Instant::now();
        let s = Session::open(&rec).map_err(|e| e.to_string())?;
        let open = ms(t);
        let mut jumps: Vec<f64> = (0..200)
            .map(|k| {
                // Far apart, and in no order the checkpoints favour.
                let row = (k * 7919 + 13) * 104_729 % s.rows();
                let t = Instant::now();
                let mut arena = CellArena::default();
                s.decode_with(row, &mut StepDecoder::default(), &mut arena);
                ms(t)
            })
            .collect();
        jumps.sort_by(f64::total_cmp);
        let opened = rss();
        let name = file.file_stem().unwrap_or_default().to_string_lossy();
        eprintln!("{name}: feed {feed:.0} kstep/s, open {open:.0} ms, {opened} MB");
        let timed = |what: &str, f: &dyn Fn()| {
            let t = Instant::now();
            f();
            let took = ms(t);
            eprintln!("{name}: {what} {took:.0} ms, {} MB", rss());
            took
        };
        if std::env::var_os("SCALE_DECODE").is_some() {
            timed("decode", &|| {
                let mut m = engine::stream::ModelStream::new(&s);
                for i in 0..s.rows() {
                    m.advance_to(i);
                }
                eprintln!("{} of {} decoded", m.decoded(), s.rows());
            });
        }
        let calls = timed("calls", &|| {
            s.call_tree();
        });
        let shapes = timed("shapes", &|| {
            s.shape_info();
        });
        let graph = timed("graph", &|| {
            s.graph_history();
        });
        let dp = timed("dp", &|| {
            let dp = s.dp();
            eprintln!("{name}: {} dp candidates", dp.dp_candidates().len());
            for c in dp.dp_candidates() {
                dp.read_steps(&s, c);
                dp.cone(&s, c);
            }
        });
        let raw = s.trace().len();
        let row = format!(
            "| {} | {raw} | {} | {:.1} | {:.0} | {feed:.0} | {open:.0} | {:.2} / {:.2} | {calls:.0} | {shapes:.0} | {graph:.0} | {dp:.0} | {opened} / {} |\n",
            name,
            s.rows(),
            bytes as f64 / 1e6,
            (bytes - first) as f64 / raw.max(1) as f64,
            jumps[jumps.len() / 2],
            jumps[jumps.len() - 1],
            rss(),
        );
        out.push_str(&row);
    }
    Ok(out)
}

/// Bytes up to the end of the first step.
fn first_step_len(log: &[u8]) -> usize {
    let mut cursor = tracelog::PrefixCursor::new();
    loop {
        let at = cursor.offset() as usize;
        match cursor.push(&log[at..]) {
            Ok(Parsed::Record(Record::Step { .. })) => return cursor.offset() as usize,
            Ok(Parsed::Header(_) | Parsed::Record(_)) => {}
            _ => return at,
        }
    }
}
