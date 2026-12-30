//! FullDex: Pokémon games of the GBA, DS and 3DS in widescreen (https://github.com/mamesj/fulldex).
//!
//! - Games: the `roms` folder next to the program, or `roms_folder` in its `settings.cfg`.
//! - Launch: `--rom <file>`. Leaving the game then closes FullDex, without showing its own list.
//!   A 3DS game has to be prepared once by FullDex (5 to 15 minutes): it does it by itself.
//! - It has no user profiles, and handles controllers and fullscreen in its own settings.

use crate::model::{Emulator, Game};
use crate::scan::{clean_rom_name, walk};
use std::path::{Path, PathBuf};

const EXTENSIONS: &[&str] = &["nds", "gba", "3ds", "cci", "cia"];

pub fn roms_folder(exe: &Path) -> PathBuf {
    let dir = exe.parent().unwrap_or(Path::new(""));
    let config = std::fs::read_to_string(dir.join("settings.cfg")).unwrap_or_default();
    let chosen = config.lines().filter_map(|l| l.strip_prefix("roms_folder=")).last().map(|p| dir.join(p.trim()));
    // Like FullDex: its own folder when the chosen one is not there.
    chosen.filter(|p| *p != dir && p.is_dir()).unwrap_or_else(|| dir.join("roms"))
}

pub fn launch_args(rom: &Path) -> Vec<String> {
    vec!["--rom".into(), rom.to_string_lossy().into()]
}

pub fn scan(exe: &Path) -> Vec<Game> {
    let folder = roms_folder(exe);
    let mut files = Vec::new();
    walk(&folder, EXTENSIONS, 8, &mut files);
    files.sort();
    let mut out: Vec<Game> = Vec::new();
    for rom in files {
        // FullDex doesn't look there either.
        let inside = rom.strip_prefix(&folder).unwrap_or(&rom);
        if inside.iter().any(|part| part == "saves" || part == "backups") {
            continue;
        }
        // The file name only: still the same game when the folder is moved. FullDex renames .cci files to .3ds.
        let name = rom.file_name().unwrap_or_default().to_string_lossy().replace(".cci", ".3ds");
        let id = format!("{}{name}", Emulator::FullDex.prefix());
        if out.iter().any(|g| g.id == id) {
            continue;
        }
        out.push(Game {
            id,
            name: clean_rom_name(&rom),
            source: Emulator::FullDex.source(rom),
            cover: None,
            icon: None,
            hidden: false,
            last_played: None,
            detected: true,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn games() {
        let root = std::env::temp_dir().join("gamelib-test-fulldex");
        let _ = std::fs::remove_dir_all(&root);
        let write = |p: &str, text: &str| {
            let p = root.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        write("roms/Pokemon Ultra Sun (Europe) (En,Fr).3ds", "");
        write("roms/DS/Pokemon - Version Noire 2 (France).nds", "");
        write("roms/GBA/saves/Emerald.gba", "");
        write("roms/readme.txt", "");
        write("other/Emerald.gba", "");
        let exe = root.join("Pokemon Fulldex.exe");
        let names = || scan(&exe).into_iter().map(|g| (g.id, g.name)).collect::<Vec<_>>();
        assert_eq!(
            names(),
            vec![
                ("fulldex:Pokemon - Version Noire 2 (France).nds".to_string(), "Pokemon - Version Noire 2".to_string()),
                ("fulldex:Pokemon Ultra Sun (Europe) (En,Fr).3ds".to_string(), "Pokemon Ultra Sun".to_string()),
            ]
        );
        // Another folder chosen in FullDex.
        write("settings.cfg", &format!("view=merged\nroms_folder={}\n", root.join("other").display()));
        assert_eq!(names(), vec![("fulldex:Emerald.gba".to_string(), "Emerald".to_string())]);
        // Not there anymore.
        write("settings.cfg", "roms_folder=missing\n");
        assert_eq!(names().len(), 2);
        assert_eq!(launch_args(Path::new("a b.nds")), vec!["--rom", "a b.nds"]);
    }
}
