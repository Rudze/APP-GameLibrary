//! Search for installed games: Steam, and the games the emulators know about.

use crate::eglantine::{self, Dirs, FolderKind};
use crate::model::{Game, Source, Emulator};
use crate::nca::{self, HeaderKey};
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
                icon: None,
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

fn has_ext(p: &Path, exts: &[&str]) -> bool {
    p.extension().map(|e| exts.contains(&e.to_string_lossy().to_lowercase().as_str())).unwrap_or(false)
}

pub fn walk(dir: &Path, exts: &[&str], depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            if depth > 0 {
                walk(&p, exts, depth - 1, out);
            }
        } else if has_ext(&p, exts) {
            out.push(p);
        }
    }
}

/// True if the file name says it is an update or a DLC: "[UPD]", "[DLC]" or a title id like
/// "[0100ABC012345800]" (base games end with 000).
fn named_as_addon(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    name.split(['[', ']', '(', ')']).any(|tag| {
        matches!(tag, "upd" | "update" | "dlc")
            || (tag.len() == 16 && u64::from_str_radix(tag, 16).is_ok_and(|id| id & 0xFFF != 0))
    })
}

/// The games an emulator shows: its games folders and the games installed in it.
/// Updates and DLC are left out. Names and icons come from its own cache when it has them.
pub fn scan_emulator(emulator: Emulator, dirs: &Dirs) -> Vec<Game> {
    let key = HeaderKey::load(&dirs.data);
    let config = std::fs::read_to_string(&dirs.config_file).unwrap_or_default();
    let mut out: Vec<Game> = Vec::new();
    for folder in eglantine::game_folders(&config, dirs) {
        let mut files = Vec::new();
        let (exts, depth): (&[&str], u32) = match folder.kind {
            FolderKind::Games { deep: true } => (eglantine::EXTENSIONS, 16),
            FolderKind::Games { deep: false } => (eglantine::EXTENSIONS, 0),
            FolderKind::Installed => (&["nca"], 1),
        };
        walk(&folder.path, exts, depth, &mut files);
        files.sort();
        // Picture of the game an emulator was delivered with.
        let picture = match (&dirs.app, files.as_slice()) {
            (Some(app), [_]) if folder.path == app.join("games") => Some(app.join("icon.ico")).filter(|p| p.is_file()),
            _ => None,
        };
        for rom in files {
            let ids = key.as_ref().and_then(|k| nca::games(&rom, k));
            let id = match (&ids, &folder.kind) {
                (Some(ids), _) if ids.is_empty() => continue,
                (Some(ids), _) => Some(ids[0]),
                // Installed content that can't be identified: nothing useful to show.
                (None, FolderKind::Installed) => continue,
                (None, _) if named_as_addon(&rom) => continue,
                (None, _) => None,
            };
            // Only its name and size can tell that an unidentified file is a copy of another one.
            if id.is_none() && out.iter().any(|g| g.source.emulated().is_some_and(|(_, other)| same_file(other, &rom))) {
                continue;
            }
            let mut game = emulated_game(emulator, rom, id, &folder.kind, &dirs.cache);
            game.icon = game.icon.or_else(|| picture.clone());
            if !out.iter().any(|g| g.id == game.id) {
                out.push(game);
            }
        }
    }
    out
}

fn same_file(a: &Path, b: &Path) -> bool {
    let size = |p: &Path| p.metadata().map(|m| m.len()).ok();
    a.file_name() == b.file_name() && size(a).is_some() && size(a) == size(b)
}

