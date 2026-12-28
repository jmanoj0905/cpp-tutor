//! The system's own file dialogs, which handle overwrite confirmation.
use crate::state::AppState;
use runner::Lang;
use std::{io, path::PathBuf};

/// Asks for a file with the system's dialog, which blocks: only
/// [`AppState::show_dialog`] gets here, and never in an automated run.
/// `None`: the user cancelled.
#[cfg(target_os = "macos")]
mod system {
    use super::*;

    /// Runs AppleScript. No program text is interpolated into it.
    fn run(args: &[&str]) -> io::Result<Option<PathBuf>> {
        let output = std::process::Command::new("/usr/bin/osascript")
            .args(args)
            .output()?;
        if !output.status.success() {
            let message = String::from_utf8_lossy(&output.stderr);
            if message.contains("-128") {
                return Ok(None);
            }
            return Err(io::Error::other(message));
        }
        let path = String::from_utf8_lossy(&output.stdout);
        Ok(Some(PathBuf::from(path.trim_end_matches('\n'))))
    }
    pub fn open(_: &AppState) -> io::Result<Option<PathBuf>> {
        let script = "POSIX path of (choose file with prompt \"Open a C or C++ file\")";
        run(&["-e", script])
    }
    pub fn save(_: &AppState, name: &str) -> io::Result<Option<PathBuf>> {
        // The name is an argument of the script, not part of it.
        run(&[
            "-e",
            "on run argv",
            "-e",
            "return POSIX path of (choose file name default name (item 1 of argv))",
            "-e",
            "end run",
            name,
        ])
    }
}
#[cfg(not(target_os = "macos"))]
mod system {
    use super::*;
    use rfd::FileDialog;

    /// Starts in the folder of the open file.
    fn dialog(s: &AppState, title: &str) -> FileDialog {
        let dialog = FileDialog::new()
            .set_title(title)
            .add_filter("C and C++", &["cpp", "cc", "cxx", "c", "hpp", "h"])
            .add_filter("All files", &["*"]);
        match s.path.as_ref().and_then(|p| p.parent()) {
            Some(folder) => dialog.set_directory(folder),
            None => dialog,
        }
    }
    pub fn open(s: &AppState) -> io::Result<Option<PathBuf>> {
        Ok(dialog(s, "Open a C or C++ file").pick_file())
    }
    pub fn save(s: &AppState, name: &str) -> io::Result<Option<PathBuf>> {
        Ok(dialog(s, "Save the program")
            .set_file_name(name)
            .save_file())
    }
}

/// Shows the dialog to open a file, then opens what was chosen.
pub fn open(s: &mut AppState) {
    match system::open(s) {
        Ok(Some(path)) => s.open_file(&path),
        Ok(None) => {}
        Err(e) => s.error = Some(e.to_string()),
    }
}

/// Shows the dialog to save, then saves there. False when nothing was saved.
pub fn save(s: &mut AppState) -> bool {
    let name = s.path.as_ref().and_then(|p| p.file_name());
    let name = match (name, s.suggested, s.lang) {
        (Some(name), ..) => name.to_string_lossy().into_owned(),
        (_, Some(name), _) => name.to_owned(),
        (_, _, Lang::C) => "main.c".to_owned(),
        (_, _, Lang::Cpp) => "main.cpp".to_owned(),
    };
    match system::save(s, &name) {
        Ok(Some(path)) => s.save_file(&path),
        Ok(None) => false,
        Err(e) => {
            s.error = Some(e.to_string());
            false
        }
    }
}
