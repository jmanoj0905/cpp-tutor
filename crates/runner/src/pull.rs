//! Downloading the published recorder image: the first run of a released app.
use super::{platform::command, preflight::docker, CancelToken};
use std::{
    collections::HashSet,
    io::{BufRead, BufReader, Read},
    process::Stdio,
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::Duration,
};

/// Whether `image` names a registry. A local development tag does not.
pub fn can_pull(image: &str) -> bool {
    image.contains('/')
}

/// Runs `docker pull`, reporting (finished, known) layers whenever either
/// changes. The error is Docker's own last line.
pub fn pull(
    image: &str,
    cancel: &CancelToken,
    progress: &dyn Fn(usize, usize),
) -> Result<(), String> {
    let mut child = command(docker())
        .args(["pull", image])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let (out, mut err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let (tx, lines) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let errors = thread::spawn(move || {
        let mut text = String::new();
        let _ = err.read_to_string(&mut text);
        text
    });
    let (mut known, mut finished) = (HashSet::new(), HashSet::new());
    let mut last = (0, 0);
    loop {
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err("The download was cancelled.".into());
        }
        let line = match lines.recv_timeout(Duration::from_millis(50)) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let Some((layer, state)) = line.split_once(": ") else {
            continue;
        };
        match state {
            "Pulling fs layer" => {
                known.insert(layer.to_owned());
            }
            "Pull complete" | "Already exists" => {
                known.insert(layer.to_owned());
                finished.insert(layer.to_owned());
            }
            _ => continue,
        }
        let now = (finished.len(), known.len());
        if now != last {
            last = now;
            progress(now.0, now.1)
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if status.success() {
        return Ok(());
    }
    let text = errors.join().unwrap_or_default();
    Err(text
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("docker pull failed")
        .trim()
        .to_owned())
}
