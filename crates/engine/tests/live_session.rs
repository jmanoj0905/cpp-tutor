use engine::decode::StepDecoder;
use engine::json::JsonWriter;
use engine::model::{write_memory_json, CellArena};
use engine::{LiveSession, Session, Trace};
use runner::{Limits, LiveFiles, Recording};
use std::{fs, io::Read, path::PathBuf, sync::Arc};

fn data(name: &str) -> Vec<u8> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(fs::File::open(format!("tests/data/{name}.gz")).unwrap())
        .read_to_end(&mut out)
        .unwrap();
    out
}

struct Temp(Recording);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0.dir);
    }
}
fn recording(name: &str, log: &[u8]) -> Temp {
    let dir = std::env::temp_dir().join(format!(
        "cpp-live-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    fs::create_dir(&dir).unwrap();
    let tmp = Temp(Recording {
        exe: dir.join("usercode.exe"),
        log: dir.join("run.tlog"),
        dir,
        compile_error: None,
        end_error: None,
        stages: None,
        limits: Limits::legacy(),
        stopped: None,
    });
    let r = &tmp.0;
    let src = [
        PathBuf::from(format!("tests/data/{name}.cpp")),
        PathBuf::from(format!("../../tests/equivalence/{name}.cpp")),
        PathBuf::from(format!("../../tests/fixtures/recursion/{name}.cpp")),
        PathBuf::from(format!("../../tests/fixtures/graph/{name}.cpp")),
    ]
    .into_iter()
    .find(|p| p.is_file())
    .unwrap();
    fs::copy(src, r.dir.join("usercode.cpp")).unwrap();
    fs::write(&r.exe, data(&format!("{name}.exe"))).unwrap();
    fs::write(&r.log, log).unwrap();
    tmp
}
fn live(r: &Recording) -> LiveSession {
    let src = fs::read_to_string(r.dir.join("usercode.cpp")).unwrap();
    LiveSession::new(
        src.into(),
        Arc::new(LiveFiles {
            exe: fs::read(&r.exe).unwrap(),
            log: fs::File::open(&r.log).unwrap(),
        }),
        r.limits,
    )
}
fn same(a: &Session, b: &Session, i: usize) {
    assert_eq!(a.row(i), b.row(i));
    assert_eq!(a.stdout_at(i), b.stdout_at(i));
    assert_eq!(a.error_at(i), b.error_at(i));
    assert_eq!(a.output_len(i), a.stdout_at(i).len());
    assert_eq!(a.output_range(i, 0..usize::MAX), a.stdout_at(i));
}
fn model(s: &Session, i: usize) -> String {
    let mut out = JsonWriter::new();
    write_memory_json(
        &s.decode_with(i, &mut StepDecoder::default(), &mut CellArena::default()),
        &mut out,
    );
    out.into_string()
}
#[test]
fn published_prefixes_and_final_rows_match_every_fixture() {
    let mut seed = 3995u64;
    let mut seen = 0;
    for f in fs::read_dir("tests/data").unwrap() {
        let filename = f.unwrap().file_name().into_string().unwrap();
        let Some(name) = filename.strip_suffix(".tlog.gz") else {
            continue;
        };
        let log = data(&format!("{name}.tlog"));
        let tmp = recording(name, &log);
        let r = &tmp.0;
        let expected = Session::open(r).unwrap();
        let mut stream = live(r);
        fs::remove_file(&r.log).unwrap();
        fs::remove_file(&r.exe).unwrap();
        let mut at = 0;
        let mut old: Option<Arc<Session>> = None;
        let mut count = 0;
        while at < log.len() {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            at = (at + 1 + ((seed >> 32) as usize % 16384)).min(log.len());
            let advance = stream.advance(at as u64).unwrap();
            assert_eq!(stream.advance(at as u64).unwrap().rows, advance.rows);
            if advance.rows == 0 {
                assert!(stream.publish().is_none());
                continue;
            }
            let s = stream.publish().unwrap();
            assert!(!s.is_final() && s.label().is_none());
            assert!(s.rows() >= count);
            assert_eq!(s.rows(), advance.rows);
            for i in count..s.rows().min(expected.rows()) {
                same(&s, &expected, i);
            }
            // Stepping over and out of calls, as far as it is recorded. A
            // loop found at the end cuts the rows, and what they lead to.
            if s.rows() <= expected.rows() {
                for i in (0..s.rows()).rev().take(300) {
                    let so_far = |to: Option<usize>| to.filter(|&to| to < s.rows());
                    assert_eq!(s.step_over(i), so_far(expected.step_over(i)), "{name} {i}");
                    assert_eq!(s.step_out(i), so_far(expected.step_out(i)), "{name} {i}");
                }
            }
            if let Some(prev) = &old {
                assert!(s.revision() >= prev.revision());
                for i in 0..prev.rows() {
                    assert_eq!(prev.row(i), s.row(i));
                }
            } else {
                old = Some(s.clone());
            }
            count = s.rows();
        }
        let final_session = stream.finish(r).unwrap();
        assert!(final_session.is_final());
        assert_eq!(final_session.label(), expected.label(), "{name}");
        assert_eq!(final_session.rows(), expected.rows(), "{name}");
        for i in 0..expected.rows() {
            same(&final_session, &expected, i);
        }
        if let Some(s) = old {
            assert!(final_session.revision() > s.revision());
            assert_eq!(model(&s, 0), model(&expected, 0));
            assert_eq!(
                model(&final_session, expected.rows() - 1),
                model(&expected, expected.rows() - 1)
            );
        }
        seen += 1;
    }
    assert!(seen >= 14);
}

#[test]
fn utf8_cuts_long_lines_and_user_stop_preserve_previous_rows() {
    use tracelog::{LogWriter, StepRec};
    let base = data("loops_returns.tlog");
    let t = Trace::index(&base).unwrap();
    let mut w = LogWriter::new(Vec::new(), t.arch(), t.load_base(), "x").unwrap();
    for i in 0..12 {
        let s = t.step(i);
        match i {
            0 => {
                w.stdout(1, &[b'x'; 8191]).unwrap();
                w.stdout(1, &[0xe2]).unwrap();
                w.stdout(1, &[0x82, 0xac, b'\n', 0xc2]).unwrap();
            }
            1 => {
                w.stdout(1, &[0xa2, b'\n']).unwrap();
                w.stdout(2, b"ignore").unwrap();
            }
            2 => w.stdout(1, &[b'\n'; 20000]).unwrap(),
            _ => {}
        }
        w.step(&StepRec {
            ip: s.ip,
            fp: s.fp,
            sp: s.sp,
            line: i as i32 + 1,
            saved: None,
            flags: s.flags,
            ret_reg: 0,
            lines: vec![],
        })
        .unwrap();
    }
    let log = w.into_inner();
    let mut tmp = recording("loops_returns", &log);
    tmp.0.stopped = Some(runner::StopReason::User);
    let mut l = live(&tmp.0);
    for n in [0, 1, 8, 16, 8192, log.len()] {
        l.advance(n as u64).unwrap();
    }
    let old = l.publish().unwrap();
    let s = l.finish(&tmp.0).unwrap();
    assert_eq!(
        s.label(),
        Some("Stopped by you. Trace the steps recorded so far.")
    );
    assert_eq!(old.label(), None);
    assert_eq!(old.output_range(0, 8189..9999), "xx€\n�");
    assert_eq!(s.output_range(1, 8191..9999), "€\n��\n");
    assert_eq!(s.output_line_count(2), 20003);
    assert_eq!(s.output_line_start(2, 1), Some(8195));
    assert_eq!(s.output_line_start(2, 20002), Some(s.output_len(2)));
    assert_eq!(s.output_line_start(2, 20003), None);
    assert_eq!(s.stdout_at(0), old.stdout_at(0));
}