fn emulated_game(emulator: Emulator, rom: PathBuf, id: Option<u64>, kind: &FolderKind, cache: &Path) -> Game {
    let cached = |ext: &str| id.map(|id| cache.join("game_list").join(format!("{id:016X}.{ext}")));
    let name = cached("appname.txt")
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| match (kind, id) {
            (FolderKind::Installed, Some(id)) => format!("{id:016X}"),
            _ => clean_rom_name(&rom),
        });
    let icon = cached("jpeg").filter(|p| p.metadata().is_ok_and(|m| m.len() > 0));
    Game {
        id: emulator.prefix().to_string() + &id.map(|id| format!("{id:016X}")).unwrap_or_else(|| rom.display().to_string()),
        name,
        source: emulator.source(rom),
        cover: None,
        icon,
        hidden: false,
        last_played: None,
        detected: true,
    }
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

    #[test]
    fn addon_names() {
        assert!(named_as_addon(Path::new("Game v2.0.8[01006F8002326800][1966080][UPD].nsp")));
        assert!(named_as_addon(Path::new("Game [0100ABF008969001].nsp")));
        assert!(!named_as_addon(Path::new("Game [0100ABF008968000][v0].nsp")));
        assert!(!named_as_addon(Path::new("Update Wars.nsp")));
    }

    #[test]
    fn emulator_games() {
        use crate::nca::tests::{archive, nca, KEY_HEX};
        let root = std::env::temp_dir().join("gamelib-test-scan");
        let _ = std::fs::remove_dir_all(&root);
        let write = |p: &str, bytes: &[u8]| {
            let p = root.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, bytes).unwrap();
        };
        let (a, b) = (0x0100_0000_0001_2000, 0x0100_0000_0002_4000);
        write("keys/prod.keys", format!("other = 00\nheader_key = {KEY_HEX}\n").as_bytes());
        write("roms/a/Game A.nsp", &archive(b"PFS0", &[("a.nca", nca(a, 0, false))]));
        write("roms/a/Game A patch.nsp", &archive(b"PFS0", &[("a.nca", nca(a, 0, true))]));
        write("nand/user/Contents/registered/00.nca", &nca(b, 0, false));
        write("nand/user/Contents/registered/01.nca", &nca(b, 2, false));
        write("nand/user/Contents/registered/02.nca", &nca(b, 0, true));
        write("cache/game_list/0100000000024000.appname.txt", "Épée".as_bytes());
        write("cache/game_list/0100000000024000.jpeg", b"x");
        let config = format!("[UI]\nPaths\\gamedirs\\1\\path=UserNAND\nPaths\\gamedirs\\2\\path={}\nPaths\\gamedirs\\2\\deep_scan=true\nPaths\\gamedirs\\size=2\n", root.join("roms").display());
        write("config.ini", config.as_bytes());
        let games = scan_emulator(Emulator::Eglantine, &Dirs { config_file: root.join("config.ini"), cache: root.join("cache"), data: root.clone(), app: None });
        let names: Vec<_> = games.iter().map(|g| (g.id.as_str(), g.name.as_str(), g.icon.is_some())).collect();
        assert_eq!(names, vec![("eglantine:0100000000024000", "Épée", true), ("eglantine:0100000000012000", "Game A", false)]);
    }

    #[test]
    fn portable_emulator_games() {
        let root = std::env::temp_dir().join("gamelib-test-scan-portable");
        let _ = std::fs::remove_dir_all(&root);
        let write = |p: &str, bytes: &[u8]| {
            let p = root.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, bytes).unwrap();
        };
        write("new/games/Game.nup", b"same");
        write("new/icon.ico", b"x");
        write("old/Game.nup", b"same");
        write("old/Other.nup", b"other");
        write("config.ini", format!("Paths\\gamedirs\\size=1\nPaths\\gamedirs\\1\\path={}\n", root.join("old").display()).as_bytes());
        let app = root.join("new");
        let games = scan_emulator(Emulator::Lichii, &Dirs { config_file: root.join("config.ini"), cache: root.join("cache"), data: app.join("user"), app: Some(app.clone()) });
        let got: Vec<_> = games.iter().map(|g| (g.name.as_str(), g.source.clone(), g.icon.clone())).collect();
        assert_eq!(
            got,
            vec![
                ("Game", Source::Lichii { rom: app.join("games").join("Game.nup") }, Some(app.join("icon.ico"))),
                ("Other", Source::Lichii { rom: root.join("old").join("Other.nup") }, None),
            ]
        );
        assert!(games.iter().all(|g| g.id.starts_with("lichii:")));
    }
}
