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
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            font_size: FontSize::M,
            line_numbers: LineNumbers::Relative,
            split: 0.5,
            recorder: RecorderKind::Docker,
            recent: vec![],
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
    pub fn remember(&mut self, id: &str) {
        self.recent.retain(|x| x != id);
        self.recent.insert(0, id.to_owned());
        self.recent.truncate(5);
    }
}
