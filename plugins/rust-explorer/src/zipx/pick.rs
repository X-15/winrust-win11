//! Which entries of an archive belong to the chosen names.
use super::read::{central_directory, Entry};
use std::{collections::{BTreeMap, HashSet}, fs, io, path::Path};

/// Windows tar and Unix tools often store paths relative to "./".
/// Unify only separators and current-directory components. Keep ".."
/// intact for safe_path to reject, and preserve the directory marker.
pub(crate) fn member_path(name: &str) -> std::borrow::Cow<'_, str> {
    let name = name.trim_start_matches('/');
    if !name.contains('\\') && !name.contains("//") && !name.split('/').any(|p| p == ".") {
        return name.into();
    }
    let mut path = String::with_capacity(name.len());
    for part in name.split(['/', '\\']).filter(|p| !matches!(*p, "" | ".")) {
        if !path.is_empty() { path.push('/'); }
        path.push_str(part);
    }
    if !path.is_empty() && name.ends_with(['/', '\\']) { path.push('/'); }
    path.into()
}

/// Unpacked size of `names` and of what is in them; 0 when the archive cannot be read.
pub fn size_of(archive: &Path, names: &[String]) -> u64 {
    let mut total = 0u64;
    let _ = fs::File::open(archive).and_then(|mut f| chosen(&mut f, Some(names), |_, e| total = total.saturating_add(e.usize)));
    total
}

/// Visit the chosen entries under their output names, or the whole archive for None.
pub(super) fn chosen(f: &mut fs::File, names: Option<&[String]>, mut visit: impl FnMut(String, Entry)) -> io::Result<()> {
    let Some(names) = names else { return central_directory(f, |n, e| visit(n.into_owned(), e)) };
    let chosen: HashSet<&str> = names.iter().map(|s| s.trim_matches('/')).collect();
    let mut missing = chosen.clone();
    let mut exact = HashSet::new();
    let mut fallback = BTreeMap::new();
    central_directory(f, |name, e| {
        let normalized = name.replace('\\', "/");
        let (plain, direct) = super::entry_path(&normalized);
        let path = member_path(plain);
        let n = path.as_ref();
        let direct = direct && n == plain;
        let entry = n.trim_end_matches('/');
        // the entry itself or a folder above it was chosen: look up each of its prefixes
        let Some(&key) = entry.match_indices('/').map(|(i, _)| i).chain([entry.len()]).find_map(|end| chosen.get(&entry[..end])) else { return };
        for (i, _) in entry.match_indices('/') { missing.remove(&entry[..i]); }
        missing.remove(entry);
        if key == n {
            // An explicitly selected file must match the row in list_dir, even if ./file came first.
            if !direct { fallback.insert(key, e); return; }
            exact.insert(key);
        }
        visit(n[key.rfind('/').map_or(0, |i| i + 1)..].to_string(), e);
    })?;
    for (key, e) in fallback {
        if !exact.contains(key) { visit(key.rsplit('/').next().unwrap_or(key).to_string(), e); }
    }
    if let Some(name) = missing.into_iter().min() {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("{name}: {}", io::Error::from(io::ErrorKind::NotFound))));
    }
    Ok(())
}
