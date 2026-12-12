//! `cpp-tutor`: the native engine's command line.
//!
//!   cpp-tutor record <file> [--stdin <s>]   record a program, print its run dir
//!   cpp-tutor gate [--group g]... [--only a,b] [--steps-only] [--dump] [--jobs n]
//!                                           run the equivalence gates

use cpp_tutor_cli::gate;
use cpp_tutor_cli::record::{record, Lang};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "usage: cpp-tutor record <file> [--stdin <s>]\n       \
                     cpp-tutor gate [--group g]... [--only a,b] [--steps-only] [--dump] [--jobs n]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("record") => cmd_record(&args[1..]),
        Some("gate") => cmd_gate(&args[1..]),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(64)
        }
    }
}

fn cmd_record(args: &[String]) -> ExitCode {
    let mut file: Option<PathBuf> = None;
    let mut stdin = String::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--stdin" => {
                let Some(s) = args.get(i + 1) else {
                    eprintln!("--stdin needs a value\n{USAGE}");
                    return ExitCode::from(64);
                };
                stdin = s.clone();
                i += 2;
            }
            a if file.is_none() && !a.starts_with("--") => {
                file = Some(PathBuf::from(a));
                i += 1;
            }
            a => {
                eprintln!("unexpected argument {a:?}\n{USAGE}");
                return ExitCode::from(64);
            }
        }
    }
    let Some(file) = file else {
        eprintln!("{USAGE}");
        return ExitCode::from(64);
    };
    let src = match std::fs::read_to_string(&file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{}: {e}", file.display());
            return ExitCode::from(66);
        }
    };
    match record(&src, Lang::from_path(&file), &stdin) {
        Ok(rec) => {
            println!("{}", rec.dir.display());
            if let Some(ce) = rec.compile_error {
                match ce.line {
                    Some(l) => eprintln!("compile error at line {l}: {}", ce.message),
                    None => eprintln!("compile error: {}", ce.message),
                }
                return ExitCode::from(1);
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("cpp-tutor record: {e}");
            ExitCode::from(1)
        }
    }
}

fn cmd_gate(args: &[String]) -> ExitCode {
    let mut opts = gate::Options {
        groups: Vec::new(),
        only: Vec::new(),
        steps_only: false,
        dump: false,
        jobs: 4,
    };
    let mut i = 0;
    while i < args.len() {
        let val = |i: usize| args.get(i + 1).cloned();
        match args[i].as_str() {
            "--steps-only" => opts.steps_only = true,
            "--dump" => opts.dump = true,
            "--group" | "--only" | "--jobs" => {
                let Some(v) = val(i) else {
                    eprintln!("{} needs a value\n{USAGE}", args[i]);
                    return ExitCode::from(64);
                };
                match args[i].as_str() {
                    "--group" => opts.groups.push(v),
                    "--only" => opts.only = v.split(',').map(str::to_string).collect(),
                    _ => match v.parse() {
                        Ok(n) => opts.jobs = n,
                        Err(_) => {
                            eprintln!("--jobs needs a number\n{USAGE}");
                            return ExitCode::from(64);
                        }
                    },
                }
                i += 1;
            }
            a => {
                eprintln!("unexpected argument {a:?}\n{USAGE}");
                return ExitCode::from(64);
            }
        }
        i += 1;
    }
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    match gate::run(&repo, &opts) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("cpp-tutor gate: {e}");
            ExitCode::from(1)
        }
    }
}
