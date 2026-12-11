//! `cpp-tutor`: the native engine's command line.
//!
//!   cpp-tutor record <file> [--stdin <s>]   record a program, print its run dir

use cpp_tutor_cli::record::{record, Lang};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "usage: cpp-tutor record <file> [--stdin <s>]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("record") => cmd_record(&args[1..]),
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
