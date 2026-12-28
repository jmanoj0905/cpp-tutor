//! `--drive <dir>`: the app used from outside by its picture alone, for the
//! student test (`scripts/student.py`). One command at a time, a line in
//! `<dir>/do`; when the app has done it and settled, the window's picture is
//! in `<dir>/screen.png` (a pixel to a point) and `<dir>/did` says `ok` or
//! what was wrong. The user's own mouse and keyboard do not reach the window.
use crate::shot::chord;
use cpp_tutor_app::state::AppState;
use eframe::egui::*;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Frames without a change of its own before the picture is taken.
const SETTLE: u8 = 8;

pub struct Drive {
    dir: PathBuf,
    /// Since when a command is being done, and how long at least.
    busy: Option<(Instant, Duration)>,
    frames: u8,
    asked: bool,
    inject: VecDeque<Vec<Event>>,
}
fn button(pos: Pos2, pressed: bool) -> Vec<Event> {
    vec![Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }]
}
impl Drive {
    pub fn new(dir: &str) -> Self {
        std::fs::create_dir_all(dir).expect("--drive <dir>");
        Self {
            dir: dir.into(),
            // The first picture is of the app as it opens.
            busy: Some((Instant::now(), Duration::from_millis(500))),
            frames: 0,
            asked: false,
            inject: VecDeque::new(),
        }
    }
    pub fn input(&mut self) -> Option<Vec<Event>> {
        self.inject.pop_front()
    }
    fn answer(&mut self, text: &str) {
        self.busy = None;
        let part = self.dir.join("did.part");
        let _ = std::fs::write(&part, text);
        let _ = std::fs::rename(part, self.dir.join("did"));
    }
    /// Queues what a command does; how long to look at it at least.
    fn start(&mut self, s: &mut AppState, line: &str) -> Result<Duration, String> {
        let (what, rest) = line.split_once(' ').unwrap_or((line, ""));
        let n: Vec<f32> = rest.split(' ').filter_map(|n| n.parse().ok()).collect();
        let short = Ok(Duration::from_millis(120));
        // A tooltip comes a moment after the pointer.
        let long = Ok(Duration::from_millis(900));
        match (what, n.as_slice()) {
            ("look", _) => short,
            ("open", _) => {
                s.open_file(Path::new(rest));
                Ok(Duration::from_millis(600))
            }
            ("hover", &[x, y]) => {
                self.inject.push_back(vec![Event::PointerMoved(pos2(x, y))]);
                long
            }
            ("click" | "double", &[x, y]) => {
                let at = pos2(x, y);
                self.inject.push_back(vec![Event::PointerMoved(at)]);
                for _ in 0..if what == "double" { 2 } else { 1 } {
                    self.inject.push_back(button(at, true));
                    self.inject.push_back(button(at, false));
                }
                Ok(Duration::from_millis(400))
            }
            ("drag", &[x, y, to_x, to_y]) => {
                let (from, to) = (pos2(x, y), pos2(to_x, to_y));
                self.inject.push_back(vec![Event::PointerMoved(from)]);
                self.inject.push_back(button(from, true));
                for i in 1..=8 {
                    let at = from + (to - from) * (i as f32 / 8.);
                    self.inject.push_back(vec![Event::PointerMoved(at)]);
                }
                self.inject.push_back(button(to, false));
                short
            }
            ("scroll", &[x, y, dx, dy]) => {
                self.inject.push_back(vec![Event::PointerMoved(pos2(x, y))]);
                self.inject.push_back(vec![Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    // Down the page, as the student says it.
                    delta: -vec2(dx, dy),
                    modifiers: Modifiers::NONE,
                }]);
                Ok(Duration::from_millis(400))
            }
            ("key", _) => {
                let (key, modifiers) = chord(rest)?;
                for pressed in [true, false] {
                    self.inject.push_back(vec![Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers,
                    }]);
                }
                short
            }
            ("type", _) => {
                self.inject.push_back(vec![Event::Text(rest.to_owned())]);
                short
            }
            _ => Err(format!("cannot do: {line}")),
        }
    }
    /// After each frame: takes the next command, or a picture once the last
    /// one is done.
    pub fn after(&mut self, ctx: &Context, s: &mut AppState) {
        let Some((since, least)) = self.busy else {
            let file = self.dir.join("do");
            if let Ok(line) = std::fs::read_to_string(&file) {
                let _ = std::fs::remove_file(&file);
                let line = line.trim_end_matches('\n');
                if line == "quit" {
                    self.answer("ok");
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                    return;
                }
                (self.frames, self.asked) = (0, false);
                match self.start(s, line) {
                    Ok(least) => self.busy = Some((Instant::now(), least)),
                    Err(e) => self.answer(&e),
                }
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(Duration::from_millis(30));
            }
            return;
        };
        ctx.request_repaint();
        let shot = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = shot.filter(|_| self.asked) {
            let answer = self.save(ctx, &img).err().unwrap_or_else(|| "ok".into());
            return self.answer(&answer);
        }
        let working = s.run.busy() || s.trace() && !s.panels.ready || !s.rendered;
        let waited = since.elapsed() < Duration::from_secs(60);
        if !self.inject.is_empty() || since.elapsed() < least || working && waited {
            self.frames = 0;
            return;
        }
        self.frames = self.frames.saturating_add(1);
        if self.frames == SETTLE {
            self.asked = true;
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
        }
    }
    fn save(&self, ctx: &Context, img: &ColorImage) -> Result<(), String> {
        let bytes = img.pixels.iter().flat_map(|c| c.to_array()).collect();
        let [w, h] = img.size.map(|n| n as u32);
        let full = image::RgbaImage::from_raw(w, h, bytes).ok_or("no picture")?;
        let size = ctx.content_rect().size();
        let small = image::imageops::resize(
            &full,
            size.x.round() as u32,
            size.y.round() as u32,
            image::imageops::FilterType::Lanczos3,
        );
        let keep = |picture: &image::RgbaImage, name: &str| {
            picture.save(self.dir.join(name)).map_err(|e| e.to_string())
        };
        // The sharp one is for looking closer.
        keep(&full, "sharp.png")?;
        keep(&small, "screen.png")
    }
}
