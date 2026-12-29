//! Eglantine (Switch 2 emulator, fork of Eden / yuzu): folders, user profiles and controller config.
//!
//! - Config: `qt-config.ini` in `%APPDATA%\eglantine\config` (Windows) or `$XDG_CONFIG_HOME/eglantine`
//!   (`~/.config/eglantine` on macOS and Linux). A `user` folder next to the app wins (portable mode).
//! - Launch: `-g <game>`, `-f` fullscreen, `-u <user index>`.

use std::path::{Path, PathBuf};

pub const EXTENSIONS: &str = "nsp, xci, nro, nca, nso";

pub struct Dirs {
    pub config_file: PathBuf,
    pub data: PathBuf,
}

pub fn dirs(exe: &Path) -> Dirs {
    // Portable mode: `user` folder next to the .app / .exe.
    if let Some(parent) = exe.parent().filter(|p| !p.as_os_str().is_empty()) {
        let portable = parent.join("user");
        if portable.is_dir() {
            return Dirs { config_file: portable.join("config").join("qt-config.ini"), data: portable };
        }
    }
    #[cfg(windows)]
    {
        let root = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default().join("eglantine");
        Dirs { config_file: root.join("config").join("qt-config.ini"), data: root }
    }
    #[cfg(not(windows))]
    {
        let home = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf()).unwrap_or_default();
        let xdg = |var: &str, default: &str| {
            std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(default))
        };
        Dirs {
            config_file: xdg("XDG_CONFIG_HOME", ".config").join("eglantine").join("qt-config.ini"),
            data: xdg("XDG_DATA_HOME", ".local/share").join("eglantine"),
        }
    }
}

/// Looks for the Eglantine app in the usual places.
pub fn find_exe() -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    #[cfg(target_os = "macos")]
    {
        dirs.push("/Applications".into());
        if let Some(b) = directories::BaseDirs::new() {
            dirs.push(b.home_dir().join("Applications"));
        }
    }
    #[cfg(windows)]
    {
        for var in ["ProgramFiles", "LOCALAPPDATA"] {
            if let Some(p) = std::env::var_os(var) {
                dirs.push(PathBuf::from(p));
                dirs.push(PathBuf::from(std::env::var_os(var).unwrap()).join("Programs"));
            }
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(b) = directories::BaseDirs::new() {
            for sub in ["Applications", ".local/bin", "Apps", "Downloads", "Téléchargements"] {
                dirs.push(b.home_dir().join(sub));
            }
        }
        dirs.push("/opt".into());
        dirs.push("/usr/bin".into());
    }
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if !name.contains("eglantine") {
                continue;
            }
            let p = e.path();
            if name.ends_with(".app") || (cfg!(all(unix, not(target_os = "macos"))) && p.is_file()) {
                return Some(p);
            }
            for exe in ["eglantine.exe", "Eglantine.exe"] {
                if p.join(exe).is_file() {
                    return Some(p.join(exe));
                }
            }
        }
    }
    None
}

/// Eglantine user names, in the order used by `-u <index>`.
/// File layout (yuzu ProfileManager): 0x10 bytes header, then 8 users of 0xC8 bytes
/// (uuid 16, uuid2 16, timestamp 8, username 0x20, extra 0x80). Empty slots have a zero uuid.
pub fn profiles(data: &Path) -> Vec<String> {
    let file = data.join("nand/system/save/8000000000000010/su/avators/profiles.dat");
    let Ok(bytes) = std::fs::read(file) else { return Vec::new() };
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
        out.push(if name.is_empty() { format!("Joueur {}", out.len() + 1) } else { name });
    }
    out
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
        assert_eq!(profiles(&dir), vec!["Rudy", "Léa"]);
    }
}
