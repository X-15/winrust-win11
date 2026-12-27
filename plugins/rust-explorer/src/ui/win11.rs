//! File Explorer's title strip, navigation row and command bar.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TRACKMOUSEEVENT, TrackMouseEvent, TME_LEAVE, TME_NONCLIENT};

pub(super) const EXTRACT_ALL: i32 = 21;
pub(super) const SORT: i32 = 17;
pub(super) const SHARE: i32 = 18;

pub(crate) unsafe fn build_sort_menu() -> HMENU {
    let sort = CreatePopupMenu();
    let (col, asc) = (SORT_COL.load(Relaxed), SORT_ASC.load(Relaxed));
    // columns of sort_rows: 0 name, 1 modified, 2 type, 3 size
    let cols = [
        (0usize, "\u{E8D2}", t!("По имени", "Name", ar: "الاسم", ja: "名前", pt: "Nome", zh: "名称", es: "Nombre", fr: "Nom", tr: "Ad", tw: "名稱", uk: "За назвою", cs: "Název", ko: "이름", pl: "Nazwa", de: "Name")),
        (1, "\u{E787}", t!("По дате изменения", "Date modified", ar: "تاريخ التعديل", ja: "更新日時", pt: "Data de modificação", zh: "修改日期", es: "Fecha de modificación", de: "Änderungsdatum", fr: "Date de modification", tr: "Değiştirilme tarihi", tw: "修改日期", uk: "За датою зміни", cs: "Datum změny", ko: "수정한 날짜", pl: "Data modyfikacji")),
        (2, "\u{E7C3}", t!("По типу", "Type", ar: "النوع", ja: "種類", pt: "Tipo", zh: "类型", es: "Tipo", de: "Typ", tr: "Tür", tw: "類型", uk: "За типом", cs: "Typ", ko: "유형", pl: "Typ", fr: "Type")),
        (3, "\u{E9D9}", t!("По размеру", "Size", ar: "الحجم", ja: "サイズ", pt: "Tamanho", zh: "大小", es: "Tamaño", de: "Größe", fr: "Taille", tr: "Boyut", tw: "大小", uk: "За розміром", cs: "Velikost", ko: "크기", pl: "Rozmiar")),
    ];
    for (c, glyph, lbl) in cols { menu::item(sort, 20 + c, glyph, lbl, col == c); }
    menu::sep(sort);
    menu::item(sort, 30, "\u{E74A}", t!("По возрастанию", "Ascending", ar: "تصاعدي", ja: "昇順", pt: "Crescente", zh: "升序", es: "Ascendente", de: "Aufsteigend", fr: "Croissant", tr: "Artan", tw: "遞增", uk: "За зростанням", cs: "Vzestupně", ko: "오름차순", pl: "Rosnąco"), asc);
    menu::item(sort, 31, "\u{E74B}", t!("По убыванию", "Descending", ar: "تنازلي", ja: "降順", pt: "Decrescente", zh: "降序", es: "Descendente", de: "Absteigend", fr: "Décroissant", tr: "Azalan", tw: "遞減", uk: "За спаданням", cs: "Sestupně", ko: "내림차순", pl: "Malejąco"), !asc);
    sort
}

pub(crate) unsafe fn sort_menu(h: HWND) {
    apply_sort_choice(h, menu::track(h, build_sort_menu()));
}

fn sort_choice(id: i32, col: usize, asc: bool) -> Option<(usize, bool)> {
    match id {
        20..=23 => Some((id as usize - 20, asc)),
        30 | 31 => Some((col, id == 30)),
        _ => None,
    }
}

/// Both menus must rebuild the native grouped icon list, including its labels and group IDs.
/// Search results are streamed, so reloading the directory would discard them.
pub(crate) fn apply_sort_choice(h: HWND, id: i32) {
    let Some((col, asc)) = sort_choice(id, SORT_COL.load(Relaxed), SORT_ASC.load(Relaxed)) else { return };
    if ui::searching() {
        return sort_column(h, ST.with_borrow(|st| st.list), col, asc);
    }
    SORT_COL.store(col, Relaxed);
    SORT_ASC.store(asc, Relaxed);
    folders::remember_sort(h, &cur_dir());
    reload_kept(h);
    if col == 3 { calc_dir_folder_sizes(h, true, None); }
}

