//! Finder's native file picker handles overwrite confirmation. No path or
//! program text is interpolated into AppleScript.
use crate::{run::RunState, state::AppState};
use runner::Lang;
use std::{fs, io, path::PathBuf, process::Command};
pub fn choose(s: &mut AppState, save: bool) {
    let script = match (save, s.lang) {
        (false, _) => "POSIX path of (choose file with prompt \"Open a C or C++ file\")",
        (true, Lang::C) => "POSIX path of (choose file name default name \"main.c\")",
        (true, Lang::Cpp) => "POSIX path of (choose file name default name \"main.cpp\")",
    };
    let result = (|| -> io::Result<()> {
        let output = Command::new("/usr/bin/osascript")
            .args(["-e", script])
            .output()?;
        if !output.status.success() {
            let message = String::from_utf8_lossy(&output.stderr);
            if message.contains("-128") {
                return Ok(());
            }
            return Err(io::Error::other(message));
        }
        let path = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim_end_matches('\n'));
        if save {
            fs::write(&path, &s.source)?
        } else {
            s.source = fs::read_to_string(&path)?;
            s.player.clear();
            s.lang = Lang::from_path(&path);
            s.run = RunState::Idle;
            s.edited();
        }
        s.path = Some(path);
        s.focus = true;
        Ok(())
    })();
    s.error = result.err().map(|e| e.to_string());
}
