//! Toolbar commands recheck the active folder when the posted action arrives.
use super::*;

pub(super) fn extract_all(h: HWND) {
    if ui::searching() { return; }
    let Some((zip, _)) = zipx::split_zip(&cur_dir()) else { return };
    let Some(parent) = zip.parent().map(Path::to_path_buf) else { return };
    jobs::extract(h as isize, vec![(zip, parent)]);
}

pub(super) unsafe fn share_selected(h: HWND) {
    let (_, _, paths) = selected();
    if !paths.is_empty() && !in_zip() {
        let entries = share::build_entries(&paths);
        share::execute(h, share::MENU_SHARE_BASE, &entries, &paths);
    }
}

pub(super) unsafe fn cycle_search_scope(h: HWND) {
    let dir = cur_dir();
    let next = next_scope(effective_scope(ui::search_scope(), &dir), &dir);
    ui::set_search_scope(next);
    let tab = ST.with_borrow(|st| st.tab);
    if ui::asking() {
        update_search_hint();
        let edit = ST.with_borrow(|st| st.edit);
        unsafe { SetFocus(edit); }
    } else if let Some(q) = ui::search_query() {
        search(h, &q);
        ui::place_edit(tab);
    }
    unsafe { InvalidateRect(tab, ptr::null(), 0); }
}
