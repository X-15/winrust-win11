//! Take the consent file out of circulation before spawning either component.
//! A crash leaves only "starting", which never authorizes another launch.
use std::{fs, os::windows::fs::MetadataExt, path::{Path, PathBuf}};

pub struct Session {
    root: PathBuf,
    pub persistent: bool,
    build: Vec<u8>,
}

const COMPONENTS: [&str; 4] = ["WinRustShell.exe", "WinRustRecovery.exe", "topbar.exe", "rust-explorer.exe"];

fn matches_build(dir: &Path, manifest: &[u8]) -> bool {
    let Ok(sums) = std::str::from_utf8(manifest) else { return false };
    COMPONENTS.iter().all(|name| {
        let path = dir.join(name);
        if !path.symlink_metadata().is_ok_and(|m| m.is_file() && m.file_attributes() & 0x400 == 0) { return false; }
        let Ok(mut file) = fs::File::open(path) else { return false };
        let Ok(Some(hash)) = winrust_common::store::sha256_read(&mut file, |_| true) else { return false };
        let expected = format!("{hash}  {name}");
        sums.lines().any(|line| line == expected)
    })
}

fn regular(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_file() && m.file_attributes() & 0x400 == 0
        && (1..=65536).contains(&m.len()))
}

impl Session {
    pub fn begin(root: PathBuf, dir: &Path) -> Option<Self> {
        let meta = root.symlink_metadata().ok()?;
        if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 { return None; }
        let pending = root.join("starting");
        let enabled = root.join("enabled");
        let ticket = root.join("trial.once");
        if pending.try_exists().ok()? { return None; }
        let persistent = enabled.try_exists().ok()?;
        if persistent {
            if ticket.try_exists().ok()? || !regular(&enabled) { return None; }
            fs::rename(&enabled, &pending).ok()?;
        } else if !regular(&ticket) || !super::trial::consume(&ticket) {
            return None;
        }
        let manifest = dir.join("SHA256SUMS.txt");
        if !regular(&manifest) { return None; }
        let build = fs::read(manifest).ok()?;
        if persistent {
            if fs::read(&pending).ok()? != build { return None; }
        } else {
            use std::io::Write;
            let mut file = fs::File::create_new(&pending).ok()?;
            file.write_all(&build).ok()?;
            file.sync_all().ok()?;
        }
        Some(Self { root, persistent, build })
    }

    pub fn verified(&self, dir: &Path) -> bool {
        matches_build(dir, &self.build)
    }

    pub fn confirm(&self) -> bool {
        let dest = if self.persistent { "enabled" } else { "passed" };
        fs::rename(self.root.join("starting"), self.root.join(dest)).is_ok()
    }

    fn revoke(&self) {
        for name in ["starting", "enabled", "passed"] {
            let _ = fs::remove_file(self.root.join(name));
        }
    }

    pub fn fail(&self) {
        self.revoke();
        super::rescue();
    }
}

#[test]
fn incomplete_or_mixed_installation_cannot_start() {
    let dir = std::env::temp_dir().join(format!("winrust-build-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut manifest = String::new();
    for name in COMPONENTS {
        fs::write(dir.join(name), name).unwrap();
        let hash = winrust_common::store::sha256_hex(name.as_bytes());
        manifest.push_str(&format!("{hash}  {name}\r\n"));
    }
    assert!(matches_build(&dir, manifest.as_bytes()));
    fs::write(dir.join("topbar.exe"), "changed").unwrap();
    assert!(!matches_build(&dir, manifest.as_bytes()));
    for name in COMPONENTS { fs::remove_file(dir.join(name)).unwrap(); }
    assert!(!matches_build(&dir, manifest.as_bytes()));
    fs::remove_dir(dir).unwrap();
}

#[test]
fn promotion_recovery_and_interrupted_boot() {
    let dir = std::env::temp_dir().join(format!("winrust-mode-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let begin = || Session::begin(dir.clone(), &dir);
    let pass = || {
        fs::write(dir.join("trial.once"), super::trial::TOKEN).unwrap();
        let trial = begin().unwrap();
        assert!(!trial.persistent && trial.confirm());
        assert!(begin().is_none());
        fs::rename(dir.join("passed"), dir.join("enabled")).unwrap();
    };
    fs::write(dir.join("SHA256SUMS.txt"), b"build1").unwrap();
    assert!(begin().is_none());
    pass();
    let first = begin().unwrap();
    assert!(first.persistent && first.confirm());
    let second = begin().unwrap();
    assert!(begin().is_none());
    second.revoke();
    assert!(!second.confirm() && begin().is_none());
    pass();
    fs::write(dir.join("SHA256SUMS.txt"), b"build2").unwrap();
    assert!(begin().is_none() && begin().is_none());
    second.revoke();
    pass();
    let failed = begin().unwrap();
    assert!(failed.confirm());
    failed.revoke();
    assert!(begin().is_none());
    fs::remove_file(dir.join("SHA256SUMS.txt")).unwrap();
    fs::remove_dir(dir).unwrap();
}
