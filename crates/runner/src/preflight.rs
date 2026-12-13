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
    ImageMissing { tag: String },
}

impl EnvStatus {
    pub fn message(&self) -> &'static str {
        match self {
            Self::Ready => "Docker is ready.",
            Self::DockerMissing => "Docker is not installed or is not on PATH.",
            Self::DaemonDown => "Docker is installed, but its daemon is not running.",
            Self::ImageMissing { .. } => "The cpp-tutor recorder image is not built.",
        }
    }
    pub fn action(&self) -> Option<&'static str> {
        match self {
            Self::Ready => None,
            Self::DockerMissing => Some("Install and start Docker or OrbStack."),
            Self::DaemonDown => Some("Start Docker or OrbStack, then retry."),
            Self::ImageMissing { .. } => {
                Some("Run scripts/run-app.sh to build the recorder image.")
            }
        }
    }
}

fn docker() -> std::ffi::OsString {
    std::env::var_os("RUNNER_DOCKER_BIN").unwrap_or_else(|| "docker".into())
}
fn output(args: &[&str]) -> Option<(i32, String)> {
    let mut child = Command::new(docker())
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        if let Some(status) = child.try_wait().ok()? {
            let mut bytes = Vec::new();
            if let Some(mut out) = child.stdout.take() {
                use std::io::Read;
                let _ = out.read_to_end(&mut bytes);
            }
            return Some((
                status.code().unwrap_or(1),
                String::from_utf8_lossy(&bytes).trim().into(),
            ));
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

pub fn preflight() -> EnvStatus {
    if !matches!(
        output(&["info", "--format", "{{.ServerVersion}}"]),
        Some((0, _))
    ) {
        return if matches!(output(&["--version"]), Some((0, _))) {
            EnvStatus::DaemonDown
        } else {
            EnvStatus::DockerMissing
        };
    }
    match output(&["image", "inspect", "-f", "{{.Id}}", super::IMAGE]) {
        Some((0, _)) => EnvStatus::Ready,
        _ => EnvStatus::ImageMissing {
            tag: super::IMAGE.into(),
        },
    }
}
