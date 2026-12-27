//! Portable, normal-user emergency exit for the preview. Never remove an
//! administrator's policy or interrupt a desktop already on screen.
#![cfg_attr(not(test), windows_subsystem = "windows")]

use std::{io::ErrorKind, path::PathBuf, process::Command};
use windows_sys::{core::w, Win32::UI::WindowsAndMessaging::*};
use winrust_common::{launch, proc, settings, t};

fn cancel() -> bool {
    let Some(dir) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(|p| p.is_absolute()) else { return false };
    cancel_at(&dir.join("WinRust Win11"))
}

fn cancel_at(root: &std::path::Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    match root.symlink_metadata() {
        Err(e) => return e.kind() == ErrorKind::NotFound,
        Ok(m) if !m.is_dir() || m.file_attributes() & 0x400 != 0 => return false,
        _ => {}
    }
    let mut ok = true;
    for name in ["trial.once", "starting", "enabled", "passed"] {
        if let Err(e) = std::fs::remove_file(root.join(name)) {
            ok &= e.kind() == ErrorKind::NotFound;
        }
    }
    ok
}

#[test]
fn cancelling_is_idempotent_and_preserves_neighbours() {
    let dir = std::env::temp_dir().join(format!("winrust-rescue-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("trial.once"), b"winrust-preview-v1").unwrap();
    for name in ["starting", "enabled", "passed"] { std::fs::write(dir.join(name), b"ok").unwrap(); }
    std::fs::write(dir.join("untouched"), b"ok").unwrap();
    assert!(cancel_at(&dir) && cancel_at(&dir));
    assert!(!dir.join("trial.once").exists());
    assert_eq!(std::fs::read(dir.join("untouched")).unwrap(), b"ok");
    std::fs::remove_file(dir.join("untouched")).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

fn recover() -> &'static str {
    if proc::elevated() || !cancel() {
        return t!("Не удалось отменить тест. Запустите восстановление без повышения прав от имени тестового пользователя.",
            "Could not cancel. Run recovery as the affected user without elevation.",
            zh: "无法取消。请使用试用账户运行恢复工具，无需提升权限。", tw: "無法取消。請用試用帳戶執行復原工具，無需提升權限。", de: "Abbruch fehlgeschlagen. Starten Sie die Wiederherstellung als Testbenutzer ohne Administratorrechte.");
    }
    if settings::explorer_shell() {
        return t!("Оболочка отключена. Политика входа не изменилась.", "Custom shell disabled. Sign-in policy is unchanged.",
            zh: "自定义外壳已禁用。登录策略未更改。", tw: "已取消試用。登入原則保持不變。", de: "Benutzerdefinierte Shell deaktiviert. Die Anmelderichtlinie bleibt unverändert.");
    }
    let active = unsafe {
        !FindWindowW(w!("Progman"), w!("rs-desktop")).is_null() || !FindWindowW(w!("topbar"), std::ptr::null()).is_null()
    };
    if !active && Command::new(launch::system_program("explorer.exe")).spawn().is_ok() {
        return t!("Запрошен запуск Проводника. Восстановите политику до следующего входа.",
            "Requested Windows Explorer. Restore the original policy before the next sign-in.",
            zh: "已请求启动 Windows 文件资源管理器。下次登录前请还原原始策略。", tw: "已要求啟動 Windows 檔案總管。下次登入前請還原原則。", de: "Windows-Explorer wurde angefordert. Stellen Sie vor der nächsten Anmeldung die ursprüngliche Richtlinie wieder her.");
    }
    t!("Оболочка отключена. Сохраните работу и выйдите из системы. Восстановите политику из другой учетной записи.",
        "Custom shell disabled. Save your work and sign out. Restore the original policy from the separate administrator account.",
        zh: "自定义外壳已禁用。请保存工作并注销，然后使用另一个管理员账户还原原始策略。", tw: "已取消試用。請儲存工作並登出，然後用另一個系統管理員帳戶還原原則。", de: "Benutzerdefinierte Shell deaktiviert. Speichern Sie Ihre Arbeit und melden Sie sich ab. Stellen Sie die Richtlinie über das separate Administratorkonto wieder her.")
}

fn main() {
    if std::env::args_os().len() != 1 { return; }
    let text: Vec<u16> = recover().encode_utf16().chain([0]).collect();
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), w!("WinRust Win11"), MB_OK | MB_TOPMOST); }
}
