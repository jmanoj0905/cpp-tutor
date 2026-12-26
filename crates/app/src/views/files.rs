//! Finder's native file picker handles overwrite confirmation. No program
//! text is interpolated into AppleScript.
use crate::state::AppState;
use runner::Lang;
use std::{io, path::PathBuf, process::Command};

/// Asks for a file with the system's dialog, which blocks: only
/// [`AppState::show_dialog`] gets here, and never in an automated run. `None`: the user cancelled.
fn choose(args: &[&str]) -> io::Result<Option<PathBuf>> {
    let output = Command::new("/usr/bin/osascript").args(args).output()?;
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

/// Shows the dialog to open a file, then opens what was chosen.
pub fn open(s: &mut AppState) {
    let script = "POSIX path of (choose file with prompt \"Open a C or C++ file\")";
    match choose(&["-e", script]) {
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
    // The name is an argument of the script, not part of it.
    let chosen = choose(&[
        "-e",
        "on run argv",
        "-e",
        "return POSIX path of (choose file name default name (item 1 of argv))",
        "-e",
        "end run",
        &name,
    ]);
    match chosen {
        Ok(Some(path)) => s.save_file(&path),
        Ok(None) => false,
        Err(e) => {
            s.error = Some(e.to_string());
            false
        }
    }
}
