//! A run shown while it records: the transitions, what the window keeps,
//! and the loop that turns a growing log into sessions.
use cpp_tutor_app::{
    keymap::Action,
    live::{follow, Feed},
    run::{reduce, Effect, RunEvent, RunState},
    state::{AppState, View},
    views::{editor_pane::Editor, root},
};
use eframe::egui::{pos2, vec2, Context, RawInput, Rect};
use engine::{LiveSession, Session};
use runner::{
    CancelToken, EnvStatus, Growth, Lang, Limits, LiveFiles, RecordError, RecordRequest, Recording,
    StopReason,
};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const SOURCE: &str = include_str!("../../../tests/equivalence/loops_returns.cpp");

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn data(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../engine/tests/data")
        .join(name);
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(fs::File::open(path).unwrap())
        .read_to_end(&mut out)
        .unwrap();
    out
}
/// The finished recording, and its files as a live run hands them over.
fn run() -> (Temp, Recording, Arc<LiveFiles>, u64) {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("app-live-{}-{n}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let (exe, log) = (dir.join("usercode.exe"), dir.join("run.tlog"));
    fs::write(dir.join("usercode.cpp"), SOURCE).unwrap();
    fs::write(&exe, data("loops_returns.exe.gz")).unwrap();
    fs::write(&log, data("loops_returns.tlog.gz")).unwrap();
    let files = Arc::new(LiveFiles {
        exe: fs::read(&exe).unwrap(),
        log: fs::File::open(&log).unwrap(),
    });
    let len = fs::metadata(&log).unwrap().len();
    let rec = Recording {
        dir: dir.clone(),
        exe,
        log,
        compile_error: None,
        end_error: None,
        stages: None,
        limits: Limits::legacy(),
        stopped: None,
    };
    (Temp(dir), rec, files, len)
}
/// Sessions of ever more steps, then the finished one.
fn sessions() -> (Vec<Arc<Session>>, Arc<Session>) {
    let (_dir, rec, files, len) = run();
    let mut live = LiveSession::new(SOURCE.into(), files, Limits::legacy());
    let mut out: Vec<Arc<Session>> = Vec::new();
    for k in 1..=1024 {
        let now = live.advance(len * k / 1024).unwrap();
        if now.rows > out.last().map_or(2, |s| s.rows()) {
            out.push(live.publish().unwrap());
        }
    }
    assert!(out.len() > 2);
    (out, Arc::new(Session::open(&rec).unwrap()))
}
fn request() -> RecordRequest {
    RecordRequest {
        src: SOURCE.into(),
        lang: Lang::Cpp,
        stdin: String::new(),
        limits: Limits::legacy(),
    }
}
/// An app waiting for its run's first step. The worker is not involved: no
/// recorder is needed.
fn app() -> (Context, AppState, Editor) {
    let ctx = Context::default();
    let mut s = AppState::new(&ctx, true);
    s.source = SOURCE.into();
    s.run = RunState::Recording;
    (ctx, s, Editor::default())
}
fn paint(ctx: &Context, s: &mut AppState, e: &mut Editor) -> String {
    s.scene = cpp_tutor_app::scene::SceneRecorder::on();
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1280., 800.))),
        ..Default::default()
    };
    // Whatever Docker says on this machine is not on screen.
    s.env = Some(EnvStatus::Ready);
    let _ = ctx.run(input, |ctx| root::show(ctx, s, e));
    let text = s
        .scene
        .take()
        .into_iter()
        .filter_map(|n| n.text)
        .collect::<Vec<_>>();
    text.join("|")
}

