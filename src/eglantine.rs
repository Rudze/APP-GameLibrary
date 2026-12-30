//! Eglantine and Lichii (Switch 2 emulators, forks of Eden / yuzu): folders, user profiles and controller config.
//!
//! - Config: `qt-config.ini` in `%APPDATA%\eglantine\config` (Windows) or `$XDG_CONFIG_HOME/eglantine`
//!   (`~/.config/eglantine` on macOS and Linux). Older builds still use Eden's `eden` folders.
//!   A `user` folder next to the app wins (portable mode). Lichii is distributed this way.
//! - Launch: `-g <game>`, `-f` fullscreen, `-u <user index>`.

use crate::model::{Emulator, EmulatorSettings};
use std::path::{Path, PathBuf};

pub const EXTENSIONS: &[&str] = &["nsp", "xci", "nro", "nca", "nso", "nsz", "xcz", "nup"];

pub struct Dirs {
    pub config_file: PathBuf,
    pub data: PathBuf,
    pub cache: PathBuf,
    /// Folder of the emulator itself, in portable mode.
    pub app: Option<PathBuf>,
}

pub fn dirs(emulator: Emulator, settings: &EmulatorSettings) -> Dirs {
    let exe = &settings.exe;
    // Portable mode: `user` folder next to the .app / .exe.
    if let Some(parent) = exe.parent().filter(|p| !p.as_os_str().is_empty()) {
        let portable = parent.join("user");
        if portable.is_dir() {
            return Dirs { config_file: portable.join("config").join("qt-config.ini"), cache: portable.join("cache"), data: portable, app: Some(parent.into()) };
        }
    }
    pick(user_dirs(&emulator.name().to_lowercase()), user_dirs("eden"))
}

/// Current folders, unless only the old ones were really used by the emulator. The config file alone
/// proves nothing (this app may have written it), but the emulator always creates `nand`.
fn pick(current: Dirs, old: Dirs) -> Dirs {
    if !current.data.join("nand").is_dir() && old.data.join("nand").is_dir() {
        old
    } else {
        current
    }
}

#[cfg(windows)]
fn user_dirs(name: &str) -> Dirs {
    let root = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default().join(name);
    Dirs { config_file: root.join("config").join("qt-config.ini"), cache: root.join("cache"), data: root, app: None }
}

#[cfg(not(windows))]
fn user_dirs(name: &str) -> Dirs {
    let home = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf()).unwrap_or_default();
    let xdg = |var: &str, default: &str| {
        std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(default))
    };
    Dirs {
        config_file: xdg("XDG_CONFIG_HOME", ".config").join(name).join("qt-config.ini"),
        data: xdg("XDG_DATA_HOME", ".local/share").join(name),
        cache: xdg("XDG_CACHE_HOME", ".cache").join(name),
        app: None,
    }
}

/// Eglantine's "raw input" setting (off by default): it changes the controller ids.
pub fn raw_input(config_file: &Path) -> bool {
    std::fs::read_to_string(config_file).unwrap_or_default().lines().any(|l| l.trim() == "enable_raw_input=true")
}

#[derive(Debug, PartialEq)]
pub enum FolderKind {
    /// Folder added in Eglantine, with or without its subfolders.
    Games { deep: bool },
    /// Games installed in the emulated console or SD card.
    Installed,
}

#[derive(Debug, PartialEq)]
pub struct GameFolder {
    pub path: PathBuf,
    pub kind: FolderKind,
}

/// Folders of Eglantine's own game list, in its order (`Paths\gamedirs` in its config).
pub fn game_folders(config: &str, dirs: &Dirs) -> Vec<GameFolder> {
    let get = |key: &str| {
        config.lines().find_map(|l| {
            let v = l.trim().strip_prefix(key)?.strip_prefix('=')?.trim();
            Some(v.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(v)).filter(|v| !v.is_empty())
        })
    };
    let storage = |key: &str, default: &str| match (get(key), &dirs.app) {
        // Portable emulators write paths relative to their folder: `user/nand`.
        (Some(path), Some(app)) => app.join(path),
        (Some(path), None) => path.into(),
        (None, _) => dirs.data.join(default),
    };
    let installed = |path: PathBuf| Some(GameFolder { path, kind: FolderKind::Installed });
    let count = get(r"Paths\gamedirs\size").and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
    // Games delivered with a portable emulator. Its config may still have the place it was moved from.
    let own = dirs.app.iter().map(|app| app.join("games")).filter(|p| p.is_dir()).map(|path| GameFolder { path, kind: FolderKind::Games { deep: true } });
    let listed = (1..=count).filter_map(|i| match get(&format!(r"Paths\gamedirs\{i}\path"))? {
            "UserNAND" => installed(storage("nand_directory", "nand").join("user/Contents/registered")),
            "SDMC" => installed(storage("sdmc_directory", "sdmc").join("Nintendo/Contents/registered")),
            // Console system files: no games.
            "SysNAND" => None,
            path => {
                let deep = get(&format!(r"Paths\gamedirs\{i}\deep_scan")) == Some("true");
                Some(GameFolder { path: path.into(), kind: FolderKind::Games { deep } })
            }
        });
    own.chain(listed).collect()
}

