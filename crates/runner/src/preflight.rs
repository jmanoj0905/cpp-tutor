use super::platform::{command, Os};
use std::{
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvStatus {
    Ready,
    DockerMissing,
    DaemonDown,
    /// The daemon runs, but this user may not talk to it (Linux).
    NotAllowed,
    /// Docker Desktop is set to run Windows containers.
    WindowsContainers,
    ImageMissing {
        tag: String,
    },
    /// The published image is being pulled: layers finished, layers known.
    Downloading {
        done: usize,
        total: usize,
    },
    DownloadFailed(String),
}

impl EnvStatus {
    pub fn message(&self) -> String {
        let text = match self {
            Self::Ready => "Docker is ready.",
            Self::DockerMissing => "Docker is not installed or is not on PATH.",
            Self::DaemonDown => "Docker is installed, but its daemon is not running.",
            Self::NotAllowed => "Docker is running, but your user may not use it.",
            Self::WindowsContainers => "Docker is set to run Windows containers.",
            Self::ImageMissing { .. } => "The cpp-tutor recorder image is not built.",
            Self::Downloading { done, total } => {
                return format!(
                    "Downloading the C++ recorder, once ({done} of {} parts).",
                    (*total).max(1)
                )
            }
            Self::DownloadFailed(why) => {
                return format!("The C++ recorder could not be downloaded: {why}")
            }
        };
        text.into()
    }
    /// Where to get Docker, when there is none.
    pub fn get_docker(&self) -> Option<&'static str> {
        (*self == Self::DockerMissing).then_some(match Os::HERE {
            Os::Windows => "https://docs.docker.com/desktop/setup/install/windows-install/",
            Os::Mac => "https://docs.docker.com/desktop/setup/install/mac-install/",
            Os::Linux => "https://docs.docker.com/engine/install/",
        })
    }
    pub fn action(&self) -> Option<&'static str> {
        match self {
            Self::Ready => None,
            Self::DockerMissing => Some(match Os::HERE {
                Os::Mac => "Install and start Docker or OrbStack.",
                Os::Windows => "Install and start Docker Desktop, then retry.",
                Os::Linux => "Install and start Docker, then retry.",
            }),
            Self::DaemonDown => Some(match Os::HERE {
                Os::Mac => "Start Docker or OrbStack, then retry.",
                Os::Windows => "Start Docker Desktop, then retry.",
                Os::Linux => "Start Docker, then retry.",
            }),
            Self::NotAllowed => Some(match Os::HERE {
                Os::Windows => "Add your user to the docker-users group, then sign in again.",
                _ => "Run: sudo usermod -aG docker $USER. Then restart the computer.",
            }),
            Self::WindowsContainers => Some(
                "Right-click Docker in the taskbar, pick Switch to Linux containers, then retry.",
            ),
            Self::ImageMissing { .. } => {
                Some("Run scripts/run-app.sh to build the recorder image.")
            }
            Self::Downloading { .. } => Some("You can write code meanwhile."),
            Self::DownloadFailed(_) => None,
        }
    }
}

pub(crate) fn docker() -> std::ffi::OsString {
    std::env::var_os("RUNNER_DOCKER_BIN").unwrap_or_else(|| "docker".into())
}
/// Short Docker control commands only, with small, finite output. Long
/// recordings have a separate watchdog, stdin feeder and log byte limit.
fn bounded_output(cmd: &mut Command, timeout: Duration) -> std::io::Result<std::process::Output> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let deadline = Instant::now() + timeout;
    loop {
        if child.try_wait()?.is_some() {
            return child.wait_with_output();
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "Docker did not respond in time",
            ));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

pub(crate) fn control(args: &[&str]) -> std::io::Result<std::process::Output> {
    control_within(args, Duration::from_secs(8))
}
/// [`control`] for a command that takes longer, such as a cold start.
pub(crate) fn control_within(
    args: &[&str],
    timeout: Duration,
) -> std::io::Result<std::process::Output> {
    bounded_output(command("docker").args(args), timeout)
}

fn ask(args: &[&str]) -> std::io::Result<std::process::Output> {
    bounded_output(command(docker()).args(args), Duration::from_secs(8))
}
fn succeeds(args: &[&str]) -> bool {
    ask(args).is_ok_and(|out| out.status.success())
}

pub fn preflight() -> EnvStatus {
    let info = ask(&["info", "--format", "{{.ServerVersion}}"]);
    if !info.as_ref().is_ok_and(|out| out.status.success()) {
        let why = info.map(|out| out.stderr).unwrap_or_default();
        return if String::from_utf8_lossy(&why).contains("permission denied") {
            EnvStatus::NotAllowed
        } else if succeeds(&["--version"]) {
            EnvStatus::DaemonDown
        } else {
            EnvStatus::DockerMissing
        };
    }
    if cfg!(windows)
        && ask(&["info", "--format", "{{.OSType}}"])
            .is_ok_and(|out| out.stdout.starts_with(b"windows"))
    {
        return EnvStatus::WindowsContainers;
    }
    if succeeds(&["image", "inspect", "-f", "{{.Id}}", super::IMAGE]) {
        EnvStatus::Ready
    } else {
        EnvStatus::ImageMissing {
            tag: super::IMAGE.into(),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn stalled_control_process_is_killed_and_reaped() {
        let mut command = Command::new("sleep");
        command.arg("10");
        let start = Instant::now();
        let err = bounded_output(&mut command, Duration::from_millis(100)).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}
