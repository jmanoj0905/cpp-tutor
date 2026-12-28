//! `cpp-tutor show <file> [--step n | --all] [--stdin s]`: records a program
//! (or reuses its cached recording) and prints one visible step's visual
//! JSON, or every step's, a line each.

use crate::record::{record_with, Lang, Limits};
use engine::decode::{Inputs, StepDecoder};
use engine::frames::CallSites;
use engine::json::JsonWriter;
use engine::model::{write_memory_json, CellArena};
use engine::program::Program;
use engine::steps::{build_model_steps, StepSequence};
use std::path::Path;

/// Which steps to print.
#[derive(Debug, Clone, Copy)]
pub enum Steps {
    One(usize),
    All,
}

/// Writes step `step` of `exe` + `log` as
/// `{"step", "steps", "line", "event", "memory"}`. An out-of-range step is
/// an error naming the step count.
/// `end_error` is the run's "Process terminating" text
/// ([`crate::record::Recording::end_error`]).
pub fn step_json(
    exe: &[u8],
    log: &[u8],
    source: &str,
    end_error: Option<&str>,
    display_cap: usize,
    steps: Steps,
) -> Result<String, String> {
    let prog = Program::load(exe, log).map_err(|e| e.to_string())?;
    let trace = prog.trace(log).map_err(|e| e.to_string())?;
    let sites = CallSites::build(&trace, &prog.syms);
    let inp = Inputs {
        trace: &trace,
        model: &prog.model,
        syms: &prog.syms,
        sites: &sites,
    };
    let seq = build_model_steps(inp, source, end_error, display_cap);
    let range = match steps {
        Steps::All => 0..seq.rows.len(),
        Steps::One(step) if step < seq.rows.len() => step..step + 1,
        Steps::One(step) => {
            return Err(format!(
                "step {step} out of range: the program has {} visible steps",
                seq.rows.len()
            ))
        }
    };
    let lines: Vec<String> = range.map(|step| one(inp, &seq, step)).collect();
    Ok(lines.join("\n"))
}

fn one(inp: Inputs, seq: &StepSequence, step: usize) -> String {
    let mut arena = CellArena::default();
    let mem = StepDecoder::default().decode_step(inp, seq, step, &mut arena);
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
    w.into_string()
}

/// `cpp-tutor show`: the JSON, or a message for the exit status.
pub fn show(file: &Path, steps: Steps, stdin: &str, limits: &Limits) -> Result<String, String> {
    let src = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let rec = record_with(&src, Lang::from_path(file), stdin, limits).map_err(|e| e.to_string())?;
    if let Some(ce) = rec.compile_error {
        return Err(match ce.line {
            Some(l) => format!("compile error at line {l}: {}", ce.message),
            None => format!("compile error: {}", ce.message),
        });
    }
    let exe = std::fs::read(&rec.exe).map_err(|e| format!("{}: {e}", rec.exe.display()))?;
    let log = std::fs::read(&rec.log).map_err(|e| format!("{}: {e}", rec.log.display()))?;
    step_json(
        &exe,
        &log,
        &src,
        rec.end_error.as_deref(),
        limits.display_cap as usize,
        steps,
    )
}