pub struct Profile {
    pub id: String,
    pub name: String,
    /// Picture chosen in Eglantine.
    pub picture: Option<PathBuf>,
}

/// Eglantine users, in the order used by `-u <index>`.
/// File layout (yuzu ProfileManager): 0x10 bytes header, then 8 users of 0xC8 bytes
/// (uuid 16, uuid2 16, timestamp 8, username 0x20, extra 0x80). Empty slots have a zero uuid.
/// The picture is next to it, named after the uuid: `cf1dda17-607e-1a93-48e1-cf923caadb57.jpg`.
pub fn profiles(data: &Path) -> Vec<Profile> {
    let dir = data.join("nand/system/save/8000000000000010/su/avators");
    let Ok(bytes) = std::fs::read(dir.join("profiles.dat")) else { return Vec::new() };
    let mut out = Vec::new();
    for i in 0..8 {
        let start = 0x10 + i * 0xC8;
        let Some(user) = bytes.get(start..start + 0xC8) else { break };
        if user[..16].iter().all(|b| *b == 0) {
            continue;
        }
        let raw = &user[0x28..0x48];
        let end = raw.iter().position(|b| *b == 0).unwrap_or(raw.len());
        let name = String::from_utf8_lossy(&raw[..end]).trim().to_string();
        let name = if name.is_empty() { format!("Joueur {}", out.len() + 1) } else { name };
        let id = uuid(&user[..16]);
        let picture = Some(dir.join(format!("{id}.jpg"))).filter(|p| p.is_file());
        out.push(Profile { id, name, picture });
    }
    out
}

fn uuid(bytes: &[u8]) -> String {
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    [&hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]].join("-")
}

