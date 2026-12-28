//! Ends a container when this process ends, however that happens.

use std::io::Write;
use std::process::{Child, Command, Stdio};

/// A shell that waits on a pipe only this process holds. The pipe closes
/// when the process dies, killed or crashed included, and the shell then
/// removes the container. Dropping the guard sends it home first.
pub(crate) struct Guard(Option<Child>);

#[cfg(unix)]
fn shell(container: &str) -> Command {
    use std::os::unix::process::CommandExt;
    let script = "read done && exit; exec docker rm -f \"$0\"";
    let mut shell = Command::new("/bin/sh");
    shell.args(["-c", script, container]);
    // Ctrl-C in a terminal goes to the whole group.
    shell.process_group(0);
    shell
}

#[cfg(windows)]
fn shell(container: &str) -> Command {
    use std::os::windows::process::CommandExt;
    // `set /p` fails when the pipe closes with nothing read. The name is one
    // of ours, so nothing in it needs quoting.
    let mut shell = Command::new("cmd.exe");
    shell.raw_arg(format!(
        "/d /c \"set /p done= || docker rm -f {container}\""
    ));
    // A Ctrl-C in a terminal goes to the whole group, which this leaves.
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0200;
    shell.creation_flags(super::platform::CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    shell
}

impl Guard {
    pub fn of(container: &str) -> Self {
        let child = shell(container)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        // Without one a run is no worse off than before.
        Guard(child.ok())
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            if let Some(mut pipe) = child.stdin.take() {
                let _ = pipe.write_all(b"done\r\n");
            }
            let _ = child.wait();
        }
    }
}
