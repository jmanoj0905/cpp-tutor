use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
#[derive(Default, Serialize, Deserialize, Debug, PartialEq, Eq, Clone, Copy)]
pub enum FontSize {
    S,
    #[default]
    M,
    L,
}
impl FontSize {
    pub fn px(self) -> f32 {
        match self {
            Self::S => 11.,
            Self::M => 12.,
            Self::L => 14.,
        }
    }
    /// One step up (S → M → L), staying at L.
    pub fn bigger(self) -> Self {
        match self {
            Self::S => Self::M,
            _ => Self::L,
        }
    }
    /// One step down (L → M → S), staying at S.
    pub fn smaller(self) -> Self {
        match self {
            Self::L => Self::M,
            _ => Self::S,
        }
    }
}
#[derive(Default, Serialize, Deserialize, Debug, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum LineNumbers {
    Relative,
    #[default]
    Absolute,
}
/// The colours: dark unless chosen otherwise, `System` as the system has it.
#[derive(Default, Serialize, Deserialize, Debug, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    #[default]
    Dark,
    Light,
    System,
}
#[derive(Default, Serialize, Deserialize, Debug, PartialEq, Eq, Clone, Copy)]
pub enum RecorderKind {
    #[default]
    Docker,
}
/// The language the editor starts in: the one it was left in.
#[derive(Default, Serialize, Deserialize, Debug, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    C,
    #[default]
    Cpp,
}
impl From<runner::Lang> for Language {
    fn from(l: runner::Lang) -> Self {
        match l {
            runner::Lang::C => Self::C,
            runner::Lang::Cpp => Self::Cpp,
        }
    }
}
impl From<Language> for runner::Lang {
    fn from(l: Language) -> Self {
        match l {
            Language::C => Self::C,
            Language::Cpp => Self::Cpp,
        }
    }
}
/// The smallest window, which a remembered size is held to.
pub const MIN_WINDOW: [f32; 2] = [740., 480.];
/// Room for the taskbar of Windows.
const TASKBAR: f32 = 48.;

/// Whether a window has no room on a screen this large beside the taskbar.
pub fn overflows(window: eframe::egui::Rect, screen: eframe::egui::Vec2) -> bool {
    window.width() > screen.x || window.height() > screen.y - TASKBAR
}
/// How many files the start screen offers to open again.
const RECENT_FILES: usize = 6;
#[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub font_size: FontSize,
    pub line_numbers: LineNumbers,
    pub theme: ThemeChoice,
    /// The code's share of the window's width.
    pub split: f32,
    /// The output's share of the right column, once dragged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_split: Option<f32>,
    /// The stack's share of the memory view, once dragged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heap_split: Option<f32>,
    /// The window's size when it was last closed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<[f32; 2]>,
    pub language: Language,
    pub recorder: RecorderKind,
    /// The palette commands used last.
    pub recent: Vec<String>,
    /// The files opened or saved last, newest first.
    pub recent_files: Vec<PathBuf>,
    /// Record the editor's contents in the background after a pause in
    /// typing, so Visualize usually finds the run already cached.
    pub record_ahead: bool,
    /// The pause, in ms, after the last edit before recording ahead.
    pub record_ahead_delay_ms: u32,
    /// Show which elements the running function's variables point at.
    pub index_marks: bool,
    /// Say in each frame that it holds variables the compiler made.
    pub show_internals: bool,
    /// How many instructions to record and how many steps to show at most,
    /// when set by hand in the settings file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_steps: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_cap: Option<u32>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            font_size: FontSize::M,
            line_numbers: LineNumbers::default(),
            theme: ThemeChoice::default(),
            split: 0.5,
            output_split: None,
            heap_split: None,
            window: None,
            language: Language::default(),
            recorder: RecorderKind::Docker,
            recent: vec![],
            recent_files: vec![],
            record_ahead: true,
            index_marks: true,
            show_internals: false,
            record_ahead_delay_ms: 400,
            max_steps: None,
            display_cap: None,
        }
    }
}
pub fn split(n: f32) -> f32 {
    if n.is_finite() {
        n.clamp(0.2, 0.8)
    } else {
        0.5
    }
}
impl Settings {
    pub fn path() -> Option<PathBuf> {
        Some(runner::config_dir()?.join("settings.json"))
    }
    /// What the file says, setting by setting: one it cannot read keeps its
    /// default and costs none of the others.
    pub fn load(path: &Path) -> Self {
        let mut s = Self::default();
        let bytes = fs::read(path).ok();
        let file = bytes.as_ref().and_then(|b| serde_json::from_slice(b).ok());
        if bytes.is_some_and(|b| !b.is_empty())
            && !matches!(file, Some(serde_json::Value::Object(_)))
        {
            // The next change writes the file anew: keep what a person may
            // have put there.
            let _ = fs::copy(path, path.with_extension("json.bak"));
        }
        if let Some(serde_json::Value::Object(file)) = file {
            let mut good = serde_json::Map::new();
            for (key, value) in file {
                good.insert(key.clone(), value);
                match serde_json::from_value(good.clone().into()) {
                    Ok(with) => s = with,
                    Err(_) => {
                        good.remove(&key);
                    }
                }
            }
        }
        s.split = split(s.split);
        let within =
            |f: Option<f32>, min, max| f.filter(|f| f.is_finite()).map(|f| f.clamp(min, max));
        s.output_split = within(s.output_split, 0.08, 0.6);
        s.heap_split = within(s.heap_split, 0.2, 0.8);
        s.window = s
            .window
            .filter(|w| w.iter().all(|n| n.is_finite() && *n < 20_000.))
            .map(|w| [w[0].max(MIN_WINDOW[0]), w[1].max(MIN_WINDOW[1])]);
        s.recent.truncate(5);
        s.recent_files.truncate(RECENT_FILES);
        s
    }
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(tmp, path)
    }
    /// How long after the last edit to record ahead; `None` when off.
    pub fn speculation_delay(&self) -> Option<std::time::Duration> {
        self.record_ahead
            .then(|| std::time::Duration::from_millis(self.record_ahead_delay_ms.into()))
    }
    /// What a run may do: the defaults, or the file's numbers held within
    /// what the recorder accepts.
    pub fn limits(&self) -> runner::Limits {
        let (d, max) = (runner::Limits::default(), runner::Limits::raised());
        runner::Limits {
            max_steps: self
                .max_steps
                .unwrap_or(d.max_steps)
                .clamp(1, max.max_steps),
            display_cap: self
                .display_cap
                .unwrap_or(d.display_cap)
                .clamp(1, max.display_cap),
            ..d
        }
    }
    /// Puts a file first among the recent ones.
    pub fn remember_file(&mut self, path: &Path) {
        self.recent_files.retain(|p| p != path);
        self.recent_files.insert(0, path.to_owned());
        self.recent_files.truncate(RECENT_FILES);
    }
    pub fn remember(&mut self, id: &str) {
        self.recent.retain(|x| x != id);
        self.recent.insert(0, id.to_owned());
        self.recent.truncate(5);
    }
}