#[test]
fn steps_show_while_recording_and_the_rest_joins_them() {
    let (parts, whole) = sessions();
    let (ctx, mut s, mut ed) = app();
    s.dispatch(RunEvent::Snapshot(parts[0].clone()));
    assert!(s.trace() && s.run.live() && !s.run.busy() && !s.editable());
    assert_eq!((s.player.index, s.player.len), (0, parts[0].rows()));
    let text = paint(&ctx, &mut s, &mut ed);
    assert!(s.rendered, "step 1 is drawn");
    assert!(
        text.contains(&format!("Recording… {} steps", parts[0].rows())),
        "{text}"
    );
    assert!(text.contains("STOP"), "{text}");
    // Analyses need the whole run.
    s.act(Action::ToggleTree);
    paint(&ctx, &mut s, &mut ed);
    assert!(!s.panels.ready && s.panels.work.is_none());
    s.act(Action::ToggleTree);
    // Growing never moves the player.
    s.player.next();
    s.player.toggle_breakpoint(999);
    for p in &parts[1..] {
        s.dispatch(RunEvent::Snapshot(p.clone()));
        assert_eq!((s.player.index, s.player.len), (1, p.rows()));
    }
    // An older one that arrives late changes nothing.
    s.dispatch(RunEvent::Snapshot(parts[0].clone()));
    assert_eq!(s.player.len, parts.last().unwrap().rows());
    assert!(!paint(&ctx, &mut s, &mut ed).contains("never reached"));
    s.panels.open(View::CallTree);
    s.panels.stdout_fraction = Some(0.3);
    s.dispatch(RunEvent::Indexed(Ok(whole.clone())));
    assert!(matches!(s.run, RunState::Ready(_)));
    assert_eq!((s.player.index, s.player.len), (1, whole.rows()));
    // What the user opened or dragged stays, and the analyses start.
    assert_eq!(s.panels.view, View::CallTree);
    assert_eq!(s.panels.stdout_fraction, Some(0.3));
    assert!(s.panels.work.is_some());
    let text = paint(&ctx, &mut s, &mut ed);
    assert!(text.contains("never reached"), "{text}");
    assert!(!text.contains("Recording…"), "{text}");
}

#[test]
fn the_next_breakpoint_can_be_one_not_recorded_yet() {
    let (parts, whole) = sessions();
    let (ctx, mut s, mut ed) = app();
    s.dispatch(RunEvent::Snapshot(parts[0].clone()));
    let seen = parts[0].rows();
    let hit = (seen..whole.rows())
        .find(|&i| (0..seen).all(|j| whole.row(j).line != whole.row(i).line))
        .unwrap();
    s.player.toggle_breakpoint(whole.row(hit).line);
    s.act(Action::NextHit);
    assert_eq!(s.player.index, 0);
    let text = paint(&ctx, &mut s, &mut ed);
    assert!(text.contains("waiting for a breakpoint"), "{text}");
    s.dispatch(RunEvent::Indexed(Ok(whole)));
    assert_eq!(s.player.index, hit);
}

#[test]
fn over_and_out_wait_for_a_call_still_being_recorded() {
    let (parts, whole) = sessions();
    for (action, says) in [(Action::Over, "over"), (Action::Out, "out")] {
        let to = |session: &Session, i| match action {
            Action::Over => session.step_over(i),
            _ => session.step_out(i),
        };
        // A version recorded while a call was running, and a step in it.
        let (cut, from) = (0..parts.len())
            .find_map(|cut| {
                let seen = parts[cut].rows();
                let left = |i: &usize| to(&whole, *i).is_some_and(|to| to >= seen);
                Some((cut, (0..seen - 1).rev().find(left)?))
            })
            .unwrap();
        assert_eq!(to(&parts[cut], from), None, "{says}");
        let (ctx, mut s, mut ed) = app();
        s.dispatch(RunEvent::Snapshot(parts[cut].clone()));
        s.player.goto(from);
        s.act(action);
        assert_eq!(s.player.index, from);
        let text = paint(&ctx, &mut s, &mut ed);
        assert!(text.contains("waiting for the call to return"), "{text}");
        for p in &parts[cut + 1..] {
            s.dispatch(RunEvent::Snapshot(p.clone()));
        }
        s.dispatch(RunEvent::Indexed(Ok(whole.clone())));
        assert_eq!(Some(s.player.index), to(&whole, from), "{says}");
        // And at once when it is all there.
        s.player.goto(from);
        s.act(action);
        assert_eq!(Some(s.player.index), to(&whole, from), "{says}");
    }
}

