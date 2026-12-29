//! Automatic detection: installed Steam games and emulator ROM folders.

use crate::model::{Emulator, Game, Source};
use std::path::{Path, PathBuf};

/// Steam root folder for the current OS, if installed.
pub fn steam_root() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();

    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        use winreg::RegKey;
        if let Ok(k) = RegKey::predef(HKEY_CURRENT_USER).open_subkey("Software\\Valve\\Steam") {
            if let Ok(p) = k.get_value::<String, _>("SteamPath") {
                candidates.push(PathBuf::from(p));
            }
        }
        if let Ok(k) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey("SOFTWARE\\WOW6432Node\\Valve\\Steam") {
            if let Ok(p) = k.get_value::<String, _>("InstallPath") {
                candidates.push(PathBuf::from(p));
            }
        }
        candidates.push(PathBuf::from("C:\\Program Files (x86)\\Steam"));
        candidates.push(PathBuf::from("C:\\Program Files\\Steam"));
    }

    if let Some(home) = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf()) {
        #[cfg(target_os = "macos")]
        candidates.push(home.join("Library/Application Support/Steam"));
        #[cfg(target_os = "linux")]
        {
            candidates.push(home.join(".steam/steam"));
            candidates.push(home.join(".local/share/Steam"));
        }
        let _ = &home;
    }

    candidates.into_iter().find(|p| p.join("steamapps").is_dir())
}

/// Minimal VDF/ACF reader: returns every `"key" "value"` pair, in order.
fn vdf_pairs(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut tokens = Vec::new();
        let mut cur = String::new();
        let mut in_q = false;
        let mut chars = line.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' if in_q => {
                    tokens.push(std::mem::take(&mut cur));
                    in_q = false;
                }
                '"' => in_q = true,
                '\\' if in_q => {
                    if let Some(n) = chars.next() {
                        cur.push(n);
                    }
                }
                _ if in_q => cur.push(c),
                _ => {}
            }
        }
        if tokens.len() >= 2 {
            out.push((tokens[0].to_lowercase(), tokens[1].clone()));
        }
    }
    out
}

const IGNORED: &[&str] = &["redistributable", "steam linux runtime", "proton", "steamworks", "steamvr"];

pub fn scan_steam() -> Vec<Game> {
    let Some(root) = steam_root() else { return Vec::new() };
    let mut libs = vec![root.clone()];
    if let Ok(text) = std::fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) {
        for (k, v) in vdf_pairs(&text) {
            if k == "path" {
                let p = PathBuf::from(v);
                if !libs.contains(&p) {
                    libs.push(p);
                }
            }
        }
    }

    let mut games = Vec::new();
    for lib in libs {
        let Ok(entries) = std::fs::read_dir(lib.join("steamapps")) else { continue };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(e.path()) else { continue };
            let pairs = vdf_pairs(&text);
            let get = |key: &str| pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
            let (Some(id), Some(title)) = (get("appid").and_then(|s| s.parse::<u32>().ok()), get("name")) else { continue };
            let low = title.to_lowercase();
            if id == 228980 || IGNORED.iter().any(|w| low.contains(w)) {
                continue;
            }
            if games.iter().any(|g: &Game| g.id == format!("steam:{id}")) {
                continue;
            }
            games.push(Game {
                id: format!("steam:{id}"),
                name: title,
                source: Source::Steam { app_id: id },
                cover: None,
                favorite: false,
                hidden: false,
                last_played: None,
                detected: true,
            });
        }
    }
    games
}

/// Turns "Super Game (EU) [0100ABC][v0].nsp" into "Super Game".
pub fn clean_rom_name(path: &Path) -> String {
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let mut out = String::new();
    let mut depth = 0i32;
    for c in stem.chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = (depth - 1).max(0),
            '_' if depth == 0 => out.push(' '),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    let cleaned = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.is_empty() { stem } else { cleaned }
}

fn walk(dir: &Path, exts: &[String], depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            // A macOS bundle or a folder-game counts as a ROM if its extension matches.
            if matches_ext(&p, exts) {
                out.push(p);
            } else if depth > 0 {
                walk(&p, exts, depth - 1, out);
            }
        } else if matches_ext(&p, exts) {
            out.push(p);
        }
    }
}

fn matches_ext(p: &Path, exts: &[String]) -> bool {
    p.extension().map(|e| exts.contains(&e.to_string_lossy().to_lowercase())).unwrap_or(false)
}

pub fn scan_emulator(emu: &Emulator) -> Vec<Game> {
    let exts = emu.extension_list();
    if exts.is_empty() {
        return Vec::new();
    }
    let mut roms = Vec::new();
    for d in &emu.rom_dirs {
        walk(d, &exts, 3, &mut roms);
    }
    roms.sort();
    roms.into_iter()
        .map(|rom| Game {
            id: format!("emu:{}:{}", emu.id, rom.display()),
            name: clean_rom_name(&rom),
            source: Source::Emulator { emulator_id: emu.id.clone(), rom },
            cover: None,
            favorite: false,
            hidden: false,
            last_played: None,
            detected: true,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vdf() {
        let t = "\"AppState\"\n{\n\t\"appid\"\t\t\"620\"\n\t\"name\"\t\t\"Portal 2\"\n}";
        let p = vdf_pairs(t);
        assert_eq!(p, vec![("appid".into(), "620".into()), ("name".into(), "Portal 2".into())]);
    }

    #[test]
    fn rom_name() {
        assert_eq!(clean_rom_name(Path::new("/x/Super_Game (EU) [0100ABC][v0].nsp")), "Super Game");
        assert_eq!(clean_rom_name(Path::new("Zelda.xci")), "Zelda");
    }
}
