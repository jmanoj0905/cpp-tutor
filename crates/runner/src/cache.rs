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

/// Evict complete, finished content-addressed run directories by mtime.
pub fn enforce_cap(root: &Path, max_bytes: u64) -> io::Result<()> {
    if !root.exists() {
        return Ok(());
    }
    let mut entries = Vec::new();
    let mut total = 0u64;
    for item in fs::read_dir(root)? {
        let path = item?.path();
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let md = fs::symlink_metadata(&path)?;
        let content_key = name.len() == 16 && name.bytes().all(|b| b.is_ascii_hexdigit());
        let completed_temp = name.contains(".tmp-") && path.join("status").is_file();
        let completed_uncached = name.starts_with("uncached-") && path.join("status").is_file();
        if !md.is_dir()
            || md.file_type().is_symlink()
            || !(content_key || completed_temp || completed_uncached)
        {
            continue;
        }
        let bytes = size(&path)?;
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
        fs::remove_dir_all(path)?;
        total = total.saturating_sub(bytes);
    }
    Ok(())
}