#[test]
fn the_first_esc_keeps_the_steps_and_the_second_drops_them() {
    let (parts, whole) = sessions();
    let live = RunState::Streaming {
        session: parts[0].clone(),
        stopping: false,
    };
    let (stopping, fx) = reduce(&live, RunEvent::Esc);
    assert!(matches!(
        stopping,
        RunState::Streaming { stopping: true, .. }
    ));
    assert!(matches!(fx.as_slice(), [Effect::StopRecording]), "{fx:?}");
    // Steps recorded before it stopped still join, and it stays stopping.
    let (more, fx) = reduce(&stopping, RunEvent::Snapshot(parts[1].clone()));
    assert!(matches!(more, RunState::Streaming { stopping: true, .. }));
    assert!(matches!(fx.as_slice(), [Effect::Extend]), "{fx:?}");
    let (done, fx) = reduce(&more, RunEvent::Indexed(Ok(whole)));
    assert!(matches!(done, RunState::Ready(_)));
    assert!(matches!(fx.as_slice(), [Effect::FinishLive]), "{fx:?}");
    let (dropped, fx) = reduce(&more, RunEvent::Esc);
    assert!(matches!(dropped, RunState::Cancelled));
    assert!(
        matches!(fx.as_slice(), [Effect::Cancel, Effect::EnterEdit]),
        "{fx:?}"
    );
    // A new run replaces a live one.
    let (_, fx) = reduce(&live, RunEvent::Visualize(request()));
    assert!(
        matches!(fx.as_slice(), [Effect::Cancel, Effect::StartRecord(_)]),
        "{fx:?}"
    );
}

#[test]
fn a_run_that_fails_midway_keeps_what_was_shown() {
    let (parts, _) = sessions();
    let (ctx, mut s, mut ed) = app();
    s.dispatch(RunEvent::Snapshot(parts[1].clone()));
    s.dispatch(RunEvent::Recorded(Err(RecordError::Recorder {
        status: None,
        stderr: "the recorder agent stopped".into(),
    })));
    assert!(matches!(s.run, RunState::Ready(_)));
    assert_eq!(s.player.len, parts[1].rows());
    assert!(!s.player.live());
    let text = paint(&ctx, &mut s, &mut ed);
    assert!(text.contains("the recorder agent stopped"), "{text}");
}

#[test]
fn following_publishes_the_last_rows_without_waiting_for_more() {
    let (_dir, _rec, files, len) = run();
    let feed = Feed::default();
    let got: Mutex<Vec<usize>> = Mutex::default();
    let cancel = CancelToken::new();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            follow(&feed, SOURCE, Limits::legacy(), &cancel, |s| {
                got.lock().unwrap().push(s.rows())
            })
        });
        for k in 1..=64 {
            feed.push(Growth {
                files: files.clone(),
                available: len * k / 64,
                first_seen: Instant::now(),
            });
        }
        // Nothing more is written (the program is asleep, say).
        let expected = {
            let mut l = LiveSession::new(SOURCE.into(), files.clone(), Limits::legacy());
            l.advance(len).unwrap().rows
        };
        let t = Instant::now();
        while got.lock().unwrap().last() != Some(&expected) {
            assert!(t.elapsed() < Duration::from_secs(5), "{:?}", got.lock());
            std::thread::sleep(Duration::from_millis(2));
        }
        feed.close();
    });
    let got = got.into_inner().unwrap();
    assert!(got.windows(2).all(|w| w[0] < w[1]), "{got:?}");
    assert_eq!(cancel.stopping(), None);
}

