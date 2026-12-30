use crate::ambient::Ambient;
use crate::anim;
use crate::audio::{self, Kind};
use crate::eglantine;
use crate::fulldex;
use crate::gamepad::{Nav, Pad};
use crate::islands::{self, Islands};
use crate::launcher;
use crate::model::{default_map, now, to_uri, Emulator, Game, Library, Source, SWITCH_BUTTONS};
use crate::{riot, scan};
use crate::sound::{self, Place, Sound};
use crate::system::{self, Power};
use crate::theme::*;
use eframe::egui::{
    self, load::TexturePoll, Align, Align2, Color32, FontId, Key, Margin, Pos2, Rect, RichText, Sense, SizeHint,
    Stroke, TextureOptions, Vec2,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Smallest card. They grow with the window, see `card_width`.
const CARD_W: f32 = 176.0;
const GAP: f32 = 30.0;
const SIDE: f32 = 44.0;

#[derive(PartialEq)]
enum Screen {
    Library,
    Settings,
}

/// Second step of the picker: the island (Animal Crossing).
struct IslandPick {
    /// Who plays: (index, name).
    player: (usize, String),
    /// Which users already have an island.
    exists: Vec<bool>,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Games,
    Emulator,
    Controller,
    General,
}

const TABS: [(Tab, &str); 4] =
    [(Tab::Games, "Jeux"), (Tab::Emulator, "Émulateur"), (Tab::Controller, "Manette"), (Tab::General, "Général")];

/// Where games can be searched.
#[derive(Clone, Copy, PartialEq)]
enum Store {
    Steam,
    Riot,
    Emulator(Emulator),
}

impl Store {
    const ALL: [Store; 5] = [
        Store::Steam,
        Store::Riot,
        Store::Emulator(Emulator::Eglantine),
        Store::Emulator(Emulator::Lichii),
        Store::Emulator(Emulator::FullDex),
    ];

    fn label(self) -> &'static str {
        match self {
            Store::Steam => "Steam",
            Store::Riot => "Riot Games",
            Store::Emulator(e) => e.name(),
        }
    }

    /// Start of the ids of its games.
    fn prefix(self) -> &'static str {
        match self {
            Store::Steam => "steam:",
            Store::Riot => "riot:",
            Store::Emulator(e) => e.prefix(),
        }
    }
}

enum Modal {
    /// "Qui joue ?": users of the emulator before starting a game.
    Profile { game: String, idx: usize, users: Vec<eglantine::Profile>, islands: Option<IslandPick> },
    Details { game: String, idx: usize, name: String, cover: String },
    /// Waiting for a controller press to map a Switch button.
    Remap { key: String },
    /// Sleep / restart / shut down, like in Steam Big Picture.
    Power { idx: usize },
    /// Sound output and microphone of the whole computer. Outputs come first in the list.
    Audio { idx: usize, devices: Vec<audio::Device> },
}

const POWER_ITEMS: [(&str, Option<Power>); 5] = [
    ("Mettre en veille", Some(Power::Sleep)),
    ("Redémarrer", Some(Power::Restart)),
    ("Éteindre", Some(Power::Shutdown)),
    ("Quitter Game Library", None),
    ("Annuler", None),
];

#[derive(Default)]
struct ManualForm {
    name: String,
    exe: String,
    args: String,
    cover: String,
}

pub struct App {
    lib: Library,
    path: PathBuf,
    screen: Screen,
    tab: Tab,
    selected: usize,
    cols: usize,
    scroll_to_selected: bool,
    modal: Option<Modal>,
    pad: Pad,
    status: Option<(String, Instant)>,
    fullscreen: bool,
    /// The window got its normal size (not done when the app starts fullscreen).
    sized: bool,
    form: ManualForm,
    /// Set by the wake / unlock watcher.
    resumed: Arc<AtomicBool>,
    quit: bool,
    ctx: egui::Context,
    gate: PadGate,
    ambient: Ambient,
    /// For the sounds: what was selected in the last frame.
    place: Place,
    launched: bool,
}

/// Decides if the controller is for the library, or for the game in front of it.
/// Controllers are read even when another window is active.
#[derive(Default)]
struct PadGate {
    focused: bool,
    /// A game was started and its window is not there yet.
    launched: Option<Instant>,
}

impl PadGate {
    fn open(&mut self, focused: bool) -> bool {
        // Presses made in the game can still be waiting in the first frame after coming back.
        let back = focused && !self.focused;
        self.focused = focused;
        if !focused {
            self.launched = None;
        }
        let starting = self.launched.is_some_and(|t| t.elapsed() < LAUNCH_WAIT);
        focused && !back && !starting
    }
}

