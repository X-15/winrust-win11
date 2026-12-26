//! Folder totals belong to this window. One active tree holds complete
//! subfolder counts, invalidated from the edited directory up to its row.
pub(crate) mod delivery;
mod history;
mod progress;
mod watch;
pub(crate) use progress::{Count, incomplete, label as size_label};
use crate::*;
use std::{
    collections::{BTreeMap, HashSet},
    os::windows::ffi::{OsStrExt, OsStringExt},
    sync::{Arc, Mutex},
};

const SEP: u16 = b'\\' as u16;
static CURRENT: Mutex<Option<Arc<Index>>> = Mutex::new(None);

pub(crate) struct Index {
    dir: PathBuf,
    era: u32,
    root: PathBuf,
    tree: Arc<Mutex<Tree>>,
    started: AtomicBool,
    counts: Mutex<std::collections::HashMap<String, Arc<Count>>>,
    repaint: AtomicBool,
    after: Mutex<std::collections::HashMap<String, std::time::Instant>>,
}
enum Entry { Counting(u64), Ready(u64, bool) }

impl Entry {
    fn bytes(&self) -> Option<(u64, bool)> {
        match self { Self::Ready(n, partial) => Some((*n, *partial)), Self::Counting(_) => None }
    }
}

#[derive(Default)]
struct Tree {
    entries: BTreeMap<Vec<u16>, Entry>,
    units: usize,
    revision: u64,
    dirty: HashSet<String>,
    direct: HashSet<String>,
    all: bool,
    watching: bool,
    prefix: Vec<u16>,
}
pub(crate) struct Results { era: u32, dir: PathBuf }

use crate::finding::wide_path as wide;

impl Index {
    pub(crate) fn new(dir: PathBuf, era: u32) -> Self {
        Self {
            root: dir.clone(), dir, era, tree: Arc::default(), started: AtomicBool::new(false),
            counts: Mutex::default(), repaint: AtomicBool::new(false), after: Mutex::default(),
        }
    }

    pub(crate) fn lookup(&self, key: &[u16]) -> (Option<(u64, bool)>, u64) {
        let tree = self.tree.lock().unwrap_or_else(|e| e.into_inner());
        (tree.entries.get(key).and_then(Entry::bytes), tree.revision)
    }

    // Reserve a slot while workers count a branch. An edit deletes its
    // ancestors' slots, but unrelated branches can still finish and be reused.
    pub(crate) fn reserve(&self, key: &[u16], depth: usize, revision: u64) -> bool {
        let mut tree = self.tree.lock().unwrap_or_else(|e| e.into_inner());
        let limit = match depth { 0..=2 => 10_000_000, 3..=5 => 8_000_000, _ => 5_000_000 };
        if tree.revision != revision || tree.units + key.len() > limit { return false; }
        if tree.entries.insert(key.to_vec(), Entry::Counting(revision)).is_none() {
            tree.units += key.len() + 32;
        }
        true
    }

    pub(crate) fn complete(&self, key: &[u16], bytes: u64, partial: bool, revision: u64) {
        let mut tree = self.tree.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(slot) = tree.entries.get_mut(key)
            && matches!(*slot, Entry::Counting(tag) if tag == revision) { *slot = Entry::Ready(bytes, partial); }
    }

    fn changed(&self, relative: &[u16], removed: bool) {
        let mut path = wide(&self.root);
        if path.last() != Some(&SEP) { path.push(SEP); }
        let base = path.len();
        path.extend_from_slice(relative);
        let mut tree = self.tree.lock().unwrap_or_else(|e| e.into_inner());
        tree.revision = tree.revision.wrapping_add(1);
        if !tree.all && let Some(local) = relative.strip_prefix(tree.prefix.as_slice())
            && let Some(first) = local.split(|c| *c == SEP).next().filter(|n| !n.is_empty()) {
            let row = exact::show_name(&std::ffi::OsString::from_wide(first));
            if local.iter().filter(|&&c| c == SEP).count() == 1 { tree.direct.insert(row.to_lowercase()); }
            tree.dirty.insert(row);
        }
        if tree.dirty.len() > 4096 { tree.all = true; tree.dirty.clear(); }
        if removed {
            // Moving away a whole directory invalidates all its descendants.
            // Include the separator so "build" never matches "build-old".
            path.push(SEP);
            while let Some((key, _)) = tree.entries.range(path.clone()..).next() {
                if !key.starts_with(&path) { break; }
                let key = key.clone();
                tree.entries.remove(&key);
                tree.units -= key.len() + 32;
            }
            path.pop();
        }
        while path.len() > base {
            if tree.entries.remove(&path).is_some() { tree.units -= path.len() + 32; }
            let Some(sep) = path.iter().rposition(|c| *c == SEP) else { break };
            path.truncate(sep);
        }
    }

