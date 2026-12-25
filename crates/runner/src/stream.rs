//! The growing log of an unfinished run.
//!
//! The guest writes `/work/run.tlog`, a file it could still truncate or
//! replace. The host copies its bytes into the run's private directory as
//! they appear and tells the caller how long that copy is. The copy is
//! append-only and becomes the finished recording's log, so whoever mapped
//! or opened it keeps a valid file.

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

/// A run that finishes sooner is delivered whole; a longer one goes live.
pub const LIVE_AFTER: Duration = Duration::from_millis(300);

/// The host's private files of a live run. Both stay readable after the
/// run directory is renamed or evicted.
#[derive(Debug)]
pub struct LiveFiles {
    pub exe: Vec<u8>,
    /// Append-only; [`Growth::available`] bytes of it are complete.
    pub log: File,
}

/// The log's private copy has grown. Lengths only ever increase; a
/// receiver may skip any but the last.
#[derive(Debug, Clone)]
pub struct Growth {
    pub files: Arc<LiveFiles>,
    pub available: u64,
    /// When the host first saw bytes of this log beyond its header.
    pub first_seen: Instant,
}

/// Copies a growing guest file to an append-only private one.
pub(crate) struct Pump {
    from: File,
    to: File,
    copied: u64,
    first_seen: Instant,
    files: Arc<LiveFiles>,
}

/// Whether `path` is a plain file: a guest could have left a link there.
pub(crate) fn plain_len(path: &Path) -> Option<u64> {
    fs::symlink_metadata(path)
        .ok()
        .filter(|m| m.file_type().is_file())
        .map(|m| m.len())
}

/// Opens a plain file, never through a link.
fn open_plain(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    const O_NOFOLLOW: i32 = if cfg!(target_os = "macos") {
        0x100
    } else if cfg!(target_arch = "aarch64") {
        0x8000
    } else {
        0x20000
    };
    let f = File::options()
        .read(true)
        .custom_flags(O_NOFOLLOW)
        .open(path)?;
    if f.metadata()?.is_file() {
        Ok(f)
    } else {
        Err(io::ErrorKind::InvalidInput.into())
    }
}

impl Pump {
    /// Starts copying `scratch`'s log to `target`, with its executable.
    pub fn start(scratch: &Path, target: &Path, first_seen: Instant) -> io::Result<Pump> {
        let from = open_plain(&scratch.join("run.tlog"))?;
        let mut exe = Vec::new();
        open_plain(&scratch.join("usercode.exe"))?.read_to_end(&mut exe)?;
        let to_path = target.join("run.tlog");
        let to = File::create(&to_path)?;
        Ok(Pump {
            from,
            files: Arc::new(LiveFiles {
                exe,
                log: File::open(&to_path)?,
            }),
            to,
            copied: 0,
            first_seen,
        })
    }

    /// Copies what has been added, at most up to `limit` bytes in all.
    /// `None` when nothing was.
    pub fn advance(&mut self, limit: u64) -> io::Result<Option<Growth>> {
        let room = limit.saturating_sub(self.copied);
        let before = self.copied;
        if self.from.metadata()?.len() < self.copied {
            // The program truncated its own recording.
            return Err(io::ErrorKind::InvalidData.into());
        }
        // Bounded per call, so the watchdog keeps running.
        let mut left = room.min(8 << 20);
        let mut buf = vec![0u8; 256 << 10];
        while left > 0 {
            let want = left.min(buf.len() as u64) as usize;
            let n = self.from.read(&mut buf[..want])?;
            if n == 0 {
                break;
            }
            self.to.write_all(&buf[..n])?;
            self.copied += n as u64;
            left -= n as u64;
        }
        Ok((self.copied > before).then(|| Growth {
            files: self.files.clone(),
            available: self.copied,
            first_seen: self.first_seen,
        }))
    }

    pub fn exe(&self) -> &[u8] {
        &self.files.exe
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::FileExt;
    use std::path::PathBuf;

    fn dirs(name: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("pump-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (a, b) = (root.join("guest"), root.join("host"));
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        (a, b)
    }

    #[test]
    fn copies_each_byte_once_and_survives_a_rename() {
        let (guest, host) = dirs("grow");
        fs::write(guest.join("usercode.exe"), "exe").unwrap();
        fs::write(guest.join("run.tlog"), "abc").unwrap();
        let mut pump = Pump::start(&guest, &host, Instant::now()).unwrap();
        let first = pump.advance(100).unwrap().unwrap();
        assert_eq!((first.available, &first.files.exe[..]), (3, &b"exe"[..]));
        assert!(pump.advance(100).unwrap().is_none());
        let mut w = fs::OpenOptions::new()
            .append(true)
            .open(guest.join("run.tlog"))
            .unwrap();
        w.write_all(b"defgh").unwrap();
        // The limit cuts it, and nothing past the limit is ever copied.
        assert_eq!(pump.advance(6).unwrap().unwrap().available, 6);
        assert!(pump.advance(6).unwrap().is_none());
        let moved = host.with_file_name("moved");
        fs::rename(&host, &moved).unwrap();
        let mut got = [0; 6];
        first.files.log.read_exact_at(&mut got, 0).unwrap();
        assert_eq!(&got, b"abcdef");
        fs::remove_dir_all(moved.parent().unwrap()).unwrap();
    }

    #[test]
    fn refuses_a_linked_log() {
        let (guest, host) = dirs("link");
        fs::write(guest.join("usercode.exe"), "exe").unwrap();
        std::os::unix::fs::symlink("/etc/hosts", guest.join("run.tlog")).unwrap();
        assert!(Pump::start(&guest, &host, Instant::now()).is_err());
        fs::remove_dir_all(host.parent().unwrap()).unwrap();
    }
}