#[test]
fn following_stops_the_recording_at_the_display_cap() {
    let (_dir, _rec, files, len) = run();
    let feed = Feed::default();
    let cancel = CancelToken::new();
    let limits = Limits {
        display_cap: 5,
        ..Limits::raised()
    };
    feed.push(Growth {
        files,
        available: len,
        first_seen: Instant::now(),
    });
    std::thread::scope(|scope| {
        scope.spawn(|| follow(&feed, SOURCE, limits, &cancel, |s| assert!(s.rows() <= 5)));
        let t = Instant::now();
        while cancel.stopping().is_none() && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(2));
        }
        feed.close();
    });
    assert_eq!(cancel.stopping(), Some(StopReason::DisplayCap));
}

/// A program that prints, sleeps, and prints again.
#[test]
#[ignore = "requires CPP_TUTOR_DOCKER=1 and recorder image"]
fn the_window_shows_a_sleeping_program_and_stop_keeps_its_steps() {
    assert_eq!(std::env::var("CPP_TUTOR_DOCKER").as_deref(), Ok("1"));
    let ctx = Context::default();
    let mut s = AppState::new(&ctx, true);
    let mut ed = Editor::default();
    s.source = format!(
        "#include <cstdio>\n#include <unistd.h>\nint main() {{\n    int x = {};\n    printf(\"%d\\n\", x);\n    fflush(stdout);\n    sleep(30);\n    x++;\n    return 0;\n}}\n",
        std::process::id()
    );
    s.act(Action::Visualize);
    let t = Instant::now();
    let frame = |s: &mut AppState, ed: &mut Editor| {
        std::thread::sleep(Duration::from_millis(5));
        s.poll(&ctx);
        let env = s.env.clone();
        paint(&ctx, s, ed);
        s.env = env;
    };
    // The newest few steps wait for the next one, which decides how they
    // look.
    while !s.trace() || s.player.len < 2 {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "{} {} steps",
            s.run.stage(),
            s.player.len
        );
        frame(&mut s, &mut ed);
    }
    assert!(s.run.live(), "{}", s.run.stage());
    let shown = s.player.len;
    s.act(Action::Last);
    s.act(Action::Stop);
    assert!(s.trace(), "the steps stay");
    let t = Instant::now();
    while s.run.running() {
        assert!(t.elapsed() < Duration::from_secs(10), "{}", s.run.stage());
        frame(&mut s, &mut ed);
    }
    let session = s.run.session().unwrap();
    assert!(session.is_final() && s.player.len > shown);
    assert_eq!(s.player.index + 1, s.player.len);
    assert_eq!(
        session.label(),
        Some("Stopped by you. Trace the steps recorded so far.")
    );
    s.act(Action::Stop);
    assert!(s.editable());
}

#[test]
fn a_breakpoint_hit_thousands_of_times_draws_a_tick_a_pixel_at_most() {
    let (parts, _) = sessions();
    let (ctx, mut s, mut ed) = app();
    s.dispatch(RunEvent::Snapshot(parts[0].clone()));
    let line = parts[0].row(0).line;
    s.player
        .set_trace((0..200_000).map(|i| if i % 2 == 0 { line } else { 0 }));
    s.player.toggle_breakpoint(line);
    assert_eq!(s.player.hits().len(), 100_000);
    s.scene = cpp_tutor_app::scene::SceneRecorder::on();
    let _ = ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1280., 800.))),
            ..Default::default()
        },
        |ctx| root::show(ctx, &mut s, &mut ed),
    );
    let nodes = s.scene.take();
    let ticks: Vec<f32> = nodes
        .iter()
        .filter(|n| n.id.starts_with("vcr.tick["))
        .map(|n| n.rect[0])
        .collect();
    let slider = nodes.iter().find(|n| n.id == "vcr.slider").unwrap().rect[2];
    // No gaps, and no pile of ticks on one pixel.
    assert!(ticks.len() as f32 <= slider + 1., "{}", ticks.len());
    assert!(ticks.windows(2).all(|w| w[1] > w[0] && w[1] - w[0] < 2.));
    assert!(ticks[ticks.len() - 1] - ticks[0] > slider - 15.);
}
