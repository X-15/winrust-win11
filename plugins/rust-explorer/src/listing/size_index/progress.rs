//! Live numbers are visual feedback only. Selection math and sorting use
//! the final count sent by the worker, never a partial scan or disk hint.
use super::*;
use std::{sync::atomic::AtomicU64, time::{Duration, Instant}};

pub(crate) struct Count {
    pub(crate) total: AtomicU64,
    pub(crate) partial: AtomicBool,
    stamp: u64,
    started: Instant,
    done: AtomicBool,
}

// A busy profile can receive many writes every second. Limit automatic
// rescans in proportion to actual work. Explicit refresh bypasses the delay.
fn delay(elapsed: Duration) -> Duration {
    (elapsed * 5).min(Duration::from_secs(300))
}

impl Count {
    pub(crate) fn new(stamp: u64) -> Self {
        Self {
            stamp, started: Instant::now(), total: AtomicU64::new(0),
            partial: AtomicBool::new(false), done: AtomicBool::new(false),
        }
    }
}

impl Index {
    pub(crate) fn begin(&self, name: &str, count: &Arc<Count>) {
        if let Ok(mut rows) = self.counts.lock() { rows.insert(name.to_owned(), count.clone()); }
    }

    pub(crate) fn finished(&self, name: &str, count: &Arc<Count>, unavailable: bool) {
        if unavailable { count.partial.store(true, Relaxed); count.total.store(SIZE_UNKNOWN, Relaxed); }
        count.done.store(true, Relaxed);
        self.repaint.store(true, Relaxed);
        let elapsed = count.started.elapsed();
        let slow = elapsed >= Duration::from_millis(240);
        if slow && !unavailable && let Ok(mut after) = self.after.lock() {
            after.insert(name.to_owned(), Instant::now() + delay(elapsed));
        }
        if !unavailable && !count.partial.load(Relaxed)
            && let Ok(mut rows) = self.counts.lock() && rows.get(name).is_some_and(|c| Arc::ptr_eq(count, c)) {
            rows.remove(name);
        }
        if slow && !unavailable && self.era == dir_size_era() {
            history::remember(&self.dir, name, count.stamp, count.total.load(Relaxed));
        }
    }

    pub(super) fn cooling(&self, name: &str) -> bool {
        self.after.try_lock().map_or(true, |after| after.get(name).is_some_and(|at| *at > Instant::now()))
    }

    pub(super) fn paint_due(&self) -> bool {
        self.repaint.swap(false, Relaxed) ||
            self.counts.try_lock().is_ok_and(|rows| rows.values().any(|count| !count.done.load(Relaxed)))
    }
}

/// A selection that includes an unreadable folder has a lower bound only.
pub(crate) fn incomplete(row: &Row) -> bool {
    if !row.dir || !cfg!(feature = "explorer11") { return false; }
    if row.size == SIZE_UNKNOWN { return true; }
    current(dir_size_era()).is_some_and(|index| index.counts.try_lock().is_ok_and(|rows| {
        rows.get(&row.name).is_some_and(|c| c.stamp == row.time && c.partial.load(Relaxed))
    }))
}

pub(crate) fn label(name: &str, stamp: u64, size: u64) -> String {
    if size == SIZE_UNKNOWN && smart::enabled() { return smart::preview(name).unwrap_or_default(); }
    let normal = || if size == SIZE_UNKNOWN { String::new() } else { size_text(size) };
    let Some(index) = current(dir_size_era()) else { return normal() };
    let count = index.counts.try_lock().ok().and_then(|rows| rows.get(name).filter(|c| c.stamp == stamp).cloned());
    if let Some(count) = count {
        let n = count.total.load(Relaxed);
        if count.done.load(Relaxed) {
            if n == SIZE_UNKNOWN { return "—".into(); }
            if count.partial.load(Relaxed) { return format!("≥{}", size_text(n)); }
            return size_text(n);
        }
        if size == SIZE_UNKNOWN {
            if let Some(bytes) = history::get(&index.dir, name, stamp) { return format!("≈{}", size_text(bytes)); }
            if n > 0 { return format!("↻ {}", size_text(n)); }
            return "…".into();
        }
        return format!("≈{}", size_text(size));
    } else if size == SIZE_UNKNOWN && measuring(name) {
        if let Some(bytes) = history::get(&index.dir, name, stamp) { return format!("≈{}", size_text(bytes)); }
        return "…".into();
    }
    normal()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn large_scans_leave_the_drive_idle_between_automatic_counts() {
        assert_eq!(delay(Duration::from_secs(3)), Duration::from_secs(15));
        assert_eq!(delay(Duration::from_secs(190)), Duration::from_secs(300));
    }
}