    /// Reuse only branches that have been continuously watched. The previous
    /// listing's workers keep their old generation and cannot post to this one.
    fn nested(&self, dir: &Path, era: u32) -> Option<Self> {
        let local = dir.strip_prefix(&self.root).ok()?;
        let mut tree = self.tree.try_lock().ok()?;
        if !tree.watching { return None; }
        let mut prefix: Vec<_> = local.as_os_str().encode_wide().collect();
        if !prefix.is_empty() { prefix.push(SEP); }
        tree.prefix = prefix;
        tree.dirty.clear();
        tree.direct.clear();
        tree.all = false;
        Some(Self { root: self.root.clone(), tree: self.tree.clone(), ..Self::new(dir.into(), era) })
    }

    fn overflow(&self) {
        let mut tree = self.tree.lock().unwrap_or_else(|e| e.into_inner());
        let revision = tree.revision.wrapping_add(1);
        let prefix = std::mem::take(&mut tree.prefix);
        *tree = Tree { all: true, revision, prefix, watching: tree.watching, ..Tree::default() };
    }
}

pub(crate) fn current(era: u32) -> Option<Arc<Index>> {
    CURRENT.lock().ok()?.as_ref().filter(|entry| entry.era == era).cloned()
}

pub(crate) fn stop() {
    if let Ok(mut active) = CURRENT.lock() { active.take(); }
}

pub(crate) fn navigate(dir: &Path, era: u32) {
    if let Ok(mut active) = CURRENT.lock() {
        *active = active.as_ref().and_then(|index| index.nested(dir, era)).map(Arc::new);
    }
}

pub(super) fn start(h: HWND, dir: &Path) {
    if !dir.is_absolute() || drive_of(dir).is_none() || h.is_null() || jobs::busy() { return; }
    let era = dir_size_era();
    if let Some(index) = current(era) {
        calc_dir_folder_sizes(h, index.started.swap(true, Relaxed), None);
        return;
    }
    if !ST.with_borrow(|st| st.rows.iter().chain(st.hidden.iter().flatten()).any(|r| r.dir && !r.hdr)) { return; }
    let index = Arc::new(Index::new(dir.into(), era));
    index.started.store(true, Relaxed);
    let Ok(mut active) = CURRENT.lock() else { return };
    *active = Some(index.clone());
    drop(active);
    let hw = h as isize;
    if std::thread::Builder::new().name("folder changes".into()).spawn(move || {
        history::load();
        let ready = || {
            let _ = wm::FOLDER_TOTALS.post(hw, Results { era, dir: index.dir.clone() });
        };
        watch::run(&index, ready);
    }).is_err() { calc_dir_folder_sizes(h, false, None); }
}

/// Start the walk once the watcher is armed, so even edits made while the
/// first count is underway are picked up. Cached rows are rechecked on entry.
pub(crate) fn apply(h: HWND, result: Results) {
    if result.era != dir_size_era() || ui::searching() || !auto_sizes_enabled() ||
        !ST.with_borrow(|s| s.dir == result.dir && !s.thumbs) { return; }
    calc_dir_folder_sizes(h, false, None);
    unsafe { InvalidateRect(ST.with_borrow(|st| st.list), ptr::null(), 0); }
}

/// Coalesce changes on the normal refresh tick. A row still being measured
/// stays dirty until we can queue another pass for it.
pub(super) fn refresh_due(h: HWND, dir: &Path) {
    let Some(index) = current(dir_size_era()) else { return };
    if index.dir != dir || ST.with_borrow(|s| s.thumbs) { return; }
    if index.paint_due() {
        unsafe { InvalidateRect(ST.with_borrow(|st| st.list), ptr::null(), 0); }
        file_preview::folder_progress();
        if details::enabled() { details::refresh(); }
    }
    let Ok(mut tree) = index.tree.try_lock() else { return };
    if !tree.all && tree.dirty.is_empty() { return; }
    let mut dirty = std::mem::take(&mut tree.dirty);
    let direct = std::mem::take(&mut tree.direct);
    let all = std::mem::take(&mut tree.all);
    drop(tree);
    if all || !direct.is_empty() { file_preview::reload_folder(dir, &direct, all); }
    let mut redo = Vec::new();
    dirty = dirty.into_iter().map(|n| n.to_lowercase()).collect();
    let mut later = Vec::new();
    ST.with_borrow(|st| {
        for row in st.rows.iter().chain(st.hidden.iter().flatten()).filter(|r| r.dir && !r.hdr) {
            if all || dirty.contains(&row.name.to_lowercase()) {
                if measuring(&row.name) || index.cooling(&row.name) { later.push(row.name.clone()); }
                else { redo.push((row.name.clone(), row.time)); }
            }
        }
    });
    if !later.is_empty() && let Ok(mut tree) = index.tree.lock() { tree.dirty.extend(later); }
    if !redo.is_empty() { folder_sizes(h, dir.into(), redo, None); }
}

