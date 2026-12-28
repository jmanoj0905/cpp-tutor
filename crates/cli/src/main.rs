//! `cpp-tutor`: the native engine's command line.
//!
//!   cpp-tutor record <file> [--stdin <s>]   record a program, print its run dir
//!   cpp-tutor gate [--group g]... [--only a,b] [--steps-only | --analyses [--kind calls|shapes|graph|heap|dp]] [--dump] [--jobs n]
//!                                           run the equivalence gates
//!   cpp-tutor show <file> [--step n | --all] [--stdin <s>]
//!                                           print one visible step's visual JSON,
//!                                           or every step's, a line each
//!   cpp-tutor bench [--runs n] [file...]    time the old and new pipelines
//!   cpp-tutor bench --stages [--cold|--warm] [--runs n] [file...]
//!                                           per-stage run timeline
//!                                           (default: the six timing fixtures)
//!   Limits, for `record` and `show`: --limits legacy|raised, or
//!   --max-steps <n> (instructions recorded) and --display-cap <n> (rows).
//!   cpp-tutor ui-diff <reference-dir> <desktop-dir> [--allowed <path>] [--only <prefix,...>] [--report <out.html>]
//!                                           compare web and desktop UI scenes

use cpp_tutor_cli::record::{record_with, Lang, LimitArgs};
use cpp_tutor_cli::{bench, gate, scale, show, uidiff};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "usage: cpp-tutor record <file> [--stdin <s>] [limits]\n       \
                     cpp-tutor gate [--group g]... [--only a,b] [--steps-only | --analyses [--kind calls|shapes|graph|heap|dp]] [--dump] [--jobs n]\n       \
                     cpp-tutor show <file> [--step n | --all] [--stdin <s>] [limits]\n       \
                     cpp-tutor bench [--runs n] [file...]\n       \
                     cpp-tutor bench --stages [--cold|--warm] [--runs n] [file...]\n       \
                     cpp-tutor bench --scale [limits] [file...]\n       \
                     cpp-tutor ui-diff <reference-dir> <desktop-dir> [--allowed <path>] [--only <prefix,...>] [--report <out.html>]\n\
                     limits: --limits legacy|raised, or --max-steps <n> and/or --display-cap <n>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("record") => cmd_record(&args[1..]),
        Some("gate") => cmd_gate(&args[1..]),
        Some("show") => cmd_show(&args[1..]),
        Some("bench") => cmd_bench(&args[1..]),
        Some("ui-diff") => cmd_ui_diff(&args[1..]),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(64)
        }
    }
}

fn cmd_record(args: &[String]) -> ExitCode {
    let mut file: Option<PathBuf> = None;
    let mut stdin = String::new();
    let mut limits = LimitArgs::default();
    let mut i = 0;
    while i < args.len() {
        match limits.take(&args[i], args.get(i + 1)) {
            Ok(true) => {
                i += 2;
                continue;
            }
            Ok(false) => {}
            Err(e) => {
                eprintln!("{e}\n{USAGE}");
                return ExitCode::from(64);
            }
        }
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
    let limits = match limits.finish() {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            return ExitCode::from(64);
        }
    };
    match record_with(&src, Lang::from_path(&file), &stdin, &limits) {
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
        analyses: Vec::new(),
        dump: false,
        jobs: 4,
    };
    let mut kind = None;
    let mut i = 0;
    while i < args.len() {
        let val = |i: usize| args.get(i + 1).cloned();
        match args[i].as_str() {
            "--steps-only" => opts.steps_only = true,
            "--analyses" => opts.analyses = gate::analyses::Kind::ALL.to_vec(),
            "--kind" => {
                let Some(k) = args.get(i + 1).and_then(|v| gate::analyses::Kind::parse(v)) else {
                    eprintln!("expected --kind calls|shapes|graph|heap|dp");
                    return ExitCode::from(64);
                };
                kind = Some(k);
                i += 1;
            }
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
    if (kind.is_some() && opts.analyses.is_empty())
        || (opts.steps_only && !opts.analyses.is_empty())
    {
        eprintln!("--kind requires --analyses, which conflicts with --steps-only");
        return ExitCode::from(64);
    }
    if let Some(k) = kind {
        opts.analyses = vec![k];
    }
    match gate::run(&repo, &opts) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("cpp-tutor gate: {e}");
            ExitCode::from(1)
        }
    }
}

