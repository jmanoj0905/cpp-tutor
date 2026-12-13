use runner::enforce_cap;
use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::Duration,
};

static ROOT_SEQ: AtomicU64 = AtomicU64::new(0);
fn root() -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "runner-cache-test-{}-{}",
        std::process::id(),
        ROOT_SEQ.fetch_add(1, Ordering::Relaxed)
    ))
}

#[test]
fn cache_cap_noop_under_limit() {
    let root = root();
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("0000000000000001")).unwrap();
    fs::write(root.join("0000000000000001/a"), b"x").unwrap();
    enforce_cap(&root, 100).unwrap();
    assert!(root.join("0000000000000001/a").exists());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn cache_cap_evicts_oldest_whole_dirs() {
    let root = root();
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("0000000000000001")).unwrap();
    fs::write(root.join("0000000000000001/data"), vec![1u8; 40]).unwrap();
    thread::sleep(Duration::from_millis(20));
    fs::create_dir_all(root.join("0000000000000002")).unwrap();
    fs::write(root.join("0000000000000002/data"), vec![2u8; 40]).unwrap();
    enforce_cap(&root, 50).unwrap();
    assert!(!root.join("0000000000000001").exists());
    assert!(root.join("0000000000000002/data").exists());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn cache_cap_counts_completed_temporary_recordings() {
    let root = root();
    let run = root.join("0000000000000003.tmp-1-2");
    fs::create_dir_all(&run).unwrap();
    fs::write(run.join("run.tlog"), vec![7u8; 32]).unwrap();
    fs::write(run.join("status"), "cancelled\n").unwrap();
    enforce_cap(&root, 0).unwrap();
    assert!(!run.exists());
    let _ = fs::remove_dir_all(root);
}
#[test]
fn repeated_hits_refresh_the_lru_order() {
    let root = root();
    for key in ["0000000000000001", "0000000000000002"] {
        fs::create_dir_all(root.join(key)).unwrap();
        fs::write(root.join(key).join("data"), [1; 40]).unwrap();
        thread::sleep(Duration::from_millis(20));
    }
    fs::write(root.join("0000000000000001/.accessed"), "").unwrap();
    enforce_cap(&root, 50).unwrap();
    assert!(root.join("0000000000000001/data").exists());
    assert!(!root.join("0000000000000002").exists());
    fs::remove_dir_all(root).unwrap();
}