/// Time left to a game to open its window, so that a second press does not start it twice.
const LAUNCH_WAIT: Duration = Duration::from_secs(5);

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, lib: Library, path: PathBuf) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        setup(&cc.egui_ctx);
        let fullscreen = lib.settings.start_fullscreen || lib.settings.return_home;
        let raw_input = Emulator::ALL.iter().map(|&e| (e, lib.emulator(e))).any(|(e, s)| e.is_eden() && s.enabled() && eglantine::raw_input(&eglantine::dirs(e, s).config_file));
        let resumed = Arc::new(AtomicBool::new(false));
        system::watch_resume(cc.egui_ctx.clone(), resumed.clone());
        let mut app = Self {
            lib,
            path,
            screen: Screen::Library,
            tab: Tab::Games,
            selected: 0,
            cols: 1,
            scroll_to_selected: false,
            modal: None,
            pad: Pad::new(raw_input),
            status: None,
            fullscreen,
            sized: !fullscreen,
            form: ManualForm::default(),
            resumed,
            quit: false,
            ctx: cc.egui_ctx.clone(),
            gate: PadGate::default(),
            ambient: Ambient::default(),
            place: Place::default(),
            launched: false,
        };
        // Debug views for screenshots (see debug_screenshot).
        match std::env::var("GAMELIB_DEBUG_VIEW").as_deref() {
            Ok(view) if view.starts_with("settings") => {
                app.screen = Screen::Settings;
                app.tab = TABS[view[8..].parse::<usize>().unwrap_or(0).min(TABS.len() - 1)].0;
            }
            Ok("search") => app.search(&Store::ALL),
            Ok("power") => app.modal = Some(Modal::Power { idx: 0 }),
            Ok("audio") => app.open_audio(),
            Ok("profile") => {
                if let Some(g) = app.lib.games.first() {
                    let users = ["Rudy", "Léa", "Tom"].map(|n| eglantine::Profile { id: n.into(), name: n.into(), picture: None }).into();
                    app.modal = Some(Modal::Profile { game: g.id.clone(), idx: 0, users, islands: None });
                }
            }
            _ => {}
        }
        app
    }

    fn save(&mut self) {
        if let Err(e) = self.lib.save(&self.path) {
            self.notify(format!("Sauvegarde impossible : {e}"));
        }
    }

    fn notify(&mut self, msg: impl Into<String>) {
        self.status = Some((msg.into(), Instant::now()));
    }

    fn store_ready(&self, store: Store) -> bool {
        match store {
            Store::Steam => scan::steam_root().is_some(),
            Store::Riot => riot::client().is_some(),
            Store::Emulator(e) => self.lib.emulator(e).enabled(),
        }
    }

    /// Updates the games of these stores: adds the new ones, removes those not installed anymore.
    fn search(&mut self, stores: &[Store]) {
        let mut added = 0;
        for &store in stores {
            let found = match store {
                Store::Steam => scan::scan_steam(),
                Store::Riot => riot::scan(),
                Store::Emulator(Emulator::FullDex) => fulldex::scan(&self.lib.fulldex.exe),
                Store::Emulator(e) => scan::scan_emulator(e, &self.dirs(e)),
            };
            added += self.lib.merge_detected(store.prefix(), found);
        }
        self.save();
        self.notify(match added {
            0 => "Recherche terminée : aucun nouveau jeu".to_string(),
            n => format!("{n} {}", if n > 1 { "nouveaux jeux ajoutés" } else { "nouveau jeu ajouté" }),
        });
    }

    /// Games to show: last launched first, then never launched by name.
    fn visible(&self) -> Vec<usize> {
        let games = &self.lib.games;
        let mut v: Vec<usize> = (0..games.len())
            .filter(|&i| !games[i].hidden)
            // The games of an emulator only show once it is set up.
            .filter(|&i| games[i].source.emulated().is_none_or(|(e, _)| self.lib.emulator(e).enabled()))
            .collect();
        v.sort_by(|&a, &b| {
            let (ga, gb) = (&games[a], &games[b]);
            gb.last_played.cmp(&ga.last_played).then_with(|| ga.name.to_lowercase().cmp(&gb.name.to_lowercase()))
        });
        v
    }

    fn game_idx(&self, id: &str) -> Option<usize> {
        self.lib.games.iter().position(|g| g.id == id)
    }

    fn dirs(&self, emulator: Emulator) -> eglantine::Dirs {
        eglantine::dirs(emulator, self.lib.emulator(emulator))
    }

    fn start(&mut self, id: String) {
        let Some(gi) = self.game_idx(&id) else { return };
        if let Some((emulator, _)) = self.lib.games[gi].source.emulated().filter(|(e, _)| e.is_eden()) {
            let users = eglantine::profiles(&self.dirs(emulator).data);
            if !users.is_empty() {
                // The pictures may have been changed in the emulator since the last time.
                for p in users.iter().filter_map(|u| u.picture.as_ref()) {
                    self.ctx.forget_image(&to_uri(&p.display().to_string()));
                }
                let idx = self
                    .lib
                    .emulator(emulator)
                    .last_profile
                    .as_ref()
                    .and_then(|n| users.iter().position(|u| u.name == *n))
                    .unwrap_or(0);
                self.modal = Some(Modal::Profile { game: id, idx, users, islands: None });
                return;
            }
        }
        self.launch(&id, None);
    }

    /// A user was chosen in the picker: who plays, then (Animal Crossing) on which island.
    /// Returns the next picker to show (if any).
    fn pick_user(&mut self, game: String, users: Vec<eglantine::Profile>, islands: Option<IslandPick>, idx: usize) -> Option<Modal> {
        let user = users.get(idx).map(|u| (idx, u.name.clone()))?;
        let ids: Vec<&str> = users.iter().map(|u| u.id.as_str()).collect();
        let ask = game == islands::GAME_ID && self.lib.eglantine.islands && users.len() > 1;
        let result = match islands {
            None if !ask => {
                self.launch(&game, Some(user));
                return None;
            }
            None => match Islands::new(&self.dirs(Emulator::Eglantine)).and_then(|i| i.existing(&ids)) {
                Ok(exists) => return Some(Modal::Profile { game, idx, users, islands: Some(IslandPick { player: user, exists }) }),
                Err(e) => Err(e),
            },
            Some(pick) => self.prepare_island(&ids, idx).map(|_| self.launch(&game, Some(pick.player))),
        };
        if let Err(e) = result {
            self.notify(format!("Jeu non lancé : {e}"));
        }
        None
    }

    fn prepare_island(&self, ids: &[&str], idx: usize) -> Result<(), String> {
        if system::is_running(&self.lib.eglantine.exe)? {
            return Err("ferme d'abord Eglantine".into());
        }
        Islands::new(&self.dirs(Emulator::Eglantine))?.activate(ids[0], ids[idx])
    }

    /// `user` = (index, name) of the user of the emulator.
    fn launch(&mut self, id: &str, user: Option<(usize, String)>) {
        let Some(gi) = self.game_idx(id) else { return };
        let game = self.lib.games[gi].clone();
        let mut note = String::new();
        let emulator = game.source.emulated().map(|(e, _)| e);
        if let Some(emulator) = emulator.filter(|e| e.is_eden() && self.lib.controls.enabled) {
            let players = self.pad.eglantine_players(&self.lib.controls);
            if !players.is_empty() {
                let file = self.dirs(emulator).config_file;
                match eglantine::write_controls(&file, &players) {
                    Ok(()) => note = format!(" · manette{} configurée{}", plural(players.len()), plural(players.len())),
                    Err(e) => note = format!(" · config manette non écrite ({e})"),
                }
            }
        }
        system::allow_focus();
        match launcher::launch(&game, &self.lib, user.as_ref().map(|u| u.0)) {
            Ok(pid) => {
                if let Some(pid) = pid {
                    system::focus_game(pid);
                }
                self.gate.launched = Some(Instant::now());
                self.launched = true;
                self.lib.games[gi].last_played = Some(now());
                if let (Some(emulator), Some((_, name))) = (emulator, &user) {
                    self.lib.emulator_mut(emulator).last_profile = Some(name.clone());
                }
                let who = user.map(|u| format!(" · {}", u.1)).unwrap_or_default();
                self.notify(format!("Lancement de {}{who}{note}", game.name));
                self.selected = 0;
                self.scroll_to_selected = true;
                self.save();
            }
            Err(e) => self.notify(format!("Erreur : {e}")),
        }
    }

    fn open_discord(&mut self) {
        system::allow_focus();
        match launcher::discord() {
            Ok(()) => {
                // Like for a game: ignore the controller until its window is there.
                self.gate.launched = Some(Instant::now());
                self.notify("Ouverture de Discord");
            }
            Err(e) => self.notify(e),
        }
    }

    fn open_audio(&mut self) {
        match audio::devices() {
            Ok(devices) if devices.is_empty() => self.notify("Aucun périphérique audio"),
            Ok(devices) => {
                let idx = devices.iter().position(|d| d.sounds).unwrap_or(0);
                self.modal = Some(Modal::Audio { idx, devices });
            }
            Err(e) => self.notify(format!("Erreur : {e}")),
        }
    }

    /// Every app uses this device from now on. The window stays open to choose the other one too.
    fn pick_audio(&mut self, idx: usize, devices: Vec<audio::Device>) -> Option<Modal> {
        let device = devices.get(idx)?;
        match audio::select(device) {
            Ok(()) => self.notify(format!("{} : {}", if device.kind == Kind::Output { "Sortie" } else { "Micro" }, device.name)),
            Err(e) => self.notify(format!("Erreur : {e}")),
        }
        let id = device.id.clone();
        let devices = audio::devices().unwrap_or(devices);
        let idx = devices.iter().position(|d| d.id == id).unwrap_or(0);
        (!devices.is_empty()).then_some(Modal::Audio { idx, devices })
    }

    fn collect_input(&mut self, ctx: &egui::Context) -> Vec<Nav> {
        let mut navs = self.pad.poll();
        if !self.gate.open(ctx.input(|i| i.focused)) {
            navs.clear();
            self.pad.clear_input();
        }
        let typing = ctx.wants_keyboard_input();
        if self.screen == Screen::Library && !typing {
            ctx.input(|i| {
                let map = [
                    (Key::ArrowUp, Nav::Up),
                    (Key::ArrowDown, Nav::Down),
                    (Key::ArrowLeft, Nav::Left),
                    (Key::ArrowRight, Nav::Right),
                    (Key::Enter, Nav::Accept),
                    (Key::Space, Nav::Accept),
                    (Key::Escape, Nav::Back),
                    (Key::I, Nav::Details),
                ];
                for (k, n) in map {
                    if i.key_pressed(k) {
                        navs.push(n);
                    }
                }
            });
        }
        if ctx.input(|i| i.key_pressed(Key::F11)) {
            self.toggle_fullscreen(ctx);
        }
        navs
    }

    fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.fullscreen = !self.fullscreen;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        if !self.fullscreen && !std::mem::replace(&mut self.sized, true) {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(WINDOW_SIZE.into()));
        }
    }

    fn handle(&mut self, nav: Nav) {
        if let Some(modal) = self.modal.take() {
            self.modal = self.handle_modal(modal, nav);
            return;
        }
        if nav == Nav::Power {
            self.modal = Some(Modal::Power { idx: 0 });
            return;
        }
        if self.screen == Screen::Settings {
            let i = TABS.iter().position(|(t, _)| *t == self.tab).unwrap_or(0);
            match nav {
                Nav::Back | Nav::Menu => self.leave_settings(),
                Nav::Left | Nav::PrevTab => self.tab = TABS[i.saturating_sub(1)].0,
                Nav::Right | Nav::NextTab => self.tab = TABS[(i + 1).min(TABS.len() - 1)].0,
                _ => {}
            }
            return;
        }
        let vis = self.visible();
        let n = vis.len();
        let cols = self.cols.max(1);
        let before = self.selected;
        match nav {
            Nav::Left => self.selected = self.selected.saturating_sub(1),
            Nav::Right => self.selected = (self.selected + 1).min(n.saturating_sub(1)),
            Nav::Up => self.selected = self.selected.saturating_sub(cols),
            Nav::Down => {
                if self.selected + cols < n {
                    self.selected += cols
                }
            }
            Nav::Accept => {
                if let Some(&gi) = vis.get(self.selected) {
                    self.start(self.lib.games[gi].id.clone());
                }
            }
            Nav::Details => {
                if let Some(&gi) = vis.get(self.selected) {
                    self.open_details(gi);
                }
            }
            Nav::Menu => self.screen = Screen::Settings,
            Nav::Discord => self.open_discord(),
            Nav::PrevTab if cfg!(windows) => self.open_audio(),
            Nav::Back | Nav::Power | Nav::PrevTab | Nav::NextTab => {}
        }
        if before != self.selected {
            self.scroll_to_selected = true;
        }
    }

    fn open_details(&mut self, gi: usize) {
        let g = &self.lib.games[gi];
        self.modal = Some(Modal::Details {
            game: g.id.clone(),
            idx: 0,
            name: g.name.clone(),
            cover: g.cover.clone().unwrap_or_default(),
        });
    }

    fn handle_modal(&mut self, modal: Modal, nav: Nav) -> Option<Modal> {
        match modal {
            Modal::Profile { game, mut idx, users, islands } => {
                match nav {
                    Nav::Up | Nav::Left => idx = idx.saturating_sub(1),
                    Nav::Down | Nav::Right => idx = (idx + 1).min(users.len().saturating_sub(1)),
                    Nav::Accept => return self.pick_user(game, users, islands, idx),
                    Nav::Back => return None,
                    _ => {}
                }
                Some(Modal::Profile { game, idx, users, islands })
            }
            Modal::Details { game, mut idx, name, cover } => {
                match nav {
                    Nav::Up | Nav::Left => idx = idx.saturating_sub(1),
                    Nav::Down | Nav::Right => idx = (idx + 1).min(DETAIL_ACTIONS.len() - 1),
                    Nav::Accept => return self.detail_action(game, idx, name, cover),
                    Nav::Back | Nav::Details => return None,
                    _ => {}
                }
                Some(Modal::Details { game, idx, name, cover })
            }
            Modal::Power { mut idx } => {
                match nav {
                    Nav::Up | Nav::Left => idx = idx.saturating_sub(1),
                    Nav::Down | Nav::Right => idx = (idx + 1).min(POWER_ITEMS.len() - 1),
                    Nav::Accept => {
                        self.power_action(idx);
                        return None;
                    }
                    Nav::Back | Nav::Power => return None,
                    _ => {}
                }
                Some(Modal::Power { idx })
            }
            Modal::Audio { mut idx, devices } => {
                match nav {
                    Nav::Up | Nav::Down | Nav::Left | Nav::Right => {
                        idx = move_audio(idx, devices.iter().filter(|d| d.kind == Kind::Output).count(), devices.len(), nav)
                    }
                    Nav::Accept => return self.pick_audio(idx, devices),
                    Nav::Back | Nav::PrevTab => return None,
                    _ => {}
                }
                Some(Modal::Audio { idx, devices })
            }
            // Controller presses are captured in `update`, not used for navigation.
            m @ Modal::Remap { .. } => Some(m),
        }
    }

    /// Returns the modal to keep open (if any).
    fn detail_action(&mut self, game: String, idx: usize, name: String, cover: String) -> Option<Modal> {
        let gi = self.game_idx(&game)?;
        match idx {
            0 => {
                self.start(game);
                return self.modal.take();
            }
            1 => {
                let g = &mut self.lib.games[gi];
                g.name = if name.trim().is_empty() { g.name.clone() } else { name.trim().to_string() };
                g.cover = Some(cover.trim().to_string()).filter(|c| !c.is_empty());
                self.notify("Modifications enregistrées");
            }
            2 => {
                self.lib.games[gi].hidden = true;
                self.notify("Jeu masqué (réaffichable dans Réglages)");
                self.save();
                return None;
            }
            3 => {
                if self.lib.games[gi].detected {
                    self.notify("Jeu trouvé par une recherche : utilise « Masquer »");
                } else {
                    self.lib.games.remove(gi);
                    self.save();
                    return None;
                }
            }
            _ => return None,
        }
        self.save();
        Some(Modal::Details { game, idx, name, cover })
    }

    fn power_action(&mut self, idx: usize) {
        self.save();
        match POWER_ITEMS.get(idx) {
            Some((_, Some(action))) => {
                if let Err(e) = system::power(*action) {
                    self.notify(format!("Erreur : {e}"));
                }
            }
            Some(("Quitter Game Library", None)) => self.quit = true,
            _ => {}
        }
    }

    /// Back to the games page, fullscreen and in front (after wake / unlock).
    fn go_home(&mut self, ctx: &egui::Context) {
        self.screen = Screen::Library;
        if !matches!(self.modal, Some(Modal::Remap { .. })) {
            self.modal = None;
        }
        self.selected = 0;
        self.scroll_to_selected = true;
        self.fullscreen = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    fn leave_settings(&mut self) {
        self.screen = Screen::Library;
        self.save();
    }

    /// While remapping, the next controller press becomes the binding.
    fn capture_remap(&mut self, ctx: &egui::Context) {
        let Some(Modal::Remap { key }) = &self.modal else { return };
        let key = key.clone();
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.modal = None;
            return;
        }
        if let Some(input) = self.pad.take_input() {
            self.lib.controls.map.insert(key, input);
            self.modal = None;
            self.save();
        }
    }
}

