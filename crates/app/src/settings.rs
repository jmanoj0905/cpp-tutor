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
    #[default]
    Relative,
    Absolute,
}
#[derive(Default, Serialize, Deserialize, Debug, PartialEq, Eq, Clone, Copy)]
pub enum RecorderKind {
    #[default]
    Docker,
}
#[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub font_size: FontSize,
    pub line_numbers: LineNumbers,
    pub split: f32,
    pub recorder: RecorderKind,
    pub recent: Vec<String>,
    /// Record the editor's contents in the background after a pause in
    /// typing, so Visualize usually finds the run already cached.
    pub record_ahead: bool,
    /// The pause, in ms, after the last edit before recording ahead.
    pub record_ahead_delay_ms: u32,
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
            line_numbers: LineNumbers::Relative,
            split: 0.5,
            recorder: RecorderKind::Docker,
            recent: vec![],
            record_ahead: true,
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
        Some(
            PathBuf::from(std::env::var_os("HOME")?)
                .join("Library/Application Support/cpp-tutor/settings.json"),
        )
    }
    pub fn load(path: &Path) -> Self {
        let mut s: Self = fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        s.split = split(s.split);
        s.recent.truncate(5);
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
    pub fn remember(&mut self, id: &str) {
        self.recent.retain(|x| x != id);
        self.recent.insert(0, id.to_owned());
        self.recent.truncate(5);
    }
}
