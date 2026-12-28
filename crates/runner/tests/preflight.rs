// The stand-in for Docker is a shell script.
#![cfg(unix)]
use runner::{can_pull, preflight, pull, CancelToken, EnvStatus};
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, sync::Mutex};

static ENV_LOCK: Mutex<()> = Mutex::new(());

struct FakeDocker {
    dir: PathBuf,
}
impl FakeDocker {
    fn new(script: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "runner-docker-test-{}-{}",
            std::process::id(),
            std::thread::current().name().unwrap_or("test")
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("docker");
        fs::write(&bin, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
        Self { dir }
    }
    fn set(&self) {
        std::env::set_var("RUNNER_DOCKER_BIN", self.dir.join("docker"));
    }
}
impl Drop for FakeDocker {
    fn drop(&mut self) {
        std::env::remove_var("RUNNER_DOCKER_BIN");
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn preflight_reports_docker_missing() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("RUNNER_DOCKER_BIN", "/definitely/missing/docker");
    assert_eq!(preflight(), EnvStatus::DockerMissing);
    std::env::remove_var("RUNNER_DOCKER_BIN");
}

#[test]
fn preflight_reports_daemon_down() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fake = FakeDocker::new("if [ \"$1\" = --version ]; then exit 0; fi\nexit 1");
    fake.set();
    assert_eq!(preflight(), EnvStatus::DaemonDown);
}

#[test]
fn preflight_reports_a_user_docker_does_not_let_in() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fake = FakeDocker::new(
        "[ \"$1\" = --version ] && exit 0
echo 'permission denied while trying to connect to the Docker daemon socket' >&2; exit 1",
    );
    fake.set();
    assert_eq!(preflight(), EnvStatus::NotAllowed);
}

#[test]
fn preflight_reports_image_missing() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fake = FakeDocker::new("case \"$*\" in 'info --format {{.ServerVersion}}') echo 25;; 'image inspect -f {{.Id}} cpp-tutor-recorder:dev') exit 1;; esac");
    fake.set();
    assert_eq!(
        preflight(),
        EnvStatus::ImageMissing {
            tag: "cpp-tutor-recorder:dev".into()
        }
    );
}

#[test]
fn preflight_ready() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fake = FakeDocker::new("case \"$*\" in 'info --format {{.ServerVersion}}') echo 25;; 'image inspect -f {{.Id}} cpp-tutor-recorder:dev') echo sha256:test;; esac");
    fake.set();
    assert_eq!(preflight(), EnvStatus::Ready);
}

const RELEASED: &str = "ghcr.io/someone/recorder@sha256:0123";

/// What `docker pull` prints when its output is not a terminal.
const PULL: &str = "echo 'Pulling from someone/recorder'
for l in a b c; do echo \"$l: Pulling fs layer\"; done
for l in a b c; do echo \"$l: Download complete\"; echo \"$l: Pull complete\"; done";

#[test]
fn pull_reports_the_layers_as_they_finish() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fake = FakeDocker::new(&format!("[ \"$*\" = 'pull {RELEASED}' ] || exit 9\n{PULL}"));
    fake.set();
    let seen = Mutex::new(Vec::new());
    pull(RELEASED, &CancelToken::new(), &|done, total| {
        seen.lock().unwrap().push((done, total))
    })
    .unwrap();
    let seen = seen.into_inner().unwrap();
    assert_eq!(seen.last(), Some(&(3, 3)), "{seen:?}");
    assert!(seen.windows(2).all(|w| w[0] != w[1] && w[0].0 <= w[1].0));
}

#[test]
fn a_failed_pull_says_why() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fake = FakeDocker::new("echo 'dial tcp: no such host' >&2; exit 1");
    fake.set();
    let err = pull(RELEASED, &CancelToken::new(), &|_, _| {}).unwrap_err();
    assert_eq!(err, "dial tcp: no such host");
}

#[test]
fn quitting_stops_a_pull_at_once() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fake = FakeDocker::new("echo 'a: Pulling fs layer'; exec sleep 30");
    fake.set();
    let cancel = CancelToken::new();
    let start = std::time::Instant::now();
    pull(RELEASED, &cancel, &|_, _| cancel.cancel()).unwrap_err();
    assert!(start.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
fn only_a_published_image_can_be_pulled() {
    assert!(can_pull(RELEASED));
    assert!(!can_pull("cpp-tutor-recorder:dev"));
}