const DETAIL_ACTIONS: [&str; 5] = ["▶  Jouer", "Enregistrer", "Masquer", "Supprimer", "Fermer"];

/// Two lists side by side, one after the other in the same vector: the first has `outputs` devices.
fn move_audio(idx: usize, outputs: usize, total: usize, nav: Nav) -> usize {
    let (first, last) = if idx < outputs { (0, outputs) } else { (outputs, total) };
    match nav {
        Nav::Up => idx.saturating_sub(1).max(first),
        Nav::Down => (idx + 1).min(last - 1),
        Nav::Right if idx < outputs && outputs < total => (outputs + idx).min(total - 1),
        Nav::Left if idx >= outputs && outputs > 0 => (idx - outputs).min(outputs - 1),
        _ => idx,
    }
}

fn island_name(user: &str) -> String {
    let vowel = user.chars().next().is_some_and(|c| "aàâeéèêiîoôuyh".contains(c.to_ascii_lowercase()));
    format!("Île {}{user}", if vowel { "d'" } else { "de " })
}

fn plural(n: usize) -> &'static str {
    if n > 1 { "s" } else { "" }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.resumed.swap(false, Ordering::SeqCst) && self.lib.settings.return_home {
            self.go_home(ctx);
        }
        let navs = self.collect_input(ctx);
        if matches!(self.modal, Some(Modal::Remap { .. })) {
            self.capture_remap(ctx);
        } else {
            for nav in navs {
                self.handle(nav);
            }
        }
        // Keep polling the controller even without mouse activity.
        ctx.request_repaint_after(Duration::from_millis(33));

        if self.screen == Screen::Library {
            let game = self.visible().get(self.selected).map(|&gi| &self.lib.games[gi]);
            self.ambient.paint(ctx, &ctx.layer_painter(egui::LayerId::background()), ctx.screen_rect(), game);
        }
        self.top_bar(ctx);
        if self.pad.available() {
            self.bottom_bar(ctx);
        }
        match self.screen {
            Screen::Library => self.library_ui(ctx),
            Screen::Settings => self.settings_ui(ctx),
        }
        self.modal_ui(ctx);
        self.toast(ctx);
        self.sounds(ctx);
        if self.quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        debug_screenshot(ctx);
    }
}

