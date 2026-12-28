use std::{fs, io, path::Path};

pub const DEFAULT_CACHE_CAP: u64 = 500 * 1024 * 1024;

fn size(path: &Path) -> io::Result<u64> {
    let m = fs::symlink_metadata(path)?;
    if m.file_type().is_symlink() {
        return Ok(0);
    }
    if m.is_file() {
        return Ok(m.len());
    }
    let mut total = 0u64;
    for e in fs::read_dir(path)? {
        total = total.saturating_add(size(&e?.path())?);
    }
    Ok(total)
}

// Another process can finish or remove a temporary run between read_dir,
// stat and the recursive walk. Ignore only entries that disappeared, and on
// Windows those that are moving or open elsewhere, which it does not let in.
fn if_present<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) if cfg!(windows) && e.kind() == io::ErrorKind::PermissionDenied => Ok(None),
        Err(e) => Err(e),
    }
}

/// Evict finished run directories by their last use.
pub fn enforce_cap(root: &Path, max_bytes: u64) -> io::Result<()> {
    if !root.exists() {
        return Ok(());
    }
    let mut entries = Vec::new();
    let mut total = 0u64;
    for item in fs::read_dir(root)? {
        let Some(item) = if_present(item)? else {
            continue;
        };
        let path = item.path();
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(md) = if_present(fs::symlink_metadata(&path))? else {
            continue;
        };
        let content_key = name.len() == 16 && name.bytes().all(|b| b.is_ascii_hexdigit());
        let completed_temp = name.split_once(".tmp-").is_some_and(|(prefix, _)| {
            prefix.len() == 16 && prefix.bytes().all(|b| b.is_ascii_hexdigit())
        }) && path.join("status").is_file();
        let completed_uncached = name.starts_with("uncached-") && path.join("status").is_file();
        if !md.is_dir()
            || md.file_type().is_symlink()
            || !(content_key || completed_temp || completed_uncached)
        {
            continue;
        }
        let Some(bytes) = if_present(size(&path))? else {
            continue;
        };
        total = total.saturating_add(bytes);
        let modified = fs::symlink_metadata(path.join(".accessed"))
            .and_then(|m| m.modified())
            .or_else(|_| md.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        entries.push((modified, bytes, path));
    }
    entries.sort_by_key(|(mtime, _, _)| *mtime);
    for (_, bytes, path) in entries {
        if total <= max_bytes {
            break;
        }
        if_present(fs::remove_dir_all(&path))?;
        // One that is open somewhere on Windows goes later.
        if !path.exists() {
            total = total.saturating_sub(bytes);
        }
    }
    Ok(())
}