thread_local! {
    static CAP_DOWN: Cell<u32> = const { Cell::new(0) };
    static CAP_HOT: Cell<u32> = const { Cell::new(0) };
}

pub(crate) fn minimum_frame() -> POINT { POINT { x: sc(440), y: sc(280) } }

fn caption_rect(cw: i32, index: i32) -> RECT {
    rc(cw - sc(46 * index), 0, cw - sc(46 * (index - 1)), sc(38))
}

// Keep the system resize borders. Blank tab-strip space and caption buttons
// go through the native non-client path for dragging, the system menu and Snap.
pub(crate) unsafe fn window_frame(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    if GetWindowLongW(h, GWL_STYLE) as u32 & WS_CAPTION == 0 {
        CAP_DOWN.set(0);
        CAP_HOT.set(0);
        return None;
    }
    match m {
        WM_NCCALCSIZE if wp != 0 => {
            let r = lp as *mut RECT;
            let old = *r;
            DefWindowProcW(h, m, wp, lp);
            (*r).top = old.top + if IsZoomed(h) != 0 { (*r).left - old.left } else { 1 };
            Some(0)
        }
        WM_GETMINMAXINFO => {
            let info = &mut *(lp as *mut MINMAXINFO);
            info.ptMinTrackSize = minimum_frame();
            Some(0)
        }
        WM_NCHITTEST => {
            let mut p = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
            ScreenToClient(h, &mut p);
            let mut r = RECT::default();
            GetClientRect(h, &mut r);
            if !inside(&r, p.x, p.y) { return None; }
            if p.y >= sc(40) { return Some(HTCLIENT as isize); }
            for (i, code) in [(1, HTCLOSE), (2, HTMAXBUTTON), (3, HTMINBUTTON)] {
                if inside(&caption_rect(r.right, i), p.x, p.y) { return Some(code as isize); }
            }
            if p.y < sc(5) && IsZoomed(h) == 0 { return Some(HTTOP as isize); }
            let n = ST.with(|s| s.try_borrow().map_or(1, |s| s.tabs.len()));
            Some(if hit(&layout(r.right, n), p.x, p.y) == NONE { HTCAPTION } else { HTCLIENT } as isize)
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if matches!(wp as u32, HTCLOSE | HTMINBUTTON | HTMAXBUTTON) => {
            CAP_DOWN.set(wp as u32);
            Some(0)
        }
        WM_NCLBUTTONUP if CAP_DOWN.get() != 0 => {
            if CAP_DOWN.replace(0) == wp as u32 {
                let cmd = match wp as u32 {
                    HTMINBUTTON => SC_MINIMIZE,
                    HTMAXBUTTON if IsZoomed(h) != 0 => SC_RESTORE,
                    HTMAXBUTTON => SC_MAXIMIZE,
                    _ => SC_CLOSE,
                };
                PostMessageW(h, WM_SYSCOMMAND, cmd as usize, 0);
            }
            Some(0)
        }
        WM_NCMOUSEMOVE | 0x02A2 => {
            let hot = if m == WM_NCMOUSEMOVE { wp as u32 } else { 0 };
            if hot == 0 { CAP_DOWN.set(0); }
            if CAP_HOT.replace(hot) != hot {
                if hot != 0 {
                    let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_NONCLIENT | TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    TrackMouseEvent(&mut track);
                }
                let bar = ST.with(|s| s.try_borrow().map_or(ptr::null_mut(), |s| s.tab));
                if !bar.is_null() { InvalidateRect(bar, ptr::null(), 0); }
            }
            matches!(hot, HTCLOSE | HTMINBUTTON | HTMAXBUTTON).then_some(0)
        }
        _ => None,
    }
}

pub(super) unsafe fn caption(dc: HDC, bar: HWND, cw: i32) {
    if GetWindowLongW(GetParent(bar), GWL_STYLE) as u32 & WS_CAPTION == 0 { return; }
    let max = if IsZoomed(GetParent(bar)) != 0 { "\u{E923}" } else { "\u{E922}" };
    let old = SelectObject(dc, kept_font(10, 400, "Segoe MDL2 Assets") as HFONT);
    for (i, code, glyph) in [(1, HTCLOSE, "\u{E8BB}"), (2, HTMAXBUTTON, max), (3, HTMINBUTTON, "\u{E921}")] {
        let r = caption_rect(cw, i);
        let hot = CAP_HOT.get() == code;
        if hot { fill(dc, r, if i == 1 { 0x231ac4 } else { pal().hover }, 0); }
        text(dc, glyph, r, if hot && i == 1 { 0xffffff } else { pal().text }, DT_CENTER);
    }
    SelectObject(dc, old);
}

pub(super) unsafe fn folder_icon(dc: HDC, x: i32, y: i32, index: i32) {
    let list = small_icons();
    if list == 0 || index < 0 { return; }
    ImageList_DrawEx(list as _, index, dc, x - sc(8), y - sc(8), sc(16), sc(16), CLR_NONE as u32, CLR_NONE as u32, ILD_TRANSPARENT);
}

pub(super) fn folder_index() -> i32 {
    thread_local!(static ICON: i32 = stock_icon(windows_sys::Win32::UI::Shell::SIID_FOLDER));
    ICON.with(|i| *i)
}

/// Use the sidebar's cached labels and system icons. Never open a drive during a repaint.
pub(super) fn root_display(path: &Path) -> Option<(String, i32)> {
    if path.parent().is_some() { return None; }
    DRIVES.with_borrow(|drives| drives.iter().find(|d| path.as_os_str().eq_ignore_ascii_case(Path::new(&d.root).as_os_str()))
        .map(|d| (d.title.clone(), drive_icon(d))))
}

pub(super) fn tab_display(path: &PathBuf) -> (String, i32) {
    if this_pc(path) {
        thread_local!(static PC: i32 = stock_icon(SIID_DESKTOPPC));
        return (pc_label().into(), PC.with(|v| *v));
    }
    root_display(path).unwrap_or_else(|| (label(path), folder_index()))
}

pub(super) unsafe fn dropdown(dc: HDC, key: i32, r: RECT, glyph: &str, title: &str) {
    if r.right <= r.left { return; }
    let wide = r.right - r.left > sc(44);
    let toggle = matches!(key, SIDE | PREVIEW_PANE);
    let on = (key == SIDE && crate::details::enabled())
        || (key == PREVIEW_PANE && file_preview::enabled() && file_preview::visible_width() > 0);
    let chevron = !toggle && key != EXTRACT_ALL;
    if on { fill(dc, r, pal().active, sc(8)); }
    glow(dc, key, r, pal().bg, pal().hover, sc(8), HOT.get() == key);
    let old = SelectObject(dc, kept_font(16, 400, winrust_common::style::icon_face()) as HFONT);
    text(dc, glyph, if wide { rc(r.left, r.top, r.left + sc(34), r.bottom) } else { r }, if on { pal().accent } else { pal().text }, DT_CENTER);
    if wide {
        let end = if chevron { r.right - sc(20) } else { r.right - sc(4) };
        SelectObject(dc, kept_font(14, 400, ui_face()) as HFONT);
        let mut label = rc(r.left + sc(34), r.top, end, r.bottom);
        text(dc, title, label, pal().text, DT_LEFT);
        if chevron {
            DrawTextW(dc, w(title).as_ptr(), -1, &mut label, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
            SelectObject(dc, kept_font(10, 400, winrust_common::style::icon_face()) as HFONT);
            text(dc, "\u{E70D}", rc(label.right.min(end), r.top, label.right.min(end) + sc(20), r.bottom), pal().text, DT_CENTER);
        }
    }
    SelectObject(dc, old);
}

#[test]
fn restored_minimum_leaves_room_for_both_fields_and_the_toolbar() {
    let old = SCALE.get();
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        SCALE.set(scale);
        NEW_W.set(0);
        let client = minimum_frame().x - sc(16);
        let l = layout(client, 12);
        assert!(l.pill.left < l.pill.right && l.pill.right < l.search.left);
        assert!(l.more.right <= l.preview.left && l.preview.right <= l.side.left);
        assert!(l.plus.right <= caption_rect(client, 3).left);
    }
    SCALE.set(old);
    NEW_W.set(0);
}

#[test]
fn sort_menu_preserves_the_other_setting() {
    for id in 20..=23 {
        assert_eq!(sort_choice(id, 1, false), Some(((id - 20) as usize, false)));
    }
    assert_eq!(sort_choice(30, 2, false), Some((2, true)));
    assert_eq!(sort_choice(31, 3, true), Some((3, false)));
    assert_eq!(sort_choice(0, 0, true), None);
}
