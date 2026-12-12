//! `cpp-tutor show <file> [--step n] [--stdin s]`: records a program (or
//! reuses its cached recording) and prints one visible step's visual JSON.

use crate::record::{record, Lang};
use engine::decode::{hash_json, Inputs, StepDecoder};
use engine::frames::{frames_at, CallSites};
use engine::json::JsonWriter;
use engine::model::{write_memory_json, CellArena};
use engine::program::Program;
use engine::steps::{build_steps, fingerprint, StepRow, StepSequence};
use std::cell::RefCell;
use std::path::Path;

/// The visible steps of a recording, as the gate builds them: each row
/// fingerprinted by the hash of its visual model's JSON.
pub fn build_rows<'a>(inp: Inputs<'a, '_>, source: &str) -> StepSequence<'a> {
    let dec = RefCell::new((StepDecoder::default(), CellArena::default(), JsonWriter::new()));
    let fp = |row: &StepRow| -> u64 {
        let mut g = dec.borrow_mut();
        let (d, arena, w) = &mut *g;
        let mem = d.decode_row(inp, row, arena);
        w.clear();
        write_memory_json(&mem, w);
        *arena = mem.into_arena();
        fingerprint(row, hash_json(w.as_str()))
    };
    let (trace, model, syms, sites) = (inp.trace, inp.model, inp.syms, inp.sites);
    build_steps(
        trace,
        |i| frames_at(trace, model, syms, sites, i, &trace.seek(i)),
        fp,
        source,
    )
}

/// Writes step `step` of `exe` + `log` as
/// `{"step", "steps", "line", "event", "memory"}`. An out-of-range step is
/// an error naming the step count.
pub fn step_json(exe: &[u8], log: &[u8], source: &str, step: usize) -> Result<String, String> {
    let prog = Program::load(exe, log).map_err(|e| e.to_string())?;
    let trace = prog.trace(log).map_err(|e| e.to_string())?;
    let sites = CallSites::build(&trace, &prog.syms);
    let inp = Inputs {
        trace: &trace,
        model: &prog.model,
        syms: &prog.syms,
        sites: &sites,
    };
    let seq = build_rows(inp, source);
    if step >= seq.rows.len() {
        return Err(format!(
            "step {step} out of range: the program has {} visible steps",
            seq.rows.len()
        ));
    }
    let mut arena = CellArena::default();
    let mem = StepDecoder::default().decode_step(inp, &seq, step, &mut arena);
    let row = &seq.rows[step];
    let mut w = JsonWriter::new();
    w.begin_object();
    w.key("step");
    w.u64(step as u64);
    w.key("steps");
    w.u64(seq.rows.len() as u64);
    w.key("line");
    w.i64(row.line as i64);
    w.key("event");
    w.string(seq.event_name(step));
    w.key("memory");
    write_memory_json(&mem, &mut w);
    w.end_object();
    Ok(w.into_string())
}

/// `cpp-tutor show`: the JSON, or a message for the exit status.
pub fn show(file: &Path, step: usize, stdin: &str) -> Result<String, String> {
    let src = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let rec = record(&src, Lang::from_path(file), stdin).map_err(|e| e.to_string())?;
    if let Some(ce) = rec.compile_error {
        return Err(match ce.line {
            Some(l) => format!("compile error at line {l}: {}", ce.message),
            None => format!("compile error: {}", ce.message),
        });
    }
    let exe = std::fs::read(&rec.exe).map_err(|e| format!("{}: {e}", rec.exe.display()))?;
    let log = std::fs::read(&rec.log).map_err(|e| format!("{}: {e}", rec.log.display()))?;
    step_json(&exe, &log, &src, step)
}