/// `GAMELIB_SCREENSHOT=out.png` saves a capture of the window after a few seconds, then quits.
fn debug_screenshot(ctx: &egui::Context) {
    let Ok(path) = std::env::var("GAMELIB_SCREENSHOT") else { return };
    let start = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(egui::Id::new("shot_start"), Instant::now));
    let sent = egui::Id::new("shot_sent");
    if start.elapsed() > Duration::from_secs(6) && !ctx.data(|d| d.get_temp::<bool>(sent).unwrap_or(false)) {
        ctx.data_mut(|d| d.insert_temp(sent, true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
    }
    ctx.input(|i| {
        for e in &i.raw.events {
            if let egui::Event::Screenshot { image, .. } = e {
                let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
                if let Some(img) = image::RgbaImage::from_raw(image.size[0] as u32, image.size[1] as u32, bytes) {
                    let _ = img.save(&path);
                }
                std::process::exit(0);
            }
        }
    });
}

// ---------- drawing ----------

/// Size of the window when it is not fullscreen.
pub const WINDOW_SIZE: [f32; 2] = [1280.0, 800.0];

const COVER_FILES: &[&str] = &["png", "apng", "jpg", "jpeg", "webp", "gif"];

/// Number of cards in a row and their width: the row is always full, with larger cards on large screens.
fn card_width(avail: f32) -> (usize, f32) {
    let wanted = (avail * 0.125).clamp(CARD_W, 300.0);
    let cols = (((avail + GAP) / (wanted + GAP)) as usize).max(1);
    (cols, (avail - GAP * (cols - 1) as f32) / cols as f32)
}

fn last_played(time: Option<u64>, now: u64) -> String {
    let Some(time) = time else { return "Jamais lancé".into() };
    let minutes = now.saturating_sub(time) / 60;
    match (minutes, minutes / 60, minutes / 1440) {
        (0, ..) => "Lancé à l'instant".into(),
        (m, 0, _) => format!("Lancé il y a {m} min"),
        (_, h, 0) => format!("Lancé il y a {h} h"),
        (_, _, 1) => "Lancé hier".into(),
        (_, _, d @ 2..=59) => format!("Lancé il y a {d} jours"),
        (_, _, d) => format!("Lancé il y a {} mois", d / 30),
    }
}

fn load(ui: &egui::Ui, uris: &[String]) -> Option<egui::load::SizedTexture> {
    for uri in uris {
        match ui.ctx().try_load_texture(uri, TextureOptions::LINEAR, SizeHint::default()) {
            Ok(TexturePoll::Ready { texture }) => return Some(anim::texture(ui.ctx(), uri).unwrap_or(texture)),
            Ok(TexturePoll::Pending { .. }) => return None,
            Err(_) => continue,
        }
    }
    None
}

fn paint_cover(ui: &egui::Ui, rect: Rect, game: &Game, rounding: f32) {
    let painter = ui.painter_at(rect.expand(1.0));
    match load(ui, &game.cover_candidates()) {
        Some(tex) => {
            egui::Image::from_texture(tex).uv(cover_uv(tex.size, rect)).rounding(rounding).paint_at(ui, rect);
        }
        None => {
            let (top, bottom) = name_colors(&game.name);
            painter.rect_filled(rect, rounding, bottom);
            gradient(&painter, rect.shrink2(Vec2::new(0.0, rounding)), top, bottom, true);
            painter.rect_filled(Rect::from_min_size(rect.min, Vec2::new(rect.width(), rounding * 2.0)), rounding, top);
            let galley = painter.layout(game.name.clone(), bold(rect.width() / 8.0), Color32::WHITE, rect.width() - 28.0);
            painter.galley(rect.center() - galley.size() / 2.0, galley, Color32::WHITE);
        }
    }
}

impl App {
    fn top_bar(&mut self, ctx: &egui::Context) {
        // On macOS the title bar is transparent: leave room for the window buttons.
        let left = if cfg!(target_os = "macos") && !self.fullscreen { 78.0 } else { 0.0 };
        egui::TopBottomPanel::top("top")
            .frame(egui::Frame::none().fill(self.page_fill()).inner_margin(Margin { left: SIDE + left, right: SIDE, top: 22.0, bottom: 10.0 }))
            .show_separator_line(false)
            .show(ctx, |ui| {
                let drag = ui.interact(ui.max_rect(), ui.id().with("drag"), Sense::click_and_drag());
                if drag.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                ui.horizontal(|ui| {
                    if self.screen == Screen::Library {
                        ui.label(RichText::new("Jeux").font(bold(18.0)).color(Color32::from_white_alpha(170)));
                    } else {
                        ui.label(RichText::new("Réglages").font(bold(28.0)).color(LABEL));
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if self.screen == Screen::Library {
                            if power_button(ui).clicked() {
                                self.modal = Some(Modal::Power { idx: 0 });
                            }
                            if circle_button(ui, "⚙", "Réglages").clicked() {
                                self.screen = Screen::Settings;
                            }
                            if picture_button(ui, egui::include_image!("../assets/discord.png"), "Discord").clicked() {
                                self.open_discord();
                            }
                            if cfg!(windows) && sound_button(ui).clicked() {
                                self.open_audio();
                            }
                        } else if pill(ui, "Terminé", true, false).clicked() {
                            self.leave_settings();
                        }
                    });
                });
            });
    }

    fn bottom_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("bottom")
            .frame(egui::Frame::none().fill(self.page_fill()).inner_margin(Margin::symmetric(SIDE, 14.0)))
            .show_separator_line(false)
            .show(ctx, |ui| {
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let hints: &[(&str, &str)] = match (&self.screen, &self.modal) {
                        (_, Some(Modal::Remap { .. })) => &[],
                        (_, Some(Modal::Power { .. })) => &[("B", "Annuler"), ("A", "Valider")],
                        (_, Some(Modal::Audio { .. })) => &[("B", "Fermer"), ("A", "Choisir")],
                        (Screen::Settings, _) => &[("Select", "Alimentation"), ("B", "Retour"), ("LB / RB", "Onglet")],
                        (_, Some(Modal::Profile { .. })) => &[("B", "Annuler"), ("A", "Jouer")],
                        (_, Some(_)) => &[("B", "Fermer"), ("A", "Valider")],
                        _ if cfg!(windows) => {
                            &[("Select", "Alimentation"), ("Start", "Réglages"), ("LB", "Son"), ("Y", "Discord"), ("X", "Détails"), ("A", "Jouer")]
                        }
                        _ => &[("Select", "Alimentation"), ("Start", "Réglages"), ("Y", "Discord"), ("X", "Détails"), ("A", "Jouer")],
                    };
                    for (k, l) in hints {
                        ui.label(RichText::new(*l).size(14.0).color(SECONDARY));
                        keycap(ui, k);
                        ui.add_space(14.0);
                    }
                });
            });
    }

    /// The games page shows its background through the bars.
    fn page_fill(&self) -> Color32 {
        if self.screen == Screen::Library { Color32::TRANSPARENT } else { BG }
    }

    /// Name of the selected game, above the grid.
    fn hero(&self, ui: &mut egui::Ui, gi: usize) {
        let game = &self.lib.games[gi];
        let source = match game.source {
            Source::Steam { .. } => "Steam",
            Source::Riot { .. } => "Riot Games",
            Source::Eglantine { .. } => Emulator::Eglantine.name(),
            Source::Lichii { .. } => Emulator::Lichii.name(),
            Source::FullDex { .. } => Emulator::FullDex.name(),
            Source::Manual { .. } => "Application",
        };
        egui::Frame::none().inner_margin(Margin { left: SIDE, right: SIDE, top: 10.0, bottom: 4.0 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.add(egui::Label::new(RichText::new(&game.name).font(bold(40.0)).color(LABEL)).truncate().selectable(false));
            let text = format!("{source}  ·  {}", last_played(game.last_played, now()));
            ui.add(egui::Label::new(RichText::new(text).size(16.0).color(Color32::from_white_alpha(170))).selectable(false));
        });
    }

    /// Plays the sound of what changed on screen since the last frame.
    fn sounds(&mut self, ctx: &egui::Context) {
        let (window, index) = match &self.modal {
            None if self.screen == Screen::Settings => (0, self.tab as usize),
            None => (0, self.selected),
            Some(Modal::Profile { idx, islands, .. }) => (1 + islands.is_some() as u8, *idx),
            Some(Modal::Details { idx, .. }) => (3, *idx),
            Some(Modal::Remap { .. }) => (4, 0),
            Some(Modal::Power { idx }) => (5, *idx),
            Some(Modal::Audio { idx, .. }) => (6, *idx),
        };
        let place = Place { screen: (self.screen == Screen::Settings) as u8, window, index };
        let before = std::mem::replace(&mut self.place, place);
        let launched = std::mem::take(&mut self.launched);
        let sound = if launched { Some(Sound::Launch) } else { sound::between(before, place) };
        if let Some(sound) = sound.filter(|_| self.lib.settings.sounds && ctx.input(|i| i.focused)) {
            self.pad.play(sound);
        }
    }

    fn library_ui(&mut self, ctx: &egui::Context) {
        let vis = self.visible();
        if self.selected >= vis.len() {
            self.selected = vis.len().saturating_sub(1);
        }
        egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx, |ui| {
            if vis.is_empty() {
                ui.add_space(ui.available_height() * 0.32);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("Aucun jeu").font(bold(30.0)).color(LABEL));
                    ui.add_space(4.0);
                    ui.label(RichText::new("Recherche tes jeux ou ajoute-les dans les Réglages.").size(16.0).color(SECONDARY));
                    ui.add_space(16.0);
                    if pill(ui, "Ouvrir les Réglages", true, false).clicked() {
                        self.tab = Tab::Games;
                        self.screen = Screen::Settings;
                    }
                });
                return;
            }
            self.hero(ui, vis[self.selected]);
            self.grid(ui, &vis);
        });
    }

    fn grid(&mut self, ui: &mut egui::Ui, vis: &[usize]) {
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            egui::Frame::none().inner_margin(Margin { left: SIDE, right: SIDE, top: 24.0, bottom: 30.0 }).show(ui, |ui| {
                let avail = ui.available_width();
                let width;
                (self.cols, width) = card_width(avail);
                let size = Vec2::new(width, width * 1.5);
                let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
                let mut focused: Option<(Rect, usize, f32)> = None;
                let mut double = None;
                let mut details = None;
                for (row, chunk) in vis.chunks(self.cols).enumerate() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = GAP;
                        for (c, &gi) in chunk.iter().enumerate() {
                            let pos = row * self.cols + c;
                            let (rect, resp) = ui.allocate_exact_size(size + Vec2::new(0.0, 34.0), Sense::click());
                            let sel = pos == self.selected;
                            let t = ui.ctx().animate_bool_with_time(egui::Id::new(("focus", &self.lib.games[gi].id)), sel, 0.16);
                            let card = Rect::from_min_size(rect.min, size);
                            if sel {
                                focused = Some((card, gi, t));
                            } else {
                                self.paint_card(ui, card, gi, t);
                            }
                            if resp.hovered() && moved && self.modal.is_none() {
                                self.selected = pos;
                            }
                            if resp.clicked() {
                                self.selected = pos;
                            }
                            if resp.double_clicked() {
                                double = Some(gi);
                            }
                            if resp.secondary_clicked() {
                                self.selected = pos;
                                details = Some(gi);
                            }
                            if sel && self.scroll_to_selected {
                                resp.scroll_to_me(Some(Align::Center));
                                self.scroll_to_selected = false;
                            }
                        }
                    });
                    ui.add_space(14.0);
                }
                // The focused card is painted last so it sits above its neighbours.
                if let Some((card, gi, t)) = focused {
                    self.paint_card(ui, card, gi, t);
                }
                if let Some(gi) = double {
                    self.start(self.lib.games[gi].id.clone());
                }
                if let Some(gi) = details {
                    self.open_details(gi);
                }
            });
        });
    }

    /// `t` = focus animation (0 = idle, 1 = focused): the card grows and glows like on Apple TV.
    fn paint_card(&self, ui: &egui::Ui, card: Rect, gi: usize, t: f32) {
        let game = &self.lib.games[gi];
        let scaled = Rect::from_center_size(card.center(), card.size() * (1.0 + 0.09 * t));
        let r = 14.0;
        if t > 0.0 {
            let glow = egui::epaint::Shadow {
                offset: Vec2::new(0.0, 14.0 * t),
                blur: 40.0 * t,
                spread: 2.0 * t,
                color: Color32::from_white_alpha((38.0 * t) as u8),
            };
            ui.painter().add(glow.as_shape(scaled, r));
        }
        paint_cover(ui, scaled, game, r);
        if t < 1.0 {
            // The other games step back a little.
            ui.painter().rect_filled(scaled, r, Color32::from_black_alpha((70.0 * (1.0 - t)) as u8));
        }
        if t > 0.0 {
            ui.painter().rect_stroke(scaled.expand(4.0 * t), r + 4.0, Stroke::new(3.0_f32, Color32::from_white_alpha((235.0 * t) as u8)));
        }
        let label_y = card.bottom() + 12.0 + (card.height() * 0.045 + 2.0) * t;
        let color = if t > 0.5 { LABEL } else { Color32::from_white_alpha(150) };
        let mut text = egui::text::LayoutJob::simple_singleline(game.name.clone(), FontId::proportional(14.0), color);
        text.wrap = egui::text::TextWrapping::truncate_at_width(card.width());
        let galley = ui.painter().layout_job(text);
        ui.painter().galley(Pos2::new(card.left(), label_y), galley, color);
    }

    fn modal_ui(&mut self, ctx: &egui::Context) {
        let Some(modal) = self.modal.take() else { return };
        egui::Area::new(egui::Id::new("dim")).fixed_pos(Pos2::ZERO).order(egui::Order::Middle).show(ctx, |ui| {
            let r = ctx.screen_rect();
            ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(190));
            ui.allocate_rect(r, Sense::click());
        });
        let mut next = Some(modal);
        let mut action: Option<usize> = None;
        egui::Window::new("modal")
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .order(egui::Order::Foreground)
            .frame(egui::Frame::window(&ctx.style()).fill(SURFACE).inner_margin(Margin::same(32.0)).rounding(24.0).stroke(Stroke::NONE))
            .show(ctx, |ui| match next.as_mut().unwrap() {
                Modal::Profile { game, idx, users, islands } => {
                    let gname = self.game_idx(game).map(|i| self.lib.games[i].name.clone()).unwrap_or_default();
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(if islands.is_some() { "Quelle île ?" } else { "Qui joue ?" }).font(bold(32.0)).color(LABEL));
                        ui.label(RichText::new(match islands {
                            Some(i) => format!("{gname} · {} joue", i.player.1),
                            None => gname,
                        }).size(16.0).color(SECONDARY));
                    });
                    ui.add_space(26.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 26.0;
                        let width = users.len() as f32 * 156.0 - 26.0;
                        ui.add_space(((ui.available_width() - width) / 2.0).max(0.0));
                        for (i, user) in users.iter().enumerate() {
                            let name = &user.name;
                            let (rect, resp) = ui.allocate_exact_size(Vec2::new(130.0, if islands.is_some() { 192.0 } else { 170.0 }), Sense::click());
                            let sel = i == *idx;
                            let t = ui.ctx().animate_bool_with_time(egui::Id::new(("prof", i)), sel, 0.16);
                            let c = rect.center_top() + Vec2::new(0.0, 62.0);
                            let rad = 52.0 + 6.0 * t;
                            let (top, bottom) = name_colors(name);
                            if t > 0.0 {
                                let glow = egui::epaint::Shadow {
                                    offset: Vec2::ZERO,
                                    blur: 34.0 * t,
                                    spread: 0.0,
                                    color: Color32::from_white_alpha((40.0 * t) as u8),
                                };
                                ui.painter().add(glow.as_shape(Rect::from_center_size(c, Vec2::splat(rad * 2.0)), rad));
                            }
                            let uri = user.picture.as_ref().map(|p| to_uri(&p.display().to_string()));
                            if let Some(tex) = load(ui, uri.as_slice()) {
                                let r = Rect::from_center_size(c, Vec2::splat(rad * 2.0));
                                egui::Image::from_texture(tex).uv(cover_uv(tex.size, r)).rounding(rad).paint_at(ui, r);
                            } else {
                                ui.painter().circle_filled(c, rad, bottom);
                                ui.painter().circle_filled(c - Vec2::new(0.0, rad * 0.12), rad * 0.86, top.gamma_multiply(0.6));
                                let initial = name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
                                ui.painter().text(c, Align2::CENTER_CENTER, initial, bold(46.0), Color32::WHITE);
                            }
                            if t > 0.0 {
                                ui.painter().circle_stroke(c, rad + 5.0, Stroke::new(3.0_f32, Color32::from_white_alpha((255.0 * t) as u8)));
                            }
                            ui.painter().text(
                                rect.center_top() + Vec2::new(0.0, 154.0),
                                Align2::CENTER_CENTER,
                                if islands.is_some() { island_name(name) } else { name.clone() },
                                FontId::proportional(17.0),
                                if sel { LABEL } else { SECONDARY },
                            );
                            if islands.as_ref().is_some_and(|p| !p.exists[i]) {
                                ui.painter().text(
                                    rect.center_top() + Vec2::new(0.0, 177.0),
                                    Align2::CENTER_CENTER,
                                    "Nouvelle",
                                    FontId::proportional(13.0),
                                    SECONDARY,
                                );
                            }
                            if resp.hovered() {
                                *idx = i;
                            }
                            if resp.clicked() {
                                action = Some(i);
                            }
                        }
                    });
                }
                Modal::Details { game, idx, name, cover } => {
                    let Some(g) = self.game_idx(game).map(|i| self.lib.games[i].clone()) else { return };
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(160.0, 240.0), Sense::hover());
                        paint_cover(ui, rect, &g, 14.0);
                        ui.add_space(20.0);
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&g.name).font(bold(28.0)).color(LABEL));
                            let src = match &g.source {
                                Source::Steam { app_id } => format!("Steam · {app_id}"),
                                Source::Riot { product, .. } => format!("Riot Games · {product}"),
                                Source::Eglantine { rom } => format!("Eglantine · {}", rom.display()),
                                Source::Lichii { rom } => format!("Lichii · {}", rom.display()),
                                Source::FullDex { rom } => format!("FullDex · {}", rom.display()),
                                Source::Manual { exe, .. } => exe.display().to_string(),
                            };
                            ui.label(RichText::new(src).size(13.0).color(SECONDARY));
                            ui.add_space(12.0);
                            ui.label(RichText::new("NOM").size(12.0).color(SECONDARY));
                            ui.add(egui::TextEdit::singleline(name).desired_width(380.0).margin(Margin::symmetric(10.0, 8.0)));
                            ui.add_space(4.0);
                            ui.label(RichText::new("JAQUETTE (URL OU FICHIER)").size(12.0).color(SECONDARY));
                            ui.horizontal(|ui| {
                                ui.add(egui::TextEdit::singleline(cover).desired_width(270.0).margin(Margin::symmetric(10.0, 8.0)));
                                if ui.button("Parcourir…").clicked() {
                                    if let Some(p) = rfd::FileDialog::new().add_filter("Image", COVER_FILES).pick_file() {
                                        *cover = p.display().to_string();
                                    }
                                }
                            });
                        });
                    });
                    ui.add_space(20.0);
                    ui.horizontal_wrapped(|ui| {
                        for (i, a) in DETAIL_ACTIONS.iter().enumerate() {
                            let r = pill(ui, a, i == *idx, i == 3);
                            if r.hovered() {
                                *idx = i;
                            }
                            if r.clicked() {
                                action = Some(i);
                            }
                        }
                    });
                }
                Modal::Power { idx } => {
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("Alimentation").font(bold(26.0)).color(LABEL));
                        ui.add_space(14.0);
                        for (i, (label, _)) in POWER_ITEMS.iter().enumerate() {
                            let r = menu_item(ui, label, i == *idx);
                            if r.hovered() {
                                *idx = i;
                            }
                            if r.clicked() {
                                action = Some(i);
                            }
                        }
                    });
                }
                Modal::Audio { idx, devices } => {
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("Son et micro").font(bold(26.0)).color(LABEL));
                        ui.label(RichText::new("Pour Discord, les jeux et toutes les apps").size(16.0).color(SECONDARY));
                    });
                    ui.add_space(18.0);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 28.0;
                        for (title, kind) in [("SORTIE", Kind::Output), ("MICRO", Kind::Microphone)] {
                            ui.vertical(|ui| {
                                ui.set_width(400.0);
                                ui.label(RichText::new(title).size(12.0).color(SECONDARY));
                                ui.add_space(4.0);
                                for (i, d) in devices.iter().enumerate().filter(|(_, d)| d.kind == kind) {
                                    let tag = match (d.sounds, d.calls) {
                                        (true, true) => "Partout",
                                        (true, false) => "Jeux et apps",
                                        (false, true) => "Discord",
                                        (false, false) => "",
                                    };
                                    let r = choice_item(ui, &d.name, tag, i == *idx);
                                    if r.hovered() && ui.input(|i| i.pointer.is_moving()) {
                                        *idx = i;
                                    }
                                    if r.clicked() {
                                        action = Some(i);
                                    }
                                }
                                if !devices.iter().any(|d| d.kind == kind) {
                                    ui.label(RichText::new("Aucun").size(16.0).color(SECONDARY));
                                }
                            });
                        }
                    });
                }
                Modal::Remap { key } => {
                    let label = SWITCH_BUTTONS.iter().find(|(k, _)| k == key).map(|(_, l)| *l).unwrap_or("");
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("🎮").size(40.0).color(LABEL));
                        ui.add_space(6.0);
                        ui.label(RichText::new(format!("Bouton « {label} »")).font(bold(26.0)).color(LABEL));
                        ui.label(RichText::new("Appuie sur le bouton de ta manette à utiliser.").size(16.0).color(SECONDARY));
                        ui.add_space(18.0);
                        if pill(ui, "Annuler", false, false).clicked() {
                            action = Some(0);
                        }
                    });
                }
            });

        if let Some(i) = action {
            next = match next.take().unwrap() {
                Modal::Profile { game, users, islands, .. } => self.pick_user(game, users, islands, i),
                Modal::Details { game, name, cover, .. } => self.detail_action(game, i, name, cover),
                Modal::Remap { .. } => None,
                Modal::Audio { devices, .. } => self.pick_audio(i, devices),
                Modal::Power { .. } => {
                    self.power_action(i);
                    None
                }
            };
        }
        // A modal opened meanwhile (ex: profile picker from "Jouer") wins.
        if self.modal.is_none() {
            self.modal = next;
        }
    }

    /// Small floating message at the bottom, like a macOS HUD.
    fn toast(&mut self, ctx: &egui::Context) {
        let Some((msg, t)) = &self.status else { return };
        let age = t.elapsed().as_secs_f32();
        if age > 4.0 {
            self.status = None;
            return;
        }
        let alpha = (4.0 - age).clamp(0.0, 0.3) / 0.3;
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("toast")));
        let galley = painter.layout_no_wrap(msg.clone(), FontId::proportional(15.0), LABEL.gamma_multiply(alpha));
        let screen = ctx.screen_rect();
        let size = galley.size() + Vec2::new(44.0, 22.0);
        let rect = Rect::from_center_size(Pos2::new(screen.center().x, screen.bottom() - 90.0), size);
        painter.rect_filled(rect, size.y / 2.0, SURFACE2.gamma_multiply(alpha));
        painter.galley(rect.center() - galley.size() / 2.0, galley, LABEL);
    }

    fn settings_ui(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("tabs")
            .frame(egui::Frame::none().fill(BG).inner_margin(Margin::symmetric(SIDE, 8.0)))
            .show_separator_line(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for (t, label) in TABS {
                        if pill(ui, label, self.tab == t, false).clicked() {
                            self.tab = t;
                        }
                    }
                });
            });
        egui::CentralPanel::default().frame(egui::Frame::none().fill(BG)).show(ctx, |ui| {
            // One scroll position per tab.
            egui::ScrollArea::vertical().id_salt(self.tab as usize).auto_shrink(false).show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.set_max_width(760.0);
                    ui.with_layout(egui::Layout::top_down(Align::Min), |ui| {
                        match self.tab {
                            Tab::Games => {
                                self.settings_search(ui);
                                self.settings_manual(ui);
                                self.settings_hidden(ui);
                            }
                            Tab::Emulator => {
                                Emulator::ALL.into_iter().for_each(|e| self.settings_emulator(ui, e));
                                self.settings_islands(ui);
                            }
                            Tab::Controller => self.settings_controller(ui),
                            Tab::General => self.settings_general(ui),
                        }
                        ui.add_space(40.0);
                    });
                });
            });
        });
    }

    /// Games are only searched when asked here.
    fn settings_search(&mut self, ui: &mut egui::Ui) {
        let ready = Store::ALL.map(|s| (s, self.store_ready(s)));
        let mut search = Vec::new();
        let mut remove = None;
        group(ui, "RECHERCHER DES JEUX", Some("Rien n'est cherché tout seul : relance une recherche après avoir installé ou supprimé un jeu."), |ui| {
            for (store, ready) in ready {
                let count = self.lib.games.iter().filter(|g| g.detected && g.id.starts_with(store.prefix())).count();
                ui.horizontal(|ui| {
                    ui.set_min_height(34.0);
                    ui.label(RichText::new(store.label()).font(bold(15.0)).color(LABEL));
                    let text = match (ready, count) {
                        (_, n) if n > 0 => format!("{n} {}", if n > 1 { "jeux" } else { "jeu" }),
                        (true, _) => "Aucun jeu ajouté".to_string(),
                        (false, _) if matches!(store, Store::Emulator(_)) => "Indique son chemin dans l'onglet Émulateur".to_string(),
                        (false, _) => "Non installé".to_string(),
                    };
                    ui.label(RichText::new(text).color(SECONDARY));
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if ui.add_enabled(ready, egui::Button::new("Rechercher")).clicked() {
                            search.push(store);
                        }
                        if count > 0 && ui.button("Retirer").on_hover_text("Enlève ces jeux de la liste, sans les désinstaller").clicked() {
                            remove = Some(store);
                        }
                    });
                });
                separator(ui);
            }
            if ui.add_enabled(ready.iter().any(|(_, r)| *r), egui::Button::new("Tout rechercher")).clicked() {
                search = ready.iter().filter(|(_, r)| *r).map(|(s, _)| *s).collect();
            }
        });
        if !search.is_empty() {
            self.search(&search);
        }
        if let Some(store) = remove {
            self.lib.merge_detected(store.prefix(), Vec::new());
            self.save();
            self.notify(format!("Jeux {} retirés de la liste", store.label()));
        }
    }

    fn settings_emulator(&mut self, ui: &mut egui::Ui, emulator: Emulator) {
        let name = emulator.name();
        let (footer, profiles) = if emulator.is_eden() {
            let dirs = self.dirs(emulator);
            (format!("Config : {}", dirs.config_file.display()), eglantine::profiles(&dirs.data))
        } else {
            (format!("Dossier des jeux : {}", fulldex::roms_folder(&self.lib.emulator(emulator).exe).display()), Vec::new())
        };
        let footer = Some(footer).filter(|_| self.lib.emulator(emulator).enabled());
        let hint = match emulator {
            Emulator::Eglantine => "Eglantine.app / eglantine.exe",
            Emulator::Lichii => "lichii.exe",
            Emulator::FullDex => "Pokemon Fulldex.exe",
        };
        let games = self.lib.games.iter().filter(|g| g.source.emulated().is_some_and(|(e, _)| e == emulator)).count();
        let m = Margin::symmetric(10.0, 6.0);
        group(ui, &name.to_uppercase(), footer.as_deref(), |ui| {
            let e = self.lib.emulator_mut(emulator);
            ui.label(RichText::new("Application").font(bold(15.0)).color(LABEL));
            ui.horizontal(|ui| {
                let mut s = e.exe.display().to_string();
                if ui.add(egui::TextEdit::singleline(&mut s).hint_text(hint).desired_width(470.0).margin(m)).changed() {
                    e.exe = PathBuf::from(s);
                }
                if ui.button("Parcourir…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_file() {
                        e.exe = p;
                    }
                }
            });
            if !e.enabled() {
                ui.label(RichText::new(format!("Pour utiliser {name}, indique où se trouve l'application.")).color(SECONDARY));
                return;
            }
            separator(ui);
            ui.label(RichText::new("Jeux").font(bold(15.0)).color(LABEL));
            let text = match games {
                0 => "Aucun jeu ajouté : lance une recherche dans l'onglet Jeux.".to_string(),
                n => format!("{n} jeu{} dans la liste. Pour l'actualiser : onglet Jeux.", if n > 1 { "x" } else { "" }),
            };
            ui.label(RichText::new(text).color(SECONDARY));
            if !emulator.is_eden() {
                let text = "Le plein écran et la manette se règlent dans FullDex. La première fois, un jeu 3DS doit être préparé : FullDex s'en charge tout seul, en 5 à 15 minutes.";
                ui.label(RichText::new(text).size(13.0).color(SECONDARY));
                return;
            }
            separator(ui);
            ui.checkbox(&mut e.fullscreen, "Lancer les jeux en plein écran");
            separator(ui);
            ui.label(RichText::new("Profils").font(bold(15.0)).color(LABEL));
            if profiles.is_empty() {
                ui.label(RichText::new(format!("Aucun profil trouvé : crée-les dans {name}.")).color(SECONDARY));
            } else {
                ui.label(RichText::new(profiles.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join("  ·  ")).color(LABEL));
                ui.label(RichText::new("L'app demande « Qui joue ? » avant de lancer un jeu.").size(13.0).color(SECONDARY));
            }
        });
    }

    fn settings_islands(&mut self, ui: &mut egui::Ui) {
        if self.game_idx(islands::GAME_ID).is_some() {
            let islands = Islands::new(&self.dirs(Emulator::Eglantine));
            let footer = match &islands {
                Ok(i) => format!("Copies de sécurité : {}", i.folder().display()),
                Err(e) => format!("Impossible : {e}"),
            };
            group(ui, "ANIMAL CROSSING", Some(&footer), |ui| {
                ui.checkbox(&mut self.lib.eglantine.islands, "Une île par profil");
                ui.label(
                    RichText::new("À partir de deux profils, l'app demande « Quelle île ? » avant de lancer le jeu. Lance-le toujours depuis l'app : ouvert directement dans Eglantine, il reprend la dernière île utilisée.")
                        .size(13.0)
                        .color(SECONDARY),
                );
            });
        }
    }

    fn settings_controller(&mut self, ui: &mut egui::Ui) {
        let names = self.pad.names();
        let mut remap = None;
        let mut reset = false;
        group(
            ui,
            "MANETTE",
            Some("Avant chaque jeu Eglantine ou Lichii, cette config est écrite pour chaque manette branchée (joueur 1, 2…). Une sauvegarde de la config d'origine est gardée."),
            |ui| {
                if names.is_empty() {
                    ui.label(RichText::new("Aucune manette branchée").color(SECONDARY));
                } else {
                    for (i, n) in names.iter().enumerate() {
                        ui.label(RichText::new(format!("Joueur {} : {n}", i + 1)).color(LABEL));
                    }
                }
                ui.checkbox(&mut self.lib.controls.enabled, "Envoyer la config manette à l'émulateur");
                separator(ui);
                egui::Grid::new("mapping").num_columns(3).spacing([24.0, 8.0]).min_col_width(140.0).show(ui, |ui| {
                    for (key, label) in SWITCH_BUTTONS {
                        ui.label(RichText::new(label).font(bold(15.0)).color(LABEL));
                        let current = self.lib.controls.map.get(key).map(|i| i.label()).unwrap_or_else(|| "—".into());
                        ui.label(RichText::new(current).color(SECONDARY));
                        if ui.small_button("Changer").clicked() {
                            remap = Some(key.to_string());
                        }
                        ui.end_row();
                    }
                });
                ui.add_space(6.0);
                if ui.button("Rétablir par défaut").clicked() {
                    reset = true;
                }
            },
        );
        if let Some(key) = remap {
            self.pad.clear_input();
            self.modal = Some(Modal::Remap { key });
        }
        if reset {
            self.lib.controls.map = default_map();
            self.save();
        }
    }

    fn settings_general(&mut self, ui: &mut egui::Ui) {
        let mut autostart = None;
        group(ui, "AFFICHAGE ET DÉMARRAGE", None, |ui| {
            ui.checkbox(&mut self.lib.settings.start_fullscreen, "Ouvrir l'app en plein écran (F11)");
            separator(ui);
            let r = ui.checkbox(
                &mut self.lib.settings.return_home,
                "Mode console : lancer l'app au démarrage, et revenir en plein écran sur la page des jeux après la veille ou le déverrouillage",
            );
            if r.changed() {
                autostart = Some(self.lib.settings.return_home);
            }
            separator(ui);
            ui.checkbox(&mut self.lib.settings.sounds, "Sons de navigation");
        });
        if let Some(on) = autostart {
            match system::set_autostart(on) {
                Ok(()) => self.notify(if on { "Mode console activé" } else { "Mode console désactivé" }),
                Err(e) => self.notify(format!("Démarrage auto impossible : {e}")),
            }
            self.save();
        }
    }

    fn settings_manual(&mut self, ui: &mut egui::Ui) {
        let mut add = false;
        let m = Margin::symmetric(10.0, 6.0);
        group(ui, "AJOUTER UN JEU", Some("N'importe quelle application ou exécutable."), |ui| {
            let f = &mut self.form;
            egui::Grid::new("manual").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
                ui.label("Nom");
                ui.add(egui::TextEdit::singleline(&mut f.name).desired_width(440.0).margin(m));
                ui.end_row();
                ui.label("Application");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut f.exe).desired_width(340.0).margin(m));
                    if ui.button("Parcourir…").clicked() {
                        if let Some(p) = rfd::FileDialog::new().pick_file() {
                            if f.name.is_empty() {
                                f.name = scan::clean_rom_name(&p);
                            }
                            f.exe = p.display().to_string();
                        }
                    }
                });
                ui.end_row();
                ui.label("Arguments");
                ui.add(egui::TextEdit::singleline(&mut f.args).desired_width(440.0).margin(m));
                ui.end_row();
                ui.label("Jaquette");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut f.cover).hint_text("URL ou fichier image, même animé").desired_width(340.0).margin(m));
                    if ui.button("Parcourir…").clicked() {
                        if let Some(p) = rfd::FileDialog::new().add_filter("Image", COVER_FILES).pick_file() {
                            f.cover = p.display().to_string();
                        }
                    }
                });
                ui.end_row();
            });
            ui.add_space(6.0);
            add = ui.add_enabled(!f.name.trim().is_empty() && !f.exe.trim().is_empty(), egui::Button::new("Ajouter le jeu")).clicked();
        });
        if add {
            let f = std::mem::take(&mut self.form);
            self.lib.games.push(Game {
                id: format!("manual:{}:{}", now(), self.lib.games.len()),
                name: f.name.trim().to_string(),
                source: Source::Manual { exe: PathBuf::from(f.exe.trim()), args: f.args },
                cover: Some(f.cover.trim().to_string()).filter(|c| !c.is_empty()),
                hidden: false,
                last_played: None,
                icon: None,
                detected: false,
            });
            self.save();
            self.notify("Jeu ajouté");
        }
    }

    fn settings_hidden(&mut self, ui: &mut egui::Ui) {
        if !self.lib.games.iter().any(|g| g.hidden) {
            return;
        }
        let mut changed = false;
        group(ui, "JEUX MASQUÉS", None, |ui| {
            for g in self.lib.games.iter_mut().filter(|g| g.hidden) {
                ui.horizontal(|ui| {
                    ui.label(&g.name);
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Afficher").clicked() {
                            g.hidden = false;
                            changed = true;
                        }
                    });
                });
            }
        });
        if changed {
            self.save();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_rows() {
        for (width, cols) in [(400.0, 2), (1192.0, 5), (1832.0, 7), (3352.0, 10)] {
            let (n, w) = card_width(width);
            assert_eq!(n, cols, "{width}");
            assert!(w >= CARD_W && (w * n as f32 + GAP * (n - 1) as f32 - width).abs() < 0.1);
        }
    }

    #[test]
    fn audio_lists() {
        // 3 outputs then 2 microphones.
        let go = |idx, nav| move_audio(idx, 3, 5, nav);
        assert_eq!((go(0, Nav::Up), go(0, Nav::Down), go(2, Nav::Down)), (0, 1, 2));
        assert_eq!((go(3, Nav::Up), go(3, Nav::Down), go(4, Nav::Down)), (3, 4, 4));
        assert_eq!((go(0, Nav::Right), go(2, Nav::Right), go(4, Nav::Left), go(0, Nav::Left)), (3, 4, 1, 0));
        // No microphone, or nothing else than microphones.
        assert_eq!((move_audio(1, 2, 2, Nav::Right), move_audio(0, 0, 2, Nav::Left)), (1, 0));
    }

    #[test]
    fn last_played_text() {
        let day = 86_400;
        let at = |ago: u64| last_played(Some(100 * day - ago), 100 * day);
        assert_eq!(last_played(None, 5), "Jamais lancé");
        assert_eq!(at(5), "Lancé à l'instant");
        assert_eq!(at(3 * 3600), "Lancé il y a 3 h");
        assert_eq!(at(day), "Lancé hier");
        assert_eq!(at(10 * day), "Lancé il y a 10 jours");
        assert_eq!(at(90 * day), "Lancé il y a 3 mois");
    }

    #[test]
    fn controller_goes_to_the_game() {
        let mut gate = PadGate::default();
        assert!(!gate.open(true), "first frame");
        assert!(gate.open(true));
        gate.launched = Some(Instant::now());
        assert!(!gate.open(true), "the game is starting");
        assert!(!gate.open(false), "the game is in front");
        assert!(!gate.open(true), "presses left from the game");
        assert!(gate.open(true), "back in the library");
        gate.launched = Instant::now().checked_sub(LAUNCH_WAIT);
        assert!(gate.open(true), "the game never opened");
    }
}
