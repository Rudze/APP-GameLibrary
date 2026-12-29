//! Computer actions (sleep, restart, shut down), start at login, and wake / unlock detection.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Power {
    Sleep,
    Restart,
    Shutdown,
}

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    Command::new(program).args(args).spawn().map(|_| ()).map_err(|e| format!("{program}: {e}"))
}

pub fn power(action: Power) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        match action {
            Power::Sleep => run("pmset", &["sleepnow"]),
            Power::Restart => run("osascript", &["-e", "tell application \"System Events\" to restart"]),
            Power::Shutdown => run("osascript", &["-e", "tell application \"System Events\" to shut down"]),
        }
    }
    #[cfg(windows)]
    {
        match action {
            Power::Sleep => {
                // SAFETY: plain Win32 call. FALSE = sleep (not hibernate).
                let ok = unsafe { windows_sys::Win32::System::Power::SetSuspendState(0, 0, 0) };
                if ok != 0 { Ok(()) } else { Err("mise en veille refusée par Windows".into()) }
            }
            Power::Restart => run("shutdown", &["/r", "/t", "0"]),
            Power::Shutdown => run("shutdown", &["/s", "/t", "0"]),
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        match action {
            Power::Sleep => run("systemctl", &["suspend"]),
            Power::Restart => run("systemctl", &["reboot"]),
            Power::Shutdown => run("systemctl", &["poweroff"]),
        }
    }
}

/// Path to start: the AppImage when running from one, else this executable.
fn self_path() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from).or_else(|| std::env::current_exe().ok())
}

/// Starts the app when the user logs in (LaunchAgent / Run key / XDG autostart).
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let exe = self_path().ok_or("chemin de l'app introuvable")?;
    #[cfg(target_os = "macos")]
    {
        let home = directories::BaseDirs::new().ok_or("dossier perso introuvable")?.home_dir().to_path_buf();
        let file = home.join("Library/LaunchAgents/com.rudze.gamelibrary.plist");
        if !enabled {
            let _ = std::fs::remove_file(&file);
            return Ok(());
        }
        let exe = exe.display().to_string().replace('&', "&amp;").replace('<', "&lt;");
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>com.rudze.gamelibrary</string>
  <key>ProgramArguments</key><array><string>{exe}</string></array>
  <key>RunAtLoad</key><true/>
</dict>
</plist>
"#
        );
        std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(file, plist).map_err(|e| e.to_string())
    }
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Run")
            .map_err(|e| e.to_string())?;
        if enabled {
            key.set_value("GameLibrary", &format!("\"{}\"", exe.display())).map_err(|e| e.to_string())
        } else {
            let _ = key.delete_value("GameLibrary");
            Ok(())
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let dir = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| directories::BaseDirs::new().map(|b| b.home_dir().join(".config")))
            .ok_or("dossier de config introuvable")?
            .join("autostart");
        let file = dir.join("game-library.desktop");
        if !enabled {
            let _ = std::fs::remove_file(&file);
            return Ok(());
        }
        let desktop = format!(
            "[Desktop Entry]\nType=Application\nName=Game Library\nExec=\"{}\"\nIcon=game-library\nX-GNOME-Autostart-enabled=true\n",
            exe.display()
        );
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        std::fs::write(file, desktop).map_err(|e| e.to_string())
    }
}

/// Is the session locked? `None` when it can't be known.
fn is_locked() -> Option<bool> {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::{c_char, c_void};
        #[link(name = "CoreGraphics", kind = "framework")]
        extern "C" {
            fn CGSessionCopyCurrentDictionary() -> *const c_void;
        }
        #[link(name = "CoreFoundation", kind = "framework")]
        extern "C" {
            fn CFDictionaryGetValue(dict: *const c_void, key: *const c_void) -> *const c_void;
            fn CFStringCreateWithCString(alloc: *const c_void, s: *const c_char, encoding: u32) -> *const c_void;
            fn CFRelease(obj: *const c_void);
            static kCFBooleanTrue: *const c_void;
        }
        // SAFETY: CoreFoundation calls; every object we create or copy is released.
        unsafe {
            let dict = CGSessionCopyCurrentDictionary();
            if dict.is_null() {
                return None;
            }
            let key = CFStringCreateWithCString(std::ptr::null(), c"CGSSessionScreenIsLocked".as_ptr(), 0x0800_0100);
            let value = CFDictionaryGetValue(dict, key);
            let locked = !value.is_null() && value == kCFBooleanTrue;
            CFRelease(key);
            CFRelease(dict);
            Some(locked)
        }
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::StationsAndDesktops::{CloseDesktop, OpenInputDesktop, DESKTOP_SWITCHDESKTOP};
        // The input desktop can't be opened while the lock screen is shown.
        // SAFETY: plain Win32 calls, the handle is closed.
        unsafe {
            let desk = OpenInputDesktop(0, 0, DESKTOP_SWITCHDESKTOP);
            if desk.is_null() {
                return Some(true);
            }
            CloseDesktop(desk);
            Some(false)
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let id = std::env::var("XDG_SESSION_ID").ok()?;
        let out = Command::new("loginctl").args(["show-session", &id, "-p", "LockedHint", "--value"]).output().ok()?;
        Some(String::from_utf8_lossy(&out.stdout).trim() == "yes")
    }
}

