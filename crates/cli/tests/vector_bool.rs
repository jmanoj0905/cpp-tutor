//! Gate class V7, pinned without the web goldens: the engine reads
//! `vector<bool>`'s packed bits correctly across word boundaries. The old
//! tracer shows most of `big(70, true)` as false; the engine must show
//! every bit true except the one `big[65] = false` cleared. The
//! `stl-vector-bool*` allowlist entries in `tests/ui-parity/allowed.json`
//! cite this test.
//!
//! Records `tests/fixtures/stl/vector-bool.cpp` in the recorder image, so
//! it runs only with `CPP_TUTOR_DOCKER=1 ... -- --ignored`.

use engine::model::{CellArena, VisualMemory};
use engine::Session;
use runner::{CancelToken, Lang, RecordRequest};
use std::path::PathBuf;

fn bits(m: &VisualMemory, name: &str) -> Option<Vec<String>> {
    let frame = m.frames.last()?;
    let cell = frame
        .cells
        .indices()
        .map(|i| m.cells.cell(i as u32))
        .find(|c| m.cells.get(c.name) == name)?;
    let kids = cell.children?;
    Some(
        kids.indices()
            .map(|j| m.cells.get(m.cells.cell(j as u32).display_value).to_owned())
            .collect(),
    )
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn big_vector_bool_decodes_every_word() {
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/stl/vector-bool.cpp");
    let req = RecordRequest {
        src: std::fs::read_to_string(&path).unwrap(),
        lang: Lang::Cpp,
        stdin: String::new(),
        limits: runner::Limits::legacy(),
    };
    let rec = runner::record(&req, &CancelToken::new(), &|_| {}).unwrap();
    assert!(rec.compile_error.is_none());
    let s = Session::open(&rec).unwrap();
    // Line 10 (main's closing brace), where every `stl-vector-bool*` UI
    // parity case is captured: `big[65] = false` has run.
    let at = (0..s.rows())
        .find(|&i| s.row(i).line == 10)
        .expect("a row on line 10");
    let mut arena = CellArena::default();
    let m = s.model_at(at, &mut arena);
    let big = bits(&m, "big").expect("big in main");
    assert_eq!(big.len(), 70);
    for (i, v) in big.iter().enumerate() {
        let want = if i == 65 { "false" } else { "true" };
        assert_eq!(v, want, "big[{i}]");
    }
    let test = bits(&m, "test").expect("test in main");
    let want: Vec<_> = (0..10)
        .map(|i| if i == 3 { "true" } else { "false" })
        .collect();
    assert_eq!(test, want);
}
