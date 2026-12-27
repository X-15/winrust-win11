//! Group bursts of results into one pass over visible and folded rows.
//! Only the first ready folder posts a wakeup, even in a huge directory.
use super::*;
use std::collections::HashMap;

pub(crate) const TIMER: usize = 19;
const _: () = assert!(TIMER != crate::listing::pictures::DRAIN_TIMER && TIMER != crate::thumbicons::DRAIN_TIMER);
struct Batch { era: u32, values: HashMap<String, (u64, u64)> }
static READY: Mutex<Option<Batch>> = Mutex::new(None);

pub(crate) fn post(era: u32, hw: usize, name: &str, stamp: u64, bytes: u64) {
    let Ok(mut pending) = READY.lock() else { return };
    if era != dir_size_era() { return; }
    if pending.as_ref().is_some_and(|batch| batch.era != era) { *pending = None; }
    let batch = pending.get_or_insert_with(|| Batch { era, values: HashMap::new() });
    let wake = batch.values.is_empty();
    batch.values.insert(name.to_owned(), (stamp, bytes));
    if wake && wm::DIRSIZE.post(hw as isize, era).is_err() { *pending = None; }
}

pub(crate) fn schedule(h: HWND, era: u32) {
    if era == dir_size_era() && unsafe { SetTimer(h, TIMER, 35, None) } == 0 { flush(h); }
}

impl Batch {
    fn apply(&self, row: &mut Row) -> Option<u64> {
        if row.hdr || !row.dir { return None; }
        let &(stamp, bytes) = self.values.get(&row.name)?;
        if stamp != row.time { return None; }
        row.size = bytes;
        Some(bytes)
    }
}

pub(crate) fn flush(h: HWND) {
    unsafe { KillTimer(h, TIMER); }
    let Some(batch) = READY.lock().ok().and_then(|mut slot| slot.take()) else { return };
    if batch.era != dir_size_era() || ui::searching() { return; }
    let (list, main, largest) = ST.with_borrow_mut(|st| {
        let dir = &st.dir;
        let mut largest = None;
        for row in st.rows.iter_mut().chain(st.hidden.iter_mut().flatten()) {
            let Some(n) = batch.apply(row) else { continue };
            remember_size(&dir.join(&row.name), row.time, n);
            largest = Some(largest.unwrap_or(0u64).max(n));
        }
        (st.list, st.main_list, largest)
    });
    let Some(n) = largest else { return };
    unsafe {
        if !desk() {
            ui::folder_size_fits(main, n);
            if SORT_COL.load(Relaxed) == 3 { SetTimer(h, RESORT_TIMER, 120, None); }
        }
        InvalidateRect(list, ptr::null(), 0);
        ui::status_dirty(h);
    }
    details::refresh();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_folder_from_the_same_snapshot_accepts_the_measurement() {
        let mut row = Row { name: "same".into(), dir: true, size: SIZE_UNKNOWN, time: 12, display_date: None,
            icon: -1, thumb: -2, hdr: false, grp: -1 };
        let batch = Batch { era: 1, values: HashMap::from([("same".to_string(), (10, 4_294_967_298))]) };
        assert_eq!(batch.apply(&mut row), None);
        row.time = 10;
        row.dir = false;
        assert_eq!(batch.apply(&mut row), None);
        row.dir = true;
        row.hdr = true;
        assert_eq!(batch.apply(&mut row), None);
        row.hdr = false;
        assert_eq!(batch.apply(&mut row), Some(4_294_967_298));
        assert_eq!(row.size, 4_294_967_298);
    }
}