/// Sets keys in an INI section (Qt format: `key\default=false` then `key=value`), keeping the rest.
pub fn set_ini(text: &str, section: &str, values: &[(String, String)]) -> String {
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let header = format!("[{section}]");
    let start = match lines.iter().position(|l| l.trim() == header) {
        Some(i) => i,
        None => {
            if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push(header);
            lines.len() - 1
        }
    };
    let mut end = lines[start + 1..]
        .iter()
        .position(|l| l.trim_start().starts_with('['))
        .map(|p| start + 1 + p)
        .unwrap_or(lines.len());
    // Keep a blank line before the next section.
    while end > start + 1 && lines[end - 1].trim().is_empty() {
        end -= 1;
    }
    for (k, v) in values {
        for (key, val) in [(format!("{k}\\default"), "false".to_string()), (k.clone(), v.clone())] {
            let prefix = format!("{key}=");
            match (start + 1..end).find(|&i| lines[i].starts_with(&prefix)) {
                Some(i) => lines[i] = format!("{key}={val}"),
                None => {
                    lines.insert(end, format!("{key}={val}"));
                    end += 1;
                }
            }
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Writes the players' controller mappings into Eglantine's `[Controls]` section.
/// A backup of the original file is kept the first time.
pub fn write_controls(config_file: &Path, players: &[Vec<(String, String)>]) -> Result<(), String> {
    let text = std::fs::read_to_string(config_file).unwrap_or_default();
    if !text.is_empty() {
        let backup = config_file.with_extension("ini.gamelibrary-backup");
        if !backup.exists() {
            std::fs::write(&backup, &text).map_err(|e| e.to_string())?;
        }
    }
    let values: Vec<(String, String)> = players.iter().flatten().cloned().collect();
    let out = set_ini(&text, "Controls", &values);
    if let Some(dir) = config_file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(config_file, out).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders() {
        let config = "nand_directory=D:/nand\nPaths\\gamedirs\\size=4\nPaths\\gamedirs\\1\\path=SDMC\nPaths\\gamedirs\\2\\path=UserNAND\nPaths\\gamedirs\\3\\path=SysNAND\nPaths\\gamedirs\\4\\path=\"G:/My ROMs\"\nPaths\\gamedirs\\4\\deep_scan\\default=false\nPaths\\gamedirs\\4\\deep_scan=true\nPaths\\gamedirs\\5\\path=G:/old\n";
        let dirs = |app: Option<PathBuf>| Dirs { config_file: "".into(), cache: "".into(), data: "data".into(), app };
        let got = game_folders(config, &dirs(None));
        assert_eq!(
            got,
            vec![
                GameFolder { path: Path::new("data/sdmc/Nintendo/Contents/registered").into(), kind: FolderKind::Installed },
                GameFolder { path: "D:/nand/user/Contents/registered".into(), kind: FolderKind::Installed },
                GameFolder { path: "G:/My ROMs".into(), kind: FolderKind::Games { deep: true } },
            ]
        );
        // Portable emulator, moved: its own games first, and paths relative to it.
        let app = std::env::temp_dir().join("gamelib-test-portable");
        std::fs::create_dir_all(app.join("games")).unwrap();
        let config = "nand_directory=user/nand\nPaths\\gamedirs\\size=2\nPaths\\gamedirs\\1\\path=UserNAND\nPaths\\gamedirs\\2\\path=C:/old/games/\n";
        assert_eq!(
            game_folders(config, &dirs(Some(app.clone()))),
            vec![
                GameFolder { path: app.join("games"), kind: FolderKind::Games { deep: true } },
                GameFolder { path: app.join("user/nand/user/Contents/registered"), kind: FolderKind::Installed },
                GameFolder { path: "C:/old/games/".into(), kind: FolderKind::Games { deep: false } },
            ]
        );
    }

    #[test]
    fn pick_dirs() {
        let root = std::env::temp_dir().join("gamelib-test-dirs");
        let _ = std::fs::remove_dir_all(&root);
        let dirs = |name: &str| Dirs { config_file: root.join(name).join("config/qt-config.ini"), cache: root.join(name).join("cache"), data: root.join(name), app: None };
        let picked = || pick(dirs("eglantine"), dirs("eden")).data;
        assert_eq!(picked(), root.join("eglantine"));
        // Old build, even if a config was written in the new folder.
        std::fs::create_dir_all(root.join("eden/nand")).unwrap();
        std::fs::create_dir_all(root.join("eglantine/config")).unwrap();
        assert_eq!(picked(), root.join("eden"));
        // New build next to an Eden install.
        std::fs::create_dir_all(root.join("eglantine/nand")).unwrap();
        assert_eq!(picked(), root.join("eglantine"));
    }

    #[test]
    fn ini_update_and_insert() {
        let text = "[UI]\nfoo=1\n\n[Controls]\nplayer_0_button_a\\default=true\nplayer_0_button_a=\"old\"\nother=2\n\n[Core]\nx=1\n";
        let out = set_ini(text, "Controls", &[("player_0_button_a".into(), "\"new\"".into()), ("player_0_connected".into(), "true".into())]);
        assert!(out.contains("player_0_button_a\\default=false\nplayer_0_button_a=\"new\"\nother=2\nplayer_0_connected\\default=false\nplayer_0_connected=true\n\n[Core]"));
        assert!(out.starts_with("[UI]\nfoo=1\n"));
    }

    #[test]
    fn ini_new_section() {
        let out = set_ini("", "Controls", &[("k".into(), "v".into())]);
        assert_eq!(out, "[Controls]\nk\\default=false\nk=v\n");
    }

    #[test]
    fn parse_profiles() {
        let mut bytes = vec![0u8; 0x10 + 8 * 0xC8];
        for (slot, name) in [(0usize, "Rudy"), (2, "Léa")] {
            let s = 0x10 + slot * 0xC8;
            bytes[s] = 1;
            bytes[s + 0x28..s + 0x28 + name.len()].copy_from_slice(name.as_bytes());
        }
        let dir = std::env::temp_dir().join("gamelib-test-profiles");
        let f = dir.join("nand/system/save/8000000000000010/su/avators");
        std::fs::create_dir_all(&f).unwrap();
        std::fs::write(f.join("profiles.dat"), bytes).unwrap();
        let picture = f.join("01000000-0000-0000-0000-000000000000.jpg");
        std::fs::write(&picture, "").unwrap();
        let mut data = std::fs::read(f.join("profiles.dat")).unwrap();
        data[0x10 + 2 * 0xC8 + 15] = 0xAB;
        std::fs::write(f.join("profiles.dat"), data).unwrap();
        let got = profiles(&dir);
        assert_eq!(got.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), vec!["Rudy", "Léa"]);
        assert_eq!(got[0].picture, Some(picture));
        assert_eq!(got[1].picture, None);
        let id = [0xcf, 0x1d, 0xda, 0x17, 0x60, 0x7e, 0x1a, 0x93, 0x48, 0xe1, 0xcf, 0x92, 0x3c, 0xaa, 0xdb, 0x57];
        assert_eq!(uuid(&id), "cf1dda17-607e-1a93-48e1-cf923caadb57");
    }
}
