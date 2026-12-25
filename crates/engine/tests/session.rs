use engine::decode::{Inputs, StepDecoder};
use engine::frames::CallSites;
use engine::json::JsonWriter;
use engine::model::{write_memory_json, CellArena, VisualMemory};
use engine::program::Program;
use engine::session::Session;
use engine::steps::{build_model_steps, DISPLAY_CAP};
use runner::Recording;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

fn gunzip(path: &Path) -> Vec<u8> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(fs::File::open(path).unwrap())
        .read_to_end(&mut out)
        .unwrap();
    out
}

fn recording() -> Recording {
    let dir = std::env::temp_dir().join(format!("cpp-tutor-session-test-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let source_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/equivalence/loops_returns.cpp");
    fs::write(&dir.join("usercode.cpp"), fs::read(source_path).unwrap()).unwrap();
    let exe = dir.join("usercode.exe");
    let log = dir.join("trace.tlog");
    fs::write(&exe, gunzip(&data("loops_returns.exe.gz"))).unwrap();
    fs::write(&log, gunzip(&data("loops_returns.tlog.gz"))).unwrap();
    Recording {
        dir,
        exe,
        log,
        compile_error: None,
        end_error: None,
        stages: None,
        limits: runner::Limits::legacy(),
        stopped: false,
    }
}

fn memory_json(memory: &VisualMemory) -> String {
    let mut out = JsonWriter::new();
    write_memory_json(memory, &mut out);
    out.into_string()
}

#[test]
fn session_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Session>();
}

#[test]
fn session_open_matches_cli_show_for_loops_returns() {
    let rec = recording();
    let session = Session::open(&rec).unwrap();
    assert!(std::ptr::eq(session.analyses(), session.analyses()));

    let source = fs::read_to_string(rec.dir.join("usercode.cpp")).unwrap();
    let exe = fs::read(&rec.exe).unwrap();
    let log = fs::read(&rec.log).unwrap();
    let program = Program::load(&exe, &log).unwrap();
    let trace = program.trace(&log).unwrap();
    let sites = CallSites::build(&trace, &program.syms);
    let inputs = Inputs {
        trace: &trace,
        model: &program.model,
        syms: &program.syms,
        sites: &sites,
    };
    let steps = build_model_steps(inputs, &source, None, DISPLAY_CAP);
    assert_eq!(session.rows(), steps.rows.len());

    let mut expected_arena = CellArena::default();
    let mut expected_decoder = StepDecoder::default();
    let mut actual_arena = CellArena::default();
    for i in 0..session.rows() {
        assert_eq!(session.row(i).line, steps.rows[i].line);
        let expected = expected_decoder.decode_step(inputs, &steps, i, &mut expected_arena);
        let actual = session.model_at(i, &mut actual_arena);
        assert_eq!(memory_json(&actual), memory_json(&expected), "step {i}");
        assert_eq!(
            session.stdout_at(i).as_bytes(),
            trace.stdout_at(steps.rows[i].raw as usize)
        );
        assert_eq!(session.error_at(i), steps.rows[i].error.as_deref());
    }
    let _ = fs::remove_dir_all(rec.dir);
}
