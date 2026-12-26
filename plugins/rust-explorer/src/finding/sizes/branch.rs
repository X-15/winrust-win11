//! Keep a subtotal at each fork of the walk. The worker that finishes the
//! last child rolls it up, even if its siblings were handed to other threads.
use super::*;
use crate::listing::size_index::Index;

pub(super) struct Task {
    path: Vec<u16>,
    parent: Option<Arc<Branch>>,
}

struct Branch {
    path: Vec<u16>,
    parent: Option<Arc<Self>>,
    depth: usize,
    bytes: AtomicU64,
    partial: AtomicBool,
    left: AtomicUsize,
    reserved: Option<u64>,
}

impl Task {
    pub(super) fn roots(paths: Vec<Vec<u16>>) -> Vec<Self> {
        paths.into_iter().map(|path| Self { path, parent: None }).collect()
    }

    /// The caller accumulates all the file bytes in its original worker pool.
    /// These extra counters exist only for the live, in-process index.
    pub(super) fn visit(self, agg: &Agg, stack: &mut Vec<Task>, budget: &mut usize, stale: &impl Fn() -> bool) -> Option<u64> {
        let Self { path, parent } = self;
        let index = agg.index.as_deref();
        let depth = parent.as_ref().map_or(1, |p| p.depth + 1);
        let revision = if let Some(index) = index {
            let (cached, revision) = index.lookup(&path);
            if let Some((bytes, partial)) = cached {
                if partial { agg.count.partial.store(true, Relaxed); }
                roll_up(index, parent, bytes, partial);
                return Some(bytes);
            }
            revision
        } else { 0 };
        let (bytes, subs) = match scan_dir(&path, budget, stale) {
            Listed::Cancelled => return None,
            Listed::Unreadable => {
                agg.count.partial.store(true, Relaxed);
                if let Some(index) = index { roll_up(index, parent, 0, true); }
                return Some(0);
            }
            Listed::Ok(bytes, subs) => (bytes, subs),
        };
        if !dir_count_within_limit(&agg.dirs_seen, subs.len(), agg.max_dirs) {
            agg.aborted.store(true, std::sync::atomic::Ordering::Release);
            return None;
        }
        let branch = if let Some(index) = index {
            if subs.is_empty() {
                if depth == 1 && index.reserve(&path, depth, revision) { index.complete(&path, bytes, false, revision); }
                roll_up(index, parent, bytes, false);
                return Some(bytes);
            }
            let reserved = index.reserve(&path, depth, revision).then_some(revision);
            Some(Arc::new(Branch {
                path, parent, depth, reserved, bytes: AtomicU64::new(bytes), partial: AtomicBool::new(false), left: AtomicUsize::new(subs.len()),
            }))
        } else { None };
        stack.extend(subs.into_iter().map(|path| Self { path, parent: branch.clone() }));
        Some(bytes)
    }
}

fn roll_up(index: &Index, mut parent: Option<Arc<Branch>>, mut bytes: u64, mut partial: bool) {
    while let Some(node) = parent {
        if partial { node.partial.store(true, Relaxed); }
        node.bytes.fetch_add(bytes, Relaxed);
        if node.left.fetch_sub(1, AcqRel) != 1 { return; }
        bytes = node.bytes.load(Acquire);
        partial = node.partial.load(Acquire);
        // Other workers can still hold an Arc after decrementing the counter.
        parent = node.parent.clone();
        if let Some(tag) = node.reserved { index.complete(&node.path, bytes, partial, tag); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, env};

    #[test]
    fn recursive_bytes_are_reusable_for_the_preview_and_a_second_pass() {
        let base = env::temp_dir().join(format!("Explorer11-branches-{}", std::process::id()));
        fs::create_dir(&base).unwrap();
        let top = base.join("Projects");
        let deep = top.join(r"Résumé 音楽\one\two");
        fs::create_dir_all(&deep).unwrap();
        fs::create_dir(top.join("empty")).unwrap();
        fs::write(deep.join("a"), b"12").unwrap();
        fs::write(top.join(r"Résumé 音楽\b"), b"345").unwrap();
        fs::write(top.join("extra"), b"6789").unwrap();
        let index = Arc::new(Index::new(base.clone(), 42));
        let test = || {
            let agg = Agg {
                flight: Flight { era: 42, name: "Projects".into(), time: 0, capped: false },
                hw: 0, count: Arc::new(size_index::Count::new(0)), remaining: AtomicUsize::new(1),
                dirs_seen: AtomicUsize::new(1), max_dirs: None, aborted: AtomicBool::new(false),
                index: Some(index.clone()), serial: false,
            };
            let mut budget = 32;
            let Listed::Ok(mut total, subs) = scan_dir(&wide_path(&top), &mut budget, &|| false) else { panic!("root"); };
            let mut stack = Task::roots(subs);
            while let Some(node) = stack.pop() { total += node.visit(&agg, &mut stack, &mut budget, &|| false).unwrap(); }
            (total, 32 - budget)
        };
        assert_eq!(test(), (9, 5));
        assert_eq!(index.lookup(&wide_path(&top.join("Résumé 音楽"))).0, Some((5, false)));
        assert_eq!(index.lookup(&wide_path(&top.join("empty"))).0, Some((0, false)));
        assert_eq!(test(), (9, 1));
        fs::remove_dir_all(&base).unwrap();
    }
}
