//! Starts games: Steam URIs, Riot Client, emulators (with an optional user) and executables. Opens Discord too.

use crate::model::{Emulator, Game, Library, Source};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Shell-like split that keeps quoted parts together: `-a "my file"` -> ["-a", "my file"].
pub fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut has = false;
    for c in s.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => cur.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                has = true;
            }
            (None, c) if c.is_whitespace() => {
                if has || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            (None, c) => cur.push(c),
        }
    }
    if has || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Arguments of Eglantine and Lichii: `[-f] [-u <user index>] -g <game>`.
pub fn emulator_args(rom: &Path, fullscreen: bool, user: Option<usize>) -> Vec<String> {
    let mut a = Vec::new();
    if fullscreen {
        a.push("-f".to_string());
    }
    if let Some(u) = user {
        a.push("-u".into());
        a.push(u.to_string());
    }
    a.push("-g".into());
    a.push(rom.to_string_lossy().to_string());
    a
}

/// Returns the process id of the game, when it is started directly (not through Steam or Riot).
pub fn launch(game: &Game, lib: &Library, user: Option<usize>) -> Result<Option<u32>, String> {
    match &game.source {
        Source::Steam { app_id } => open_uri(&format!("steam://rungameid/{app_id}")).map(|_| None),
        Source::Riot { product, patchline } => {
            let client = crate::riot::client().ok_or("Le client Riot n'est pas installé")?;
            spawn(&client, crate::riot::launch_args(product, patchline)).map(|_| None)
        }
        Source::Manual { exe, args } => spawn(exe, split_args(args)).map(Some),
        Source::Eglantine { rom } => emulate(Emulator::Eglantine, rom, lib, user).map(Some),
        Source::Lichii { rom } => emulate(Emulator::Lichii, rom, lib, user).map(Some),
        Source::FullDex { rom } => emulate(Emulator::FullDex, rom, lib, user).map(Some),
    }
}

fn emulate(emulator: Emulator, rom: &Path, lib: &Library, user: Option<usize>) -> Result<u32, String> {
    let settings = lib.emulator(emulator);
    if !settings.enabled() {
        return Err(format!("{} n'est pas configuré (Réglages)", emulator.name()));
    }
    let args = match emulator {
        Emulator::FullDex => crate::fulldex::launch_args(rom),
        Emulator::Eglantine | Emulator::Lichii => emulator_args(rom, settings.fullscreen, user),
    };
    spawn(&settings.exe, args)
}

/// Opens Discord, or brings it to the front if it is already running.
pub fn discord() -> Result<(), String> {
    #[cfg(windows)]
    {
        // The program Discord registers for its own links: `"C:\...\Discord.exe" --url -- "%1"`.
        let command: Option<String> = winreg::RegKey::predef(winreg::enums::HKEY_CLASSES_ROOT)
            .open_subkey(r"discord\shell\open\command")
            .and_then(|k| k.get_value(""))
            .ok();
        let exe = command.and_then(|c| split_args(&c).into_iter().next()).map(PathBuf::from).filter(|p| p.is_file());
        spawn(&exe.ok_or("Discord n'est pas installé")?, Vec::new()).map(|_| ())
    }
    #[cfg(not(windows))]
    open_uri("discord://")
}

fn open_uri(uri: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = Command::new("open");
        c.arg(uri);
        c
    };
    #[cfg(windows)]
    let mut cmd = {
        let mut c = Command::new("cmd");
        c.args(["/C", "start", "", uri]);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut c = Command::new("xdg-open");
        c.arg(uri);
        c
    };
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// On macOS, `Foo.app` is a folder: find the real binary in Contents/MacOS.
fn resolve_exe(exe: &Path) -> PathBuf {
    if exe.extension().map(|e| e == "app").unwrap_or(false) {
        let macos = exe.join("Contents/MacOS");
        if let Some(stem) = exe.file_stem() {
            let p = macos.join(stem);
            if p.is_file() {
                return p;
            }
        }
        if let Ok(rd) = std::fs::read_dir(&macos) {
            if let Some(p) = rd.flatten().map(|e| e.path()).find(|p| p.is_file()) {
                return p;
            }
        }
    }
    exe.to_path_buf()
}

fn spawn(exe: &Path, args: Vec<String>) -> Result<u32, String> {
    let bin = resolve_exe(exe);
    if !bin.exists() {
        return Err(format!("Introuvable : {}", exe.display()));
    }
    let mut cmd = Command::new(&bin);
    cmd.args(&args);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    cmd.spawn().map(|c| c.id()).map_err(|e| format!("{}: {e}", bin.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split() {
        assert_eq!(split_args(r#"-f --user "Mon Profil" x"#), vec!["-f", "--user", "Mon Profil", "x"]);
        assert_eq!(split_args(""), Vec::<String>::new());
    }

    #[test]
    fn eglantine() {
        assert_eq!(emulator_args(Path::new("/g/a b.nsp"), true, Some(1)), vec!["-f", "-u", "1", "-g", "/g/a b.nsp"]);
        assert_eq!(emulator_args(Path::new("/g/a.xci"), false, None), vec!["-g", "/g/a.xci"]);
    }
}
