//! Starts games: Steam URIs, emulators (with optional player profile) and executables.

use crate::model::{Game, Library, Profile, Source};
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

fn substitute(tokens: Vec<String>, rom: &Path, profile: Option<&Profile>) -> Vec<String> {
    let rom_s = rom.to_string_lossy();
    let rom_dir = rom.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    let prof = profile.map(|p| p.value().to_string()).unwrap_or_default();
    tokens
        .into_iter()
        .map(|t| t.replace("{rom}", &rom_s).replace("{rom_dir}", &rom_dir).replace("{profile}", &prof))
        .collect()
}

pub fn launch(game: &Game, lib: &Library, profile: Option<&Profile>) -> Result<(), String> {
    match &game.source {
        Source::Steam { app_id } => open_uri(&format!("steam://rungameid/{app_id}")),
        Source::Manual { exe, args } => spawn(exe, split_args(args), None),
        Source::Emulator { emulator_id, rom } => {
            let emu = lib.emulator(emulator_id).ok_or("Émulateur introuvable (supprimé ?)")?;
            if emu.exe.as_os_str().is_empty() {
                return Err(format!("Chemin de {} non configuré", emu.name));
            }
            let mut args = Vec::new();
            if profile.is_some() && !emu.profile_args.trim().is_empty() {
                args.extend(substitute(split_args(&emu.profile_args), rom, profile));
            }
            let tpl = if emu.args.trim().is_empty() { "{rom}" } else { emu.args.as_str() };
            args.extend(substitute(split_args(tpl), rom, profile));
            spawn(&emu.exe, args, profile.map(|p| p.value().to_string()))
        }
    }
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

fn spawn(exe: &Path, args: Vec<String>, profile: Option<String>) -> Result<(), String> {
    let bin = resolve_exe(exe);
    if !bin.exists() {
        return Err(format!("Introuvable : {}", exe.display()));
    }
    let mut cmd = Command::new(&bin);
    cmd.args(&args);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    if let Some(p) = profile {
        cmd.env("GAMELIB_PROFILE", p);
    }
    cmd.spawn().map(|_| ()).map_err(|e| format!("{}: {e}", bin.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split() {
        assert_eq!(split_args(r#"-f --user "Mon Profil" {rom}"#), vec!["-f", "--user", "Mon Profil", "{rom}"]);
        assert_eq!(split_args(""), Vec::<String>::new());
    }

    #[test]
    fn subst() {
        let p = Profile { name: "Rudy".into(), value: String::new() };
        let r = substitute(split_args("--profile {profile} {rom}"), Path::new("/g/a b.nsp"), Some(&p));
        assert_eq!(r, vec!["--profile", "Rudy", "/g/a b.nsp"]);
    }
}
