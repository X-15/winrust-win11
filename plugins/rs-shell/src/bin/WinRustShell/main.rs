//! Per-user shell with explicit trial, promotion and failed-start fallback.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod trial;
mod session;
use std::{path::{Path, PathBuf}, process::{Child, Command}, thread, time::{Duration, Instant}};
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND},
    System::Threading::CreateMutexW,
    UI::WindowsAndMessaging::*,
};
use winrust_common::{launch, policy, proc, reg, settings, t};
use trial::{Action, Health};

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
fn window(class: &str, title: Option<&str>) -> HWND {
    let name = title.map(wide);
    unsafe { FindWindowW(wide(class).as_ptr(), name.as_ref().map_or(std::ptr::null(), |s| s.as_ptr())) }
}

fn responsive(h: HWND, pid: u32) -> bool {
    let mut owner = 0;
    unsafe {
        !h.is_null() && GetWindowThreadProcessId(h, &mut owner) != 0 && owner == pid
            && SendMessageTimeoutW(h, WM_NULL, 0, 0, SMTO_ABORTIFHUNG | SMTO_BLOCK, 300, std::ptr::null_mut()) != 0
    }
}

fn visible_and_ready(h: HWND, pid: u32) -> bool {
    !h.is_null() && unsafe { IsWindowVisible(h) != 0 } && responsive(h, pid)
}

// Another folder can open in front of This PC during sign-in. Test our
// own window even when a different process has the first matching class.
fn owned_window(class: &str, pid: u32) -> HWND {
    let name = wide(class);
    let mut previous = std::ptr::null_mut();
    for _ in 0..1024 {
        let mut owner = 0;
        unsafe {
            let h = FindWindowExW(std::ptr::null_mut(), previous, name.as_ptr(), std::ptr::null());
            if h.is_null() || h == previous { break; }
            if GetWindowThreadProcessId(h, &mut owner) != 0 && owner == pid { return h; }
            previous = h;
        }
    }
    std::ptr::null_mut()
}

fn report(message: &str) {
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(message).as_ptr(), wide("WinRust Win11").as_ptr(), MB_ICONWARNING | MB_OK | MB_TOPMOST); }
}

fn rescue() {
    report(t!("Оболочка остановлена. Сохраните работу и выйдите из системы через Ctrl+Alt+Del. При следующем входе запустится Проводник.",
        "The custom shell stopped. Save your work and sign out using Ctrl+Alt+Del. Windows Explorer will start at the next sign-in.",
        zh: "自定义外壳已停止。请保存工作并按 Ctrl+Alt+Del 注销。下次登录时将启动 Windows 文件资源管理器。", tw: "自訂殼層已停止。請儲存工作並按 Ctrl+Alt+Del 登出。下次登入時將啟動 Windows 檔案總管。", de: "Die benutzerdefinierte Shell wurde beendet. Speichern Sie Ihre Arbeit und melden Sie sich mit Strg+Alt+Entf ab. Beim nächsten Anmelden startet Windows-Explorer."));
}

fn windows() {
    if settings::explorer_shell() { return; }
    if Command::new(launch::system_program("explorer.exe")).spawn().is_ok() {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(20) {
            if settings::explorer_ready() || unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 } { return; }
            thread::sleep(Duration::from_millis(250));
        }
    }
    report(t!("Не удалось подтвердить запуск Проводника. Откройте диспетчер задач через Ctrl+Alt+Del.",
        "Windows Explorer did not report a working taskbar. Use Ctrl+Alt+Del to open Task Manager and run WinRustRecovery.exe.",
        zh: "Windows 文件资源管理器的任务栏尚未就绪。请按 Ctrl+Alt+Del 打开任务管理器并运行 WinRustRecovery.exe。", tw: "Windows 檔案總管的工作列未就緒。請按 Ctrl+Alt+Del 開啟工作管理員並執行 WinRustRecovery.exe。", de: "Keine funktionierende Windows-Taskleiste erkannt. Öffnen Sie den Task-Manager über Strg+Alt+Entf und starten Sie WinRustRecovery.exe."));
}

fn component(path: &Path, args: &[&str]) -> Option<Child> {
    Command::new(path).args(args).env("WINRUST_PRIMARY_TRIAL", "1").current_dir(path.parent()?).spawn().ok()
}

struct Part {
    exe: PathBuf,
    args: &'static [&'static str],
    class: &'static str,
    child: Child,
    health: Health,
}

impl Part {
    fn new(exe: PathBuf, args: &'static [&'static str], class: &'static str) -> Option<Self> {
        let child = component(&exe, args)?;
        Some(Self { exe, args, class, child, health: Health::default() })
    }

    fn poll(&mut self, time: Duration) -> Action {
        let ending = unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 };
        let Ok(exit) = self.child.try_wait() else { return Action::Rescue };
        let pid = self.child.id();
        let ready = exit.is_none() && {
            let h = owned_window(self.class, pid);
            // An auto-hidden bar may intentionally be invisible.
            if self.class == "Progman" { visible_and_ready(h, pid) } else { responsive(h, pid) }
        };
        match self.health.tick(time, exit.is_none(), ready, ending) {
            Action::Restart => match component(&self.exe, self.args) {
                Some(next) => { self.child = next; Action::Wait }
                None => Action::Rescue,
            },
            other => other,
        }
    }
}

