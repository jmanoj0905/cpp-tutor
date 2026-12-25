use runner::{parse_timings, CancelToken, Lang, RecordRequest, WarmContainer};

#[test]
fn parse_timings_reads_lines() {
    let text = "start 1000\ncompile_end 2500\nvalgrind_start 2600\nrecord_end 9000\n";
    assert_eq!(
        parse_timings(text),
        vec![
            ("start".to_string(), 1000),
            ("compile_end".to_string(), 2500),
            ("valgrind_start".to_string(), 2600),
            ("record_end".to_string(), 9000),
        ]
    );
}

#[test]
fn parse_timings_ignores_garbage() {
    let text = "start 10\n\nnot a line\ncompile_end x\nbad 1 2\nrecord_end 30\n";
    assert_eq!(
        parse_timings(text),
        vec![("start".to_string(), 10), ("record_end".to_string(), 30)]
    );
}

#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and the recorder image"]
fn timings_present_after_record() {
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let src = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/equivalence/loops_returns.cpp"),
    )
    .expect("loops_returns fixture");
    let req = RecordRequest {
        src,
        lang: Lang::Cpp,
        stdin: String::new(),
        limits: runner::Limits::legacy(),
    };
    let warm = WarmContainer::start().expect("warm container");
    let rec = warm
        .record_uncached(&req, &CancelToken::new(), &|_| {})
        .expect("record");
    let st = rec.stages.clone().expect("stage times for a fresh run");
    let compile_end = st.compile_end.expect("compile_end");
    let valgrind_start = st.valgrind_start.expect("valgrind_start");
    let record_end = st.record_end.expect("record_end");
    let order = [
        st.exec_start,
        compile_end,
        valgrind_start,
        record_end,
        st.exec_end,
        st.copied,
    ];
    assert!(
        order.windows(2).all(|w| w[0] <= w[1]),
        "stages not monotonic: {st:?}"
    );
    rec.remove_dir().unwrap();
}
