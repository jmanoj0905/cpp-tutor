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
    pub fn action(&self) -> Option<&'static str> {
        match self {
            Self::Ready => None,
            Self::DockerMissing => Some("Install and start Docker or OrbStack."),
            Self::DaemonDown => Some("Start Docker or OrbStack, then retry."),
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
    bounded_output(Command::new("docker").args(args), Duration::from_secs(8))
}

fn succeeds(args: &[&str]) -> bool {
    bounded_output(Command::new(docker()).args(args), Duration::from_secs(8))
        .is_ok_and(|out| out.status.success())
}

pub fn preflight() -> EnvStatus {
    if !succeeds(&["info", "--format", "{{.ServerVersion}}"]) {
        return if succeeds(&["--version"]) {
            EnvStatus::DaemonDown
        } else {
            EnvStatus::DockerMissing
        };
    }
    if succeeds(&["image", "inspect", "-f", "{{.Id}}", super::IMAGE]) {
        EnvStatus::Ready
    } else {
        EnvStatus::ImageMissing {
            tag: super::IMAGE.into(),
        }
    }
}

#[cfg(test)]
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