fn desktop() -> HWND { window("Progman", Some("rs-desktop")) }
fn bar() -> HWND { window("topbar", None) }

fn run_session(dir: &Path, session: session::Session) {
    let start = Instant::now();
    let Some(mut desk) = Part::new(dir.join("rust-explorer.exe"), &["--desktop"], "Progman") else { return windows() };
    let Some(mut taskbar) = Part::new(dir.join("topbar.exe"), &[], "topbar") else { return session.fail() };
    let mut tested = false;
    let mut confirmed = false;
    let mut healthy_since = None;
    let mut browser: Option<Child> = None;
    loop {
        if unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 } { return; }
        let mut ready = true;
        for part in [&mut desk, &mut taskbar] {
            match part.poll(start.elapsed()) {
                Action::Running => {}
                Action::Wait => ready = false,
                Action::Stop => return,
                _ => return session.fail(),
            }
        }
        if !tested {
            if start.elapsed() >= Duration::from_secs(20) { return session.fail(); }
            if let Some(files) = &mut browser {
                if unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 } { return; }
                if !matches!(files.try_wait(), Ok(None)) { return session.fail(); }
                if ready && visible_and_ready(owned_window("RustExplorer", files.id()), files.id()) {
                    tested = true;
                    browser = None;
                }
            } else if ready {
                // Some Windows builds provide a separate immersive shell.
                // Let Windows handle its own startup. Never replay Run entries.
                if unsafe { GetShellWindow().is_null() } {
                    let runtime = launch::system_program("ShellAppRuntime.exe");
                    if Path::new(&runtime).is_file() { let _ = Command::new(runtime).spawn(); }
                }
                if session.persistent {
                    tested = true;
                    continue;
                }
                browser = component(&desk.exe, &["--new-window", "shell:MyComputerFolder"]);
                if browser.is_none() { return session.fail(); }
            }
        }
        if tested && !confirmed {
            if !ready {
                healthy_since = None;
            } else if healthy_since.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(30) {
                if !session.confirm() { return session.fail(); }
                confirmed = true;
            }
        }
        thread::sleep(Duration::from_millis(if tested { 1500 } else { 350 }));
    }
}

fn main() {
    let dir = policy::preview_dir();
    if std::env::args_os().len() != 1 || !std::env::current_exe().is_ok_and(|p|
        p.as_os_str().eq_ignore_ascii_case(dir.join("WinRustShell.exe").as_os_str())) { return; }
    if proc::elevated() {
        report(t!("Требуется обычная учетная запись. Верните стандартную оболочку из другой учетной записи.",
            "The preview requires normal user rights. Restore Windows from the separate administrator account.",
            zh: "试用需要普通用户权限。请使用另一个管理员账户还原 Windows。", tw: "試用需要一般使用者權限。請用另一個系統管理員帳戶還原 Windows。", de: "Für die Vorschau sind normale Benutzerrechte erforderlich. Stellen Sie Windows über das separate Administratorkonto wieder her."));
        return;
    }
    // Keep the handle open until process exit. Never race a second trial in this session.
    unsafe {
        let lock = CreateMutexW(std::ptr::null(), 0, wide("Local\\WinRustWin11Preview").as_ptr());
        if lock.is_null() { return windows(); }
        if GetLastError() == ERROR_ALREADY_EXISTS { return; }
    }
    if settings::explorer_shell() || !desktop().is_null() || !bar().is_null() { return; }
    let root = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
        .filter(|p| p.is_absolute()).map(|p| p.join("WinRust Win11"));
    let Some(session) = root.and_then(|p| session::Session::begin(p, &dir)) else { return windows() };
    if !policy::preview_policy()
        || reg::exists(r"HKCU\Software\Microsoft\Windows NT\CurrentVersion\Winlogon", Some("Shell"))
        || reg::exists(r"HKLM\SOFTWARE\Microsoft\PolicyManager\current\device\WindowsLogon", Some("OverrideShellProgram"))
        || reg::get_dword(r"HKCU\Software\rs-shell", "NativeDesktop") == Some(1)
        || reg::get_dword(r"HKCU\Software\rs-shell", "ReplaceExplorer") == Some(1)
        || policy::read_shell_policy().no_set_taskbar
        || !session.verified(&dir) {
        return windows();
    }
    run_session(&dir, session);
}

#[test]
fn health_checks_require_the_window_of_the_expected_process() {
    use windows_sys::core::w;
    unsafe {
        let h = CreateWindowExW(0, w!("STATIC"), w!("WinRust health test"), WS_POPUP,
            0, 0, 1, 1, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null());
        assert!(!h.is_null());
        assert_eq!(owned_window("STATIC", std::process::id()), h);
        assert!(owned_window("STATIC", 0).is_null());
        assert!(responsive(h, std::process::id()));
        assert!(!visible_and_ready(h, std::process::id()));
        assert!(!responsive(h, 0));
        DestroyWindow(h);
        assert!(!responsive(h, std::process::id()));
    }
}