/// Preview uses only finished subtotals from the listing's own walk.
pub(crate) fn preview_size(folder: &Path, name: &str) -> Option<(u64, bool)> {
    let index = current(dir_size_era())?;
    if folder.parent() != Some(index.dir.as_path()) { return None; }
    let key = wide(&folder.join(name));
    let tree = index.tree.try_lock().ok()?;
    tree.entries.get(&key).and_then(Entry::bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn insert(index: &Index, path: &str, bytes: u64) {
        let key = wide(Path::new(path));
        let (_, stamp) = index.lookup(&key);
        assert!(index.reserve(&key, 1, stamp));
        index.complete(&key, bytes, false, stamp);
    }

    #[test]
    fn changes_drop_only_the_affected_subtree_and_ancestors() {
        let index = Index::new(r"C:\".into(), 1);
        let value = |p: &str| index.lookup(&wide(Path::new(p))).0;
        insert(&index, r"C:\Projects\media", 36);
        insert(&index, r"C:\Projects\media\raw", 31);
        insert(&index, r"C:\Projects\media\other", 5);
        insert(&index, r"C:\Projects\media-old", 4);
        insert(&index, r"C:\Builds\empty", 0);
        index.changed(&r"Projects\media\raw\file".encode_utf16().collect::<Vec<_>>(), false);
        assert_eq!(value(r"C:\Projects\media"), None);
        assert_eq!(value(r"C:\Projects\media\raw"), None);
        assert_eq!(value(r"C:\Projects\media\other"), Some((5, false)));
        assert_eq!(value(r"C:\Builds\empty"), Some((0, false)));
        index.changed(&r"Projects\media".encode_utf16().collect::<Vec<_>>(), true);
        assert_eq!(value(r"C:\Projects\media\other"), None);
        assert_eq!(value(r"C:\Projects\media-old"), Some((4, false)));
        let tree = index.tree.lock().unwrap();
        assert_eq!(tree.dirty.len(), 1);
        assert!(tree.dirty.contains("Projects"));
        assert_eq!(tree.units, tree.entries.keys().map(|k| k.len() + 32).sum::<usize>());
    }

    #[test]
    fn navigating_through_a_watched_branch_reuses_unchanged_subtotals() {
        let root = Index::new(r"C:\work".into(), 1);
        let folder = Path::new(r"C:\work\Project");
        assert!(root.nested(folder, 2).is_none());
        root.tree.lock().unwrap().watching = true;
        insert(&root, r"C:\work\Project\Art\A", 10);
        insert(&root, r"C:\work\Project\Art\B", 20);
        let child = root.nested(folder, 2).unwrap();
        root.changed(&r"Project\Art\A\file".encode_utf16().collect::<Vec<_>>(), false);
        root.changed(&r"Project-2\temp".encode_utf16().collect::<Vec<_>>(), false);
        assert!(child.tree.lock().unwrap().dirty.contains("Art"));
        assert_eq!(child.tree.lock().unwrap().dirty.len(), 1);
        assert_eq!(child.lookup(&wide(&folder.join(r"Art\A"))).0, None);
        let back = child.nested(&root.dir, 3).unwrap();
        assert_eq!(back.lookup(&wide(&folder.join(r"Art\B"))).0, Some((20, false)));
        assert!(back.tree.lock().unwrap().dirty.is_empty());
        assert!(back.nested(Path::new(r"C:\elsewhere"), 4).is_none());
    }

    #[test]
    fn work_started_before_an_edit_cannot_repopulate_the_stale_cache() {
        let index = Index::new(r"C:\Music".into(), 1);
        let a = wide(Path::new(r"C:\Music\A\sub"));
        let b = wide(Path::new(r"C:\Music\B\sub"));
        assert!(index.reserve(&a, 1, 0));
        assert!(index.reserve(&b, 1, 0));
        index.changed(&r"A\sub\test".encode_utf16().collect::<Vec<_>>(), false);
        index.complete(&a, 4, false, 0);
        index.complete(&b, 16, true, 0);
        assert_eq!(index.lookup(&a), (None, 1));
        assert_eq!(index.lookup(&b), (Some((16, true)), 1));
        assert!(!index.reserve(&a, 1, 0));
        assert!(index.reserve(&a, 1, 1));
        index.overflow();
        index.complete(&a, 64, false, 1);
        assert_eq!(index.lookup(&a), (None, 2));
        assert_eq!(index.lookup(&b), (None, 2));
        assert!(index.tree.lock().unwrap().all);
    }
}