/// Sets `flag` (and wakes the UI) when the computer comes back from sleep or is unlocked.
/// Sleep is seen as a jump of the wall clock: this thread doesn't run while the computer sleeps.
pub fn watch_resume(ctx: eframe::egui::Context, flag: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let tick = Duration::from_secs(2);
        let mut last = SystemTime::now();
        let mut was_locked = is_locked().unwrap_or(false);
        loop {
            std::thread::sleep(tick);
            let now = SystemTime::now();
            let slept = now.duration_since(last).map(|d| d > Duration::from_secs(30)).unwrap_or(false);
            last = now;
            let locked = is_locked().unwrap_or(false);
            let unlocked = was_locked && !locked;
            was_locked = locked;
            if (slept && !locked) || unlocked {
                flag.store(true, Ordering::SeqCst);
                ctx.request_repaint();
            }
            // Woke up on the lock screen: wait for the unlock.
            if slept && locked {
                was_locked = true;
            }
        }
    });
}

/// Lets the program about to be started take the focus. Call it before starting the game.
pub fn allow_focus() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};
        // SAFETY: plain Win32 call.
        unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    }
}

/// Brings the window of the game that was just started to the front, as soon as it opens.
/// Does nothing if the user went to another program meanwhile.
#[cfg_attr(not(windows), allow(unused_variables))]
pub fn focus_game(pid: u32) {
    #[cfg(windows)]
    std::thread::spawn(move || {
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};
        for _ in 0..150 {
            std::thread::sleep(Duration::from_millis(200));
            // SAFETY: plain Win32 calls; an old window handle only makes them fail.
            unsafe {
                let front = window_pid(GetForegroundWindow());
                if front == pid {
                    return;
                }
                if front == std::process::id() {
                    if let Some(window) = main_window(pid) {
                        SetForegroundWindow(window);
                    }
                }
            }
        }
    });
}

#[cfg(windows)]
fn window_pid(window: windows_sys::Win32::Foundation::HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: plain Win32 call, `pid` stays 0 if the window doesn't exist.
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(window, &mut pid) };
    pid
}

/// First visible top-level window of a process.
#[cfg(windows)]
fn main_window(pid: u32) -> Option<windows_sys::Win32::Foundation::HWND> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindow, IsWindowVisible, GW_OWNER};
    struct Search {
        pid: u32,
        found: Option<HWND>,
    }
    unsafe extern "system" fn check(window: HWND, param: LPARAM) -> BOOL {
        let search = &mut *(param as *mut Search);
        if window_pid(window) == search.pid && IsWindowVisible(window) != 0 && GetWindow(window, GW_OWNER).is_null() {
            search.found = Some(window);
            return 0;
        }
        1
    }
    let mut search = Search { pid, found: None };
    // SAFETY: `search` outlives the call, which runs `check` on this thread.
    unsafe { EnumWindows(Some(check), &mut search as *mut Search as LPARAM) };
    search.found
}

/// Is this program running? An error means it can't be known.
pub fn is_running(exe: &std::path::Path) -> Result<bool, String> {
    let name = exe.file_name().and_then(|n| n.to_str()).ok_or("programme inconnu")?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let out = Command::new("tasklist")
            .args(["/NH", "/FO", "CSV", "/FI", &format!("IMAGENAME eq {name}")])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("tasklist: {e}"))?;
        if !out.status.success() {
            return Err("programmes ouverts inconnus".into());
        }
        Ok(String::from_utf8_lossy(&out.stdout).to_lowercase().contains(&format!("\"{}\"", name.to_lowercase())))
    }
    #[cfg(not(windows))]
    {
        // `Eglantine.app` runs `eglantine`.
        let out = Command::new("pgrep").args(["-ix", name.trim_end_matches(".app")]).output().map_err(|e| format!("pgrep: {e}"))?;
        match out.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err("programmes ouverts inconnus".into()),
        }
    }
}
