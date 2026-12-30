use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Where a game comes from and how to launch it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type")]
pub enum Source {
    Steam { app_id: u32 },
    Eglantine { rom: PathBuf },
    Lichii { rom: PathBuf },
    FullDex { rom: PathBuf },
    Riot { product: String, patchline: String },
    Manual { exe: PathBuf, #[serde(default)] args: String },
}

impl Source {
    /// The emulator and the file of an emulated game.
    pub fn emulated(&self) -> Option<(Emulator, &Path)> {
        match self {
            Source::Eglantine { rom } => Some((Emulator::Eglantine, rom)),
            Source::Lichii { rom } => Some((Emulator::Lichii, rom)),
            Source::FullDex { rom } => Some((Emulator::FullDex, rom)),
            _ => None,
        }
    }
}

/// Emulators that can be set up in the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Emulator {
    Eglantine,
    Lichii,
    FullDex,
}

impl Emulator {
    pub const ALL: [Emulator; 3] = [Emulator::Eglantine, Emulator::Lichii, Emulator::FullDex];

    /// Eglantine and Lichii are forks of Eden (Switch): same files and options, user profiles and
    /// controller layout, see `eglantine`. The others only start games.
    pub fn is_eden(self) -> bool {
        matches!(self, Emulator::Eglantine | Emulator::Lichii)
    }

