use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Where a game comes from and how to launch it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type")]
pub enum Source {
    Steam { app_id: u32 },
    Emulator { emulator_id: String, rom: PathBuf },
    Manual { exe: PathBuf, #[serde(default)] args: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Game {
    pub id: String,
    pub name: String,
    pub source: Source,
    /// Custom cover: URL or local file path.
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub last_played: Option<u64>,
    /// Found by automatic detection (Steam, ROM scan) rather than added by hand.
    #[serde(default)]
    pub detected: bool,
}

impl Game {
    pub fn cover_candidates(&self) -> Vec<String> {
        let mut v = Vec::new();
        if let Some(c) = self.cover.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
            v.push(to_uri(c));
        }
        if let Source::Steam { app_id } = self.source {
            let base = format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{app_id}");
            v.push(format!("{base}/library_600x900.jpg"));
            v.push(format!("{base}/header.jpg"));
        }
        v
    }

    /// Wide artwork for the header of the library (Steam hero, else the cover).
    pub fn hero_candidates(&self) -> Vec<String> {
        let mut v = Vec::new();
        if let Source::Steam { app_id } = self.source {
            v.push(format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{app_id}/library_hero.jpg"));
        }
        v.extend(self.cover_candidates());
        v
    }
}

fn to_uri(s: &str) -> String {
    if s.starts_with("http://") || s.starts_with("https://") || s.starts_with("file://") {
        s.to_string()
    } else {
        format!("file://{s}")
    }
}

/// A player account inside an emulator (ex: one save profile per person).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Profile {
    /// Name shown in the picker.
    pub name: String,
    /// Value substituted for `{profile}` (defaults to the name when empty).
    #[serde(default)]
    pub value: String,
}

impl Profile {
    pub fn value(&self) -> &str {
        if self.value.trim().is_empty() { &self.name } else { &self.value }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Emulator {
    pub id: String,
    pub name: String,
    pub exe: PathBuf,
    /// Arguments, `{rom}` is replaced with the ROM path.
    #[serde(default = "default_args")]
    pub args: String,
    /// Extra arguments added (before `args`) when a profile is chosen, `{profile}` is replaced.
    #[serde(default)]
    pub profile_args: String,
    #[serde(default)]
    pub rom_dirs: Vec<PathBuf>,
    /// Comma separated list of ROM extensions (ex: "nsp, xci").
    #[serde(default)]
    pub extensions: String,
    #[serde(default)]
    pub profiles: Vec<Profile>,
    #[serde(default)]
    pub last_profile: Option<String>,
}

fn default_args() -> String {
    "{rom}".into()
}

impl Emulator {
    pub fn new() -> Self {
        Self {
            id: format!("emu{}", now()),
            name: "Nouvel émulateur".into(),
            exe: PathBuf::new(),
            args: default_args(),
            profile_args: String::new(),
            rom_dirs: Vec::new(),
            extensions: String::new(),
            profiles: Vec::new(),
            last_profile: None,
        }
    }

    pub fn extension_list(&self) -> Vec<String> {
        self.extensions
            .split([',', ' ', ';'])
            .map(|e| e.trim().trim_start_matches('.').to_lowercase())
            .filter(|e| !e.is_empty())
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Settings {
    #[serde(default)]
    pub start_fullscreen: bool,
    #[serde(default = "yes")]
    pub scan_steam: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Library {
    #[serde(default)]
    pub games: Vec<Game>,
    #[serde(default)]
    pub emulators: Vec<Emulator>,
    #[serde(default)]
    pub settings: Settings,
}

impl Library {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| Library { settings: Settings { start_fullscreen: false, scan_steam: true }, ..Default::default() })
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, json).map_err(|e| e.to_string())
    }

    pub fn emulator(&self, id: &str) -> Option<&Emulator> {
        self.emulators.iter().find(|e| e.id == id)
    }

    /// Replaces detected games whose id starts with `prefix` with `found`,
    /// keeping user data (favorite, cover, hidden, name…) of games still present.
    pub fn merge_detected(&mut self, prefix: &str, found: Vec<Game>) -> usize {
        let ids: std::collections::HashSet<_> = found.iter().map(|g| g.id.clone()).collect();
        self.games.retain(|g| !(g.detected && g.id.starts_with(prefix) && !ids.contains(&g.id)));
        let mut added = 0;
        for g in found {
            if !self.games.iter().any(|x| x.id == g.id) {
                self.games.push(g);
                added += 1;
            }
        }
        added
    }
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}
