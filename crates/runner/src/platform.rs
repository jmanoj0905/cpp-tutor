//! Where macOS, Linux and Windows differ: folders, starting Docker's command
//! line, and opening and reading files.

use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io,
    path::{Path, PathBuf},
    process::Command,
};

/// The system a path is looked up for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Mac,
    Linux,
    Windows,
}

impl Os {
    pub const HERE: Os = if cfg!(target_os = "macos") {
        Os::Mac
    } else if cfg!(windows) {
        Os::Windows
    } else {
        Os::Linux
    };
}

/// An environment variable that names a full path. A relative one is
/// ignored, as the XDG rules ask.
fn dir(env: &dyn Fn(&str) -> Option<OsString>, name: &str) -> Option<PathBuf> {
    env(name).map(PathBuf::from).filter(|p| p.has_root())
}

fn cache_dir_of(os: Os, env: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let base = match os {
        Os::Windows => dir(env, "LOCALAPPDATA"),
        Os::Linux => dir(env, "XDG_CACHE_HOME").or_else(|| Some(dir(env, "HOME")?.join(".cache"))),
        Os::Mac => Some(PathBuf::from(env("HOME")?).join(".cache")),
    };
    Some(base?.join("cpp-tutor"))
}

fn config_dir_of(os: Os, env: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let base = match os {
        Os::Windows => dir(env, "APPDATA"),
        Os::Linux => {
            dir(env, "XDG_CONFIG_HOME").or_else(|| Some(dir(env, "HOME")?.join(".config")))
        }
        Os::Mac => Some(PathBuf::from(env("HOME")?).join("Library/Application Support")),
    };
    Some(base?.join("cpp-tutor"))
}

/// Where recordings are kept: `~/.cache/cpp-tutor`, or `cpp-tutor` in the
/// local application data on Windows.
pub fn cache_dir() -> Option<PathBuf> {
    cache_dir_of(Os::HERE, &|name| std::env::var_os(name))
}

/// Where the app's settings are kept.
pub fn config_dir() -> Option<PathBuf> {
    config_dir_of(Os::HERE, &|name| std::env::var_os(name))
}

/// The user's home folder.
pub fn home_dir() -> Option<PathBuf> {
    let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(name).map(PathBuf::from)
}

/// Folders Docker's command line may be in that an app started from the
/// desktop does not have on its `PATH`.
pub fn docker_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![];
    if cfg!(windows) {
        // Until the next sign-in, a fresh install is not on PATH.
        if let Some(programs) = std::env::var_os("ProgramFiles") {
            dirs.push(PathBuf::from(programs).join(r"Docker\Docker\resources\bin"));
        }
        return dirs;
    }
    if cfg!(target_os = "macos") {
        dirs.push("/opt/homebrew/bin".into());
    }
    dirs.push("/usr/local/bin".into());
    if let Some(home) = home_dir() {
        dirs.push(home.join(".docker/bin"));
        if cfg!(target_os = "macos") {
            dirs.push(home.join(".orbstack/bin"));
        }
    }
    dirs
}

/// A command that never shows a console window of its own on Windows, where
/// the app has none to share.
pub(crate) fn command(program: impl AsRef<OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}
#[cfg(windows)]
pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Opens a plain file, never through a link.
pub(crate) fn open_plain(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        const O_NOFOLLOW: i32 = if cfg!(target_os = "macos") {
            0x100
        } else if cfg!(target_arch = "aarch64") {
            0x8000
        } else {
            0x20000
        };
        options.custom_flags(O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Opens the link itself, which is then not a plain file.
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let f = options.open(path)?;
    if f.metadata()?.is_file() {
        Ok(f)
    } else {
        Err(io::ErrorKind::InvalidInput.into())
    }
}

/// Fills `buf` from `offset` on, whatever else reads the file.
pub fn read_exact_at(file: &File, buf: &mut [u8], offset: u64) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::FileExt::read_exact_at(file, buf, offset)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileExt;
        let mut done = 0;
        while done < buf.len() {
            match file.seek_read(&mut buf[done..], offset + done as u64) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => done += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

/// Renames a finished run into place. On Windows a virus scanner may hold a
/// new file for a moment, and nothing in a folder may be open while it moves.
pub(crate) fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut tries = if cfg!(windows) { 10 } else { 1 };
    loop {
        tries -= 1;
        match std::fs::rename(from, to) {
            Err(e) if tries > 0 && e.kind() == io::ErrorKind::PermissionDenied => {
                std::thread::sleep(std::time::Duration::from_millis(20))
            }
            done => return done,
        }
    }
}

/// Puts a run whose files are still open into place at `to`: the same files
/// under a second name, since the folder itself cannot move on Windows.
pub(crate) fn publish_open(from: &Path, to: &Path) -> io::Result<()> {
    if !cfg!(windows) {
        return rename(from, to);
    }
    link_into(from, to)
}

fn link_into(from: &Path, to: &Path) -> io::Result<()> {
    use std::fs;
    let name = from.file_name().unwrap_or_default().to_string_lossy();
    let new = from.with_file_name(format!("{name}-linked"));
    fs::create_dir(&new)?;
    let linked = fs::read_dir(from).and_then(|entries| {
        for entry in entries {
            let entry = entry?;
            fs::hard_link(entry.path(), new.join(entry.file_name()))?;
        }
        rename(&new, to)
    });
    if linked.is_err() {
        let _ = fs::remove_dir_all(&new);
    }
    linked
}

/// Lets the recorder's user write to a folder the container shares, and keeps
/// this computer's other users out of the folder that holds it.
///
/// Docker on Linux shares a folder as it is, owner and all, and the recorder
/// is not this user. macOS and Windows go through a virtual machine that
/// takes care of it.
pub(crate) fn share(runs: &Path, shared: &Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        use std::{fs, os::unix::fs::PermissionsExt};
        fs::set_permissions(runs, fs::Permissions::from_mode(0o700))?;
        fs::set_permissions(shared, fs::Permissions::from_mode(0o777))?;
    }
    let _ = (runs, shared);
    Ok(())
}