fn cmd_show(args: &[String]) -> ExitCode {
    let mut file: Option<PathBuf> = None;
    let (mut steps, mut stdin) = (show::Steps::One(0), String::new());
    let mut limits = LimitArgs::default();
    let mut i = 0;
    while i < args.len() {
        match limits.take(&args[i], args.get(i + 1)) {
            Ok(true) => {
                i += 2;
                continue;
            }
            Ok(false) => {}
            Err(e) => {
                eprintln!("{e}\n{USAGE}");
                return ExitCode::from(64);
            }
        }
        match args[i].as_str() {
            "--all" => {
                steps = show::Steps::All;
                i += 1;
            }
            "--step" | "--stdin" => {
                let Some(v) = args.get(i + 1) else {
                    eprintln!("{} needs a value\n{USAGE}", args[i]);
                    return ExitCode::from(64);
                };
                if args[i] == "--stdin" {
                    stdin = v.clone();
                } else {
                    match v.parse() {
                        Ok(n) => steps = show::Steps::One(n),
                        Err(_) => {
                            eprintln!("--step needs a number\n{USAGE}");
                            return ExitCode::from(64);
                        }
                    }
                }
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
    let limits = match limits.finish() {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            return ExitCode::from(64);
        }
    };
    match show::show(&file, steps, &stdin, &limits) {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("cpp-tutor show: {e}");
            ExitCode::from(1)
        }
    }
}

fn cmd_bench(args: &[String]) -> ExitCode {
    let (mut files, mut runs) = (Vec::new(), None::<usize>);
    let (mut stages, mut cold, mut scale) = (false, false, false);
    let mut limits = LimitArgs::default();
    let mut i = 0;
    while i < args.len() {
        match limits.take(&args[i], args.get(i + 1)) {
            Ok(false) => {}
            Ok(true) if scale => {
                i += 2;
                continue;
            }
            Ok(true) => {
                eprintln!("limits need --scale first\n{USAGE}");
                return ExitCode::from(64);
            }
            Err(e) => {
                eprintln!("{e}\n{USAGE}");
                return ExitCode::from(64);
            }
        }
        match args[i].as_str() {
            "--scale" => {
                scale = true;
                i += 1;
            }
            "--stages" => {
                stages = true;
                i += 1;
            }
            "--cold" | "--warm" => {
                cold = args[i] == "--cold";
                i += 1;
            }
            "--runs" => {
                let Some(n) = args.get(i + 1).and_then(|v| v.parse().ok()) else {
                    eprintln!("--runs needs a number\n{USAGE}");
                    return ExitCode::from(64);
                };
                runs = Some(n);
                i += 2;
            }
            a if !a.starts_with("--") => {
                files.push(PathBuf::from(a));
                i += 1;
            }
            a => {
                eprintln!("unexpected argument {a:?}\n{USAGE}");
                return ExitCode::from(64);
            }
        }
    }
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let result = if scale {
        limits
            .finish_or(runner::Limits::raised())
            .and_then(|l| scale::run(&repo, &files, l))
    } else if stages {
        bench::stages(&repo, &files, runs.unwrap_or(5), cold)
    } else {
        bench::run(&repo, &files, runs.unwrap_or(3))
    };
    match result {
        Ok(t) => {
            print!("{t}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("cpp-tutor bench: {e}");
            ExitCode::from(1)
        }
    }
}

fn cmd_ui_diff(args: &[String]) -> ExitCode {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let (mut allowed, mut only) = (None::<PathBuf>, Vec::new());
    let mut report = None::<PathBuf>;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--allowed" | "--only" | "--report" => {
                let Some(v) = args.get(i + 1) else {
                    eprintln!("{} needs a value\n{USAGE}", args[i]);
                    return ExitCode::from(64);
                };
                if args[i] == "--allowed" {
                    allowed = Some(PathBuf::from(v));
                } else if args[i] == "--report" {
                    report = Some(PathBuf::from(v));
                } else {
                    only = v
                        .split(',')
                        .filter(|p| !p.is_empty())
                        .map(str::to_string)
                        .collect();
                }
                i += 2;
            }
            a if dirs.len() < 2 && !a.starts_with("--") => {
                dirs.push(PathBuf::from(a));
                i += 1;
            }
            a => {
                eprintln!("unexpected argument {a:?}\n{USAGE}");
                return ExitCode::from(64);
            }
        }
    }
    if dirs.len() != 2 {
        eprintln!("{USAGE}");
        return ExitCode::from(64);
    }
    let default = PathBuf::from("tests/ui-parity/allowed.json");
    let allowed = allowed.or_else(|| default.exists().then_some(default));
    let opts = uidiff::Options {
        web_dir: &dirs[0],
        desktop_dir: &dirs[1],
        allowed: allowed.as_deref(),
        only,
    };
    match uidiff::run_report(&opts, report.as_deref()) {
        Ok((report, ok)) => {
            print!("{report}");
            if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(e) => {
            eprintln!("cpp-tutor ui-diff: {e}");
            ExitCode::from(1)
        }
    }
}
