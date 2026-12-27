//! Ends a container when this process ends, however that happens.

use std::io::Write;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};

/// A shell that waits on a pipe only this process holds. The pipe closes
/// when the process dies, a `SIGKILL` included, and the shell then removes
/// the container. Dropping the guard sends it home first.
pub(crate) struct Guard(Option<Child>);

impl Guard {
    pub fn of(container: &str) -> Self {
        let script = "read done && exit; exec docker rm -f \"$0\"";
        let child = Command::new("/bin/sh")
            .args(["-c", script, container])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // Ctrl-C in a terminal goes to the whole group.
            .process_group(0)
            .spawn();
        // Without one a run is no worse off than before.
        Guard(child.ok())
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            if let Some(mut pipe) = child.stdin.take() {
                let _ = pipe.write_all(b"done\n");
            }
            let _ = child.wait();
        }
    }
}