/// Lets the recorder's user read a file in a shared folder, whatever this
/// user's umask is.
pub(crate) fn share_file(path: &Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o644))?;
    }
    let _ = path;
    Ok(())
}

/// Lets the recorder's user look into a shared folder, as [`share_file`] does.
pub(crate) fn share_dir(path: &Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    }
    let _ = path;
    Ok(())
}

/// `-v` for a folder. SELinux keeps a container out of one that is not
/// labelled for it; where there is no SELinux, `Z` does nothing.
pub(crate) fn mount(host: &Path, guest: &str, read_only: bool) -> String {
    let options = match (read_only, cfg!(target_os = "linux")) {
        (true, true) => ":ro,Z",
        (false, true) => ":Z",
        (true, false) => ":ro",
        (false, false) => "",
    };
    format!("{}:{guest}{options}", host.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_where_each_system_keeps_them() {
        let env = |set: &'static [(&str, &str)]| {
            move |name: &str| {
                let found = set.iter().find(|(n, _)| *n == name);
                found.map(|(_, v)| OsString::from(v))
            }
        };
        let at = |p: Option<PathBuf>| p.unwrap().to_string_lossy().replace('\\', "/");
        let home = env(&[("HOME", "/home/ada"), ("XDG_CACHE_HOME", "relative")]);
        assert_eq!(
            at(cache_dir_of(Os::Linux, &home)),
            "/home/ada/.cache/cpp-tutor"
        );
        assert_eq!(
            at(config_dir_of(Os::Linux, &home)),
            "/home/ada/.config/cpp-tutor"
        );
        assert_eq!(
            at(cache_dir_of(Os::Mac, &home)),
            "/home/ada/.cache/cpp-tutor"
        );
        assert_eq!(
            at(config_dir_of(Os::Mac, &home)),
            "/home/ada/Library/Application Support/cpp-tutor"
        );
        let xdg = env(&[
            ("HOME", "/home/ada"),
            ("XDG_CACHE_HOME", "/fast"),
            ("XDG_CONFIG_HOME", "/etc/ada"),
        ]);
        assert_eq!(at(cache_dir_of(Os::Linux, &xdg)), "/fast/cpp-tutor");
        assert_eq!(at(config_dir_of(Os::Linux, &xdg)), "/etc/ada/cpp-tutor");
        // The Mac app has always ignored these.
        assert_eq!(
            at(cache_dir_of(Os::Mac, &xdg)),
            "/home/ada/.cache/cpp-tutor"
        );
        let windows = env(&[("LOCALAPPDATA", r"\Local"), ("APPDATA", r"\Roaming")]);
        if cfg!(windows) {
            assert_eq!(at(cache_dir_of(Os::Windows, &windows)), "/Local/cpp-tutor");
            assert_eq!(
                at(config_dir_of(Os::Windows, &windows)),
                "/Roaming/cpp-tutor"
            );
        }
        for os in [Os::Mac, Os::Linux, Os::Windows] {
            assert_eq!(cache_dir_of(os, &|_| None), None);
            assert_eq!(config_dir_of(os, &|_| None), None);
        }
    }

    #[test]
    fn a_run_with_open_files_is_published_beside_itself() {
        let root = std::env::temp_dir().join(format!("publish-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let from = root.join("key.tmp-1");
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(from.join("run.tlog"), "log").unwrap();
        std::fs::write(from.join("status"), "ok").unwrap();
        let open = File::open(from.join("run.tlog")).unwrap();
        let to = root.join("key");
        link_into(&from, &to).unwrap();
        assert_eq!(std::fs::read(to.join("run.tlog")).unwrap(), b"log");
        // The first one goes when the cache is full; the other stays.
        std::fs::remove_dir_all(&from).unwrap();
        assert_eq!(std::fs::read(to.join("status")).unwrap(), b"ok");
        let mut got = [0; 3];
        read_exact_at(&open, &mut got, 0).unwrap();
        assert_eq!(&got, b"log");
        // A second program that finished first is left alone.
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(from.join("status"), "late").unwrap();
        assert!(link_into(&from, &to).is_err());
        assert_eq!(std::fs::read(to.join("status")).unwrap(), b"ok");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
        drop(open);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn reads_at_an_offset() {
        let path = std::env::temp_dir().join(format!("read-at-{}", std::process::id()));
        std::fs::write(&path, "abcdef").unwrap();
        let f = File::open(&path).unwrap();
        let mut got = [0; 3];
        read_exact_at(&f, &mut got, 2).unwrap();
        assert_eq!(&got, b"cde");
        assert!(read_exact_at(&f, &mut got, 4).is_err());
        std::fs::remove_file(path).unwrap();
    }
}
