//! Animal Crossing: New Horizons, one island per Eglantine user.
//!
//! Its save belongs to the console, not to a user, so all the users share one island. Here each
//! island is kept in its own folder, and the chosen one is put in place before the game starts:
//!
//! - In place: `nand/user/save/0000000000000000/<32 zeros>/01006F8002326000`, used by Eglantine.
//! - Put away: `game-library/islands/<user id>/save`, next to `nand` (same disk: folders are only
//!   renamed, so an island is never half copied).
//! - Copies: `game-library/islands/<user id>/copies/<time>`, made before each launch.

use crate::eglantine::Dirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Id of the game in the library.
pub const GAME_ID: &str = "eglantine:01006F8002326000";
const TITLE: &str = "01006F8002326000";
/// Copies kept for each island.
const COPIES: usize = 5;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct State {
    /// User whose island is in place.
    active: String,
    /// Swap in progress, to finish it if the computer stops in the middle.
    #[serde(default)]
    pending: Option<Pending>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Pending {
    to: String,
    /// `to` already had an island.
    exists: bool,
}

pub struct Islands {
    live: PathBuf,
    root: PathBuf,
}

impl Islands {
    pub fn new(dirs: &Dirs) -> Result<Self, String> {
        let config = fs::read_to_string(&dirs.config_file).unwrap_or_default();
        let get = |key: &str| {
            let v = config.lines().find_map(|l| l.trim().strip_prefix(key)?.strip_prefix('='))?.trim().trim_matches('"');
            Some(PathBuf::from(v)).filter(|p| !p.as_os_str().is_empty())
        };
        if get("save_directory").is_some() {
            return Err("les îles séparées ne marchent pas avec un dossier de sauvegarde personnalisé".into());
        }
        let nand = get("nand_directory").unwrap_or_else(|| dirs.data.join("nand"));
        let parent = nand.parent().ok_or("dossier nand introuvable")?;
        Ok(Self {
            root: parent.join("game-library").join("islands"),
            live: nand.join("user/save/0000000000000000/00000000000000000000000000000000").join(TITLE),
        })
    }

    pub fn folder(&self) -> &Path {
        &self.root
    }

    fn stored(&self, user: &str) -> PathBuf {
        self.root.join(user).join("save")
    }

    /// Whose island is in place. `first` owns the island made before this feature was used.
    fn state(&self, first: &str) -> Result<State, String> {
        let file = self.root.join("islands.json");
        if !file.exists() {
            // Never guess when islands are already put away.
            if fs::read_dir(&self.root).is_ok_and(|mut d| d.next().is_some()) {
                return Err(format!("{} est introuvable", file.display()));
            }
            return Ok(State { active: first.into(), pending: None });
        }
        let text = fs::read_to_string(&file).map_err(|e| e.to_string())?;
        serde_json::from_str(&text).map_err(|e| format!("{} : {e}", file.display()))
    }

    fn write(&self, state: &State) -> Result<(), String> {
        let write = || {
            fs::create_dir_all(&self.root)?;
            let tmp = self.root.join("islands.json.tmp");
            fs::write(&tmp, serde_json::to_string_pretty(state)?)?;
            fs::rename(tmp, self.root.join("islands.json"))
        };
        write().map_err(|e: std::io::Error| format!("état des îles non enregistré ({e})"))
    }

    /// Finishes a swap that was interrupted.
    fn recover(&self, state: State) -> Result<State, String> {
        let Some(p) = &state.pending else { return Ok(state) };
        let arrived = p.exists && !self.stored(&p.to).exists();
        let left = self.stored(&state.active).exists();
        if !arrived && left && p.exists {
            move_dir(&self.stored(&p.to), &self.live)?;
        }
        let active = if arrived || left { p.to.clone() } else { state.active.clone() };
        let state = State { active, pending: None };
        self.write(&state)?;
        Ok(state)
    }

    /// Which users already have an island.
    pub fn existing(&self, users: &[&str]) -> Result<Vec<bool>, String> {
        let first = users.first().copied().unwrap_or_default();
        let state = self.state(first)?;
        let on_disk = |user: &str| self.stored(user).exists() || (user == state.active && self.live.exists());
        // During an interrupted swap, the island in place may already be the next one.
        let moved = |user: &str| state.pending.as_ref().is_some_and(|p| p.to == user && p.exists);
        Ok(users.iter().map(|u| on_disk(u) || moved(u)).collect())
    }

    /// Puts the island of `user` in place. Without one, the game will start a new island.
    /// Eglantine must be closed.
    pub fn activate(&self, first: &str, user: &str) -> Result<(), String> {
        let state = self.recover(self.state(first)?)?;
        let active = state.active.clone();
        if self.live.exists() {
            self.copy(&active)?;
        }
        if active == user {
            return self.write(&state);
        }
        let (away, next) = (self.stored(&active), self.stored(user));
        // Checked before noting the swap: `recover` takes an island put away as already moved.
        if away.exists() {
            return Err(format!("{} existe déjà", away.display()));
        }
        let exists = next.exists();
        self.write(&State { active: active.clone(), pending: Some(Pending { to: user.into(), exists }) })?;
        let had_live = self.live.exists();
        let swap = || {
            if had_live {
                move_dir(&self.live, &away)?;
            }
            if exists {
                if let Err(e) = move_dir(&next, &self.live) {
                    if had_live {
                        move_dir(&away, &self.live)?;
                    }
                    return Err(e);
                }
            }
            Ok(())
        };
        if let Err(e) = swap() {
            // Put back as it was, unless moving back failed too: then `recover` will finish.
            if !away.exists() {
                self.write(&state)?;
            }
            return Err(e);
        }
        self.write(&State { active: user.into(), pending: None })
    }

    /// Copies the island in place, and removes the oldest copies.
    fn copy(&self, user: &str) -> Result<(), String> {
        let dir = self.root.join(user).join("copies");
        let run = || {
            let tmp = dir.join("tmp");
            if tmp.exists() {
                fs::remove_dir_all(&tmp)?;
            }
            copy_dir(&self.live, &tmp)?;
            let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
            fs::rename(&tmp, dir.join(time.to_string()))?;
            let mut all: Vec<(u128, PathBuf)> = fs::read_dir(&dir)?
                .flatten()
                .filter_map(|e| Some((e.file_name().to_str()?.parse().ok()?, e.path())))
                .collect();
            all.sort();
            for (_, old) in all.iter().rev().skip(COPIES) {
                fs::remove_dir_all(old)?;
            }
            Ok(())
        };
        run().map_err(|e: std::io::Error| format!("copie de l'île impossible ({e})"))
    }
}

/// Renames a folder, never over another one.
fn move_dir(from: &Path, to: &Path) -> Result<(), String> {
    if to.exists() {
        return Err(format!("{} existe déjà", to.display()));
    }
    let run = || {
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(from, to)
    };
    run().map_err(|e: std::io::Error| format!("île non déplacée ({e})"))
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(name: &str) -> Islands {
        let data = std::env::temp_dir().join(format!("gamelib-test-islands-{name}"));
        let _ = fs::remove_dir_all(&data);
        let i = Islands::new(&Dirs { config_file: data.join("none.ini"), cache: data.join("cache"), data, app: None }).unwrap();
        put(&i.live, "rudy");
        i
    }

    fn put(dir: &Path, text: &str) {
        fs::create_dir_all(dir.join("Villager0")).unwrap();
        fs::write(dir.join("main.dat"), text).unwrap();
        fs::write(dir.join("Villager0/personal.dat"), text).unwrap();
    }

    fn live(i: &Islands) -> Option<String> {
        let main = fs::read_to_string(i.live.join("main.dat")).ok();
        assert_eq!(main, fs::read_to_string(i.live.join("Villager0/personal.dat")).ok());
        main
    }

    #[test]
    fn one_island_each() {
        let i = setup("each");
        assert_eq!(i.existing(&["r", "c"]).unwrap(), vec![true, false]);
        i.activate("r", "c").unwrap();
        assert_eq!(live(&i), None, "new island");
        put(&i.live, "caro");
        assert_eq!(i.existing(&["r", "c"]).unwrap(), vec![true, true]);
        i.activate("r", "r").unwrap();
        assert_eq!(live(&i).as_deref(), Some("rudy"));
        // The order of the users doesn't matter once the owner is known.
        i.activate("c", "c").unwrap();
        assert_eq!(live(&i).as_deref(), Some("caro"));
        for _ in 0..8 {
            i.activate("r", "c").unwrap();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(fs::read_dir(i.root.join("c/copies")).unwrap().count(), COPIES);
    }

    #[test]
    fn interrupted_swap() {
        for step in 0..3 {
            let i = setup("stop");
            put(&i.stored("c"), "caro");
            i.write(&State { active: "r".into(), pending: Some(Pending { to: "c".into(), exists: true }) }).unwrap();
            if step > 0 {
                move_dir(&i.live, &i.stored("r")).unwrap();
            }
            if step > 1 {
                move_dir(&i.stored("c"), &i.live).unwrap();
            }
            assert_eq!(i.existing(&["r", "c"]).unwrap(), vec![true, true]);
            i.activate("r", "r").unwrap();
            assert_eq!(live(&i).as_deref(), Some("rudy"), "step {step}");
            i.activate("r", "c").unwrap();
            assert_eq!(live(&i).as_deref(), Some("caro"), "step {step}");
        }
    }

    #[test]
    fn never_overwrites() {
        let i = setup("keep");
        i.write(&State { active: "r".into(), pending: None }).unwrap();
        put(&i.stored("r"), "other");
        assert!(i.activate("r", "c").is_err());
        assert!(i.activate("r", "c").is_err(), "again");
        assert_eq!(i.state("r").unwrap(), State { active: "r".into(), pending: None });
        assert_eq!(live(&i).as_deref(), Some("rudy"));
        assert_eq!(fs::read_to_string(i.stored("r").join("main.dat")).unwrap(), "other");
        // Unknown owner: nothing moves.
        fs::remove_file(i.root.join("islands.json")).unwrap();
        assert!(i.activate("r", "c").is_err());
        assert_eq!(live(&i).as_deref(), Some("rudy"));
    }
}