    pub fn name(self) -> &'static str {
        match self {
            Emulator::Eglantine => "Eglantine",
            Emulator::Lichii => "Lichii",
            Emulator::FullDex => "FullDex",
        }
    }

    /// Start of the ids of its games.
    pub fn prefix(self) -> &'static str {
        match self {
            Emulator::Eglantine => "eglantine:",
            Emulator::Lichii => "lichii:",
            Emulator::FullDex => "fulldex:",
        }
    }

    pub fn source(self, rom: PathBuf) -> Source {
        match self {
            Emulator::Eglantine => Source::Eglantine { rom },
            Emulator::Lichii => Source::Lichii { rom },
            Emulator::FullDex => Source::FullDex { rom },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Game {
    pub id: String,
    pub name: String,
    pub source: Source,
    /// Custom cover: URL or local file path.
    #[serde(default)]
    pub cover: Option<String>,
    /// Icon found by the detection, used without a custom cover.
    #[serde(default)]
    pub icon: Option<PathBuf>,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub last_played: Option<u64>,
    /// Found by a search (Steam, Riot, emulators) rather than added by hand.
    #[serde(default)]
    pub detected: bool,
}

impl Game {
    pub fn cover_candidates(&self) -> Vec<String> {
        let mut v = Vec::new();
        if let Some(c) = self.cover.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
            v.push(to_uri(c));
        }
        if let Some(i) = &self.icon {
            v.push(to_uri(&i.display().to_string()));
        }
        if let Source::Steam { app_id } = self.source {
            let base = format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{app_id}");
            v.push(format!("{base}/library_600x900.jpg"));
            v.push(format!("{base}/header.jpg"));
        }
        v
    }
}

pub fn to_uri(s: &str) -> String {
    if s.starts_with("http://") || s.starts_with("https://") || s.starts_with("file://") {
        s.to_string()
    } else {
        format!("file://{s}")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmulatorSettings {
    /// The emulator: Eglantine.app (macOS), eglantine.exe… (Windows).
    #[serde(default)]
    pub exe: PathBuf,
    #[serde(default = "yes")]
    pub fullscreen: bool,
    /// Name of the last user who played.
    #[serde(default)]
    pub last_profile: Option<String>,
    /// Animal Crossing: ask which island to play on, see `islands`.
    #[serde(default = "yes")]
    pub islands: bool,
}

impl EmulatorSettings {
    /// An emulator is used only once its path is set in the settings.
    pub fn enabled(&self) -> bool {
        !self.exe.as_os_str().is_empty()
    }
}

impl Default for EmulatorSettings {
    fn default() -> Self {
        Self { exe: PathBuf::new(), fullscreen: true, last_profile: None, islands: true }
    }
}

/// A controller input, by SDL game controller name ("a", "leftshoulder", "lefttrigger"…).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", content = "name")]
pub enum PadInput {
    Button(String),
    Axis(String),
}

impl PadInput {
    pub fn label(&self) -> String {
        let n = match self {
            PadInput::Button(n) | PadInput::Axis(n) => n.as_str(),
        };
        match n {
            "a" => "A (bas)",
            "b" => "B (droite)",
            "x" => "X (gauche)",
            "y" => "Y (haut)",
            "leftshoulder" => "LB / L1",
            "rightshoulder" => "RB / R1",
            "lefttrigger" => "LT / L2",
            "righttrigger" => "RT / R2",
            "start" => "Start / Options",
            "back" => "Select / Share",
            "guide" => "Home / PS",
            "leftstick" => "Clic stick gauche",
            "rightstick" => "Clic stick droit",
            "dpup" => "Croix haut",
            "dpdown" => "Croix bas",
            "dpleft" => "Croix gauche",
            "dpright" => "Croix droite",
            "misc1" => "Capture / Micro",
            "touchpad" => "Pavé tactile",
            other => other,
        }
        .to_string()
    }
}

/// Switch buttons (Eglantine `player_N_<key>` names) and their display names.
pub const SWITCH_BUTTONS: [(&str, &str); 18] = [
    ("button_a", "A"),
    ("button_b", "B"),
    ("button_x", "X"),
    ("button_y", "Y"),
    ("button_l", "L"),
    ("button_r", "R"),
    ("button_zl", "ZL"),
    ("button_zr", "ZR"),
    ("button_plus", "+"),
    ("button_minus", "−"),
    ("button_lstick", "Clic stick gauche"),
    ("button_rstick", "Clic stick droit"),
    ("button_dup", "Croix haut"),
    ("button_ddown", "Croix bas"),
    ("button_dleft", "Croix gauche"),
    ("button_dright", "Croix droite"),
    ("button_home", "Home"),
    ("button_screenshot", "Capture"),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Controls {
    /// Write this layout into Eglantine's config before each launch.
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default = "default_map")]
    pub map: BTreeMap<String, PadInput>,
}

impl Default for Controls {
    fn default() -> Self {
        Self { enabled: true, map: default_map() }
    }
}

/// Nintendo layout: Switch A = right face button, B = bottom (like on a Switch pad).
pub fn default_map() -> BTreeMap<String, PadInput> {
    let b = |s: &str| PadInput::Button(s.into());
    let a = |s: &str| PadInput::Axis(s.into());
    [
        ("button_a", b("b")),
        ("button_b", b("a")),
        ("button_x", b("y")),
        ("button_y", b("x")),
        ("button_l", b("leftshoulder")),
        ("button_r", b("rightshoulder")),
        ("button_zl", a("lefttrigger")),
        ("button_zr", a("righttrigger")),
        ("button_plus", b("start")),
        ("button_minus", b("back")),
        ("button_lstick", b("leftstick")),
        ("button_rstick", b("rightstick")),
        ("button_dup", b("dpup")),
        ("button_ddown", b("dpdown")),
        ("button_dleft", b("dpleft")),
        ("button_dright", b("dpright")),
        ("button_home", b("guide")),
        ("button_screenshot", b("misc1")),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub start_fullscreen: bool,
    /// Start with the computer and come back fullscreen on the games page after sleep / unlock.
    #[serde(default)]
    pub return_home: bool,
    #[serde(default = "yes")]
    pub sounds: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { start_fullscreen: false, return_home: false, sounds: true }
    }
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Library {
    #[serde(default)]
    pub games: Vec<Game>,
    #[serde(default)]
    pub eglantine: EmulatorSettings,
    #[serde(default)]
    pub lichii: EmulatorSettings,
    #[serde(default)]
    pub fulldex: EmulatorSettings,
    #[serde(default)]
    pub controls: Controls,
    #[serde(default)]
    pub settings: Settings,
}

impl Library {
    pub fn emulator(&self, emulator: Emulator) -> &EmulatorSettings {
        match emulator {
            Emulator::Eglantine => &self.eglantine,
            Emulator::Lichii => &self.lichii,
            Emulator::FullDex => &self.fulldex,
        }
    }

    pub fn emulator_mut(&mut self, emulator: Emulator) -> &mut EmulatorSettings {
        match emulator {
            Emulator::Eglantine => &mut self.eglantine,
            Emulator::Lichii => &mut self.lichii,
            Emulator::FullDex => &mut self.fulldex,
        }
    }

    pub fn load(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else { return Self::default() };
        if let Ok(lib) = serde_json::from_str::<Library>(&text) {
            return lib;
        }
        // Older file format: keep what still makes sense (games that still parse, settings).
        let mut lib = Self::default();
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
            if let Some(games) = v.get("games").and_then(|g| g.as_array()) {
                lib.games = games.iter().filter_map(|g| serde_json::from_value(g.clone()).ok()).collect();
            }
            if let Some(s) = v.get("settings").and_then(|s| serde_json::from_value(s.clone()).ok()) {
                lib.settings = s;
            }
        }
        lib
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, json).map_err(|e| e.to_string())
    }

    /// Replaces detected games whose id starts with `prefix` with `found`,
    /// keeping user data (cover, hidden, name, last played) of games still present.
    /// A game is the same if its id or its file is the same.
    pub fn merge_detected(&mut self, prefix: &str, found: Vec<Game>) -> usize {
        let same = |a: &Game, b: &Game| a.id == b.id || a.source == b.source;
        self.games.retain(|g| !(g.detected && g.id.starts_with(prefix) && !found.iter().any(|f| same(f, g))));
        let mut added = 0;
        for g in found {
            match self.games.iter_mut().find(|x| x.detected && same(x, &g)) {
                Some(x) => (x.id, x.source, x.icon) = (g.id, g.source, g.icon),
                None => {
                    self.games.push(g);
                    added += 1;
                }
            }
        }
        added
    }
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_keeps_user_data() {
        let game = |id: &str, rom: &str| Game {
            id: id.into(),
            name: "Found".into(),
            source: Source::Eglantine { rom: rom.into() },
            cover: None,
            icon: None,
            hidden: false,
            last_played: None,
            detected: true,
        };
        // Saved by an older version: the id was the path, and updates were listed as games.
        let mut lib = Library { games: vec![game("eglantine:a.nsp", "a.nsp"), game("eglantine:update.nsp", "update.nsp")], ..Default::default() };
        lib.games[0].name = "Renamed".into();
        lib.games[0].last_played = Some(5);
        assert_eq!(lib.merge_detected("eglantine:", vec![game("eglantine:01", "a.nsp"), game("eglantine:02", "b.nca")]), 1);
        let got: Vec<_> = lib.games.iter().map(|g| (g.id.as_str(), g.name.as_str(), g.last_played)).collect();
        assert_eq!(got, vec![("eglantine:01", "Renamed", Some(5)), ("eglantine:02", "Found", None)]);
    }
}
