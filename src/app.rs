use crate::eglantine;
use crate::gamepad::{Nav, Pad};
use crate::launcher;
use crate::model::{default_map, now, Game, Library, Source, SWITCH_BUTTONS};
use crate::scan;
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

const CARD_W: f32 = 176.0;
const CARD_H: f32 = 264.0;
const GAP: f32 = 30.0;
const SIDE: f32 = 44.0;

#[derive(PartialEq)]
enum Screen {
    Library,
    Settings,
}

enum Modal {
    /// "Qui joue ?": Eglantine users before starting a game.
    Profile { game: String, idx: usize, names: Vec<String> },
    Details { game: String, idx: usize, name: String, cover: String },
    /// Waiting for a controller press to map a Switch button.
    Remap { key: String },
    /// Sleep / restart / shut down, like in Steam Big Picture.
    Power { idx: usize },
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
    selected: usize,
    cols: usize,
    scroll_to_selected: bool,
    modal: Option<Modal>,
    pad: Pad,
    status: Option<(String, Instant)>,
    fullscreen: bool,
    form: ManualForm,
    /// Set by the wake / unlock watcher.
    resumed: Arc<AtomicBool>,
    quit: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, lib: Library, path: PathBuf) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        setup(&cc.egui_ctx);
        let fullscreen = lib.settings.start_fullscreen || lib.settings.return_home;
        let raw_input = lib.eglantine.enabled() && eglantine::raw_input(&eglantine::dirs(&lib.eglantine.exe).config_file);
        let resumed = Arc::new(AtomicBool::new(false));
        system::watch_resume(cc.egui_ctx.clone(), resumed.clone());
        let mut app = Self {
            lib,
            path,
            screen: Screen::Library,
            selected: 0,
            cols: 1,
            scroll_to_selected: false,
            modal: None,
            pad: Pad::new(raw_input),
            status: None,
            fullscreen,
            form: ManualForm::default(),
            resumed,
            quit: false,
        };
        app.rescan();
        // Debug views for screenshots (see debug_screenshot).
        match std::env::var("GAMELIB_DEBUG_VIEW").as_deref() {
            Ok("settings") => app.screen = Screen::Settings,
            Ok("power") => app.modal = Some(Modal::Power { idx: 0 }),
            Ok("profile") => {
                if let Some(g) = app.lib.games.first() {
                    let names = vec!["Rudy".into(), "Léa".into(), "Tom".into()];
                    app.modal = Some(Modal::Profile { game: g.id.clone(), idx: 0, names });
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

    fn rescan(&mut self) {
        let mut added = 0;
        if self.lib.settings.scan_steam {
            added += self.lib.merge_detected("steam:", scan::scan_steam());
        }
        added += self.lib.merge_detected("eglantine:", scan::scan_eglantine(&self.lib.eglantine.rom_dirs));
        self.save();
        if added > 0 {
            self.notify(format!("{added} jeu(x) trouvé(s)"));
        }
    }

    /// Games to show: last launched first, then never launched by name.
    fn visible(&self) -> Vec<usize> {
        let games = &self.lib.games;
        let mut v: Vec<usize> = (0..games.len())
            .filter(|&i| !games[i].hidden)
            // Eglantine games only show once Eglantine is set up.
            .filter(|&i| self.lib.eglantine.enabled() || !matches!(games[i].source, Source::Eglantine { .. }))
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

    fn eglantine_profiles(&self) -> Vec<String> {
        eglantine::profiles(&eglantine::dirs(&self.lib.eglantine.exe).data)
    }

    fn start(&mut self, id: String) {
        let Some(gi) = self.game_idx(&id) else { return };
        if matches!(self.lib.games[gi].source, Source::Eglantine { .. }) {
            let names = self.eglantine_profiles();
            if names.len() > 1 {
                let idx = self
                    .lib
                    .eglantine
                    .last_profile
                    .as_ref()
                    .and_then(|n| names.iter().position(|p| p == n))
                    .unwrap_or(0);
                self.modal = Some(Modal::Profile { game: id, idx, names });
                return;
            }
        }
        self.launch(&id, None);
    }

    /// `user` = (index, name) of the Eglantine user.
    fn launch(&mut self, id: &str, user: Option<(usize, String)>) {
        let Some(gi) = self.game_idx(id) else { return };
        let game = self.lib.games[gi].clone();
        let mut note = String::new();
        if matches!(game.source, Source::Eglantine { .. }) && self.lib.controls.enabled {
            let players = self.pad.eglantine_players(&self.lib.controls);
            if !players.is_empty() {
                let file = eglantine::dirs(&self.lib.eglantine.exe).config_file;
                match eglantine::write_controls(&file, &players) {
                    Ok(()) => note = format!(" · manette{} configurée{}", plural(players.len()), plural(players.len())),
                    Err(e) => note = format!(" · config manette non écrite ({e})"),
                }
            }
        }
        match launcher::launch(&game, &self.lib, user.as_ref().map(|u| u.0)) {
            Ok(()) => {
                self.lib.games[gi].last_played = Some(now());
                if let Some((_, name)) = &user {
                    self.lib.eglantine.last_profile = Some(name.clone());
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

    fn collect_input(&mut self, ctx: &egui::Context) -> Vec<Nav> {
        let mut navs = self.pad.poll();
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
            if matches!(nav, Nav::Back | Nav::Menu) {
                self.leave_settings();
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
            Nav::Back | Nav::Power => {}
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
            Modal::Profile { game, mut idx, names } => {
                match nav {
                    Nav::Up | Nav::Left => idx = idx.saturating_sub(1),
                    Nav::Down | Nav::Right => idx = (idx + 1).min(names.len().saturating_sub(1)),
                    Nav::Accept => {
                        let user = names.get(idx).map(|n| (idx, n.clone()));
                        self.launch(&game, user);
                        return None;
                    }
                    Nav::Back => return None,
                    _ => {}
                }
                Some(Modal::Profile { game, idx, names })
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
                    self.notify("Jeu détecté automatiquement : utilise « Masquer »");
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
        self.rescan();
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

fn load(ui: &egui::Ui, uris: &[String]) -> Option<egui::load::SizedTexture> {
    for uri in uris {
        match ui.ctx().try_load_texture(uri, TextureOptions::LINEAR, SizeHint::default()) {
            Ok(TexturePoll::Ready { texture }) => return Some(texture),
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
            .frame(egui::Frame::none().fill(BG).inner_margin(Margin { left: SIDE + left, right: SIDE, top: 22.0, bottom: 10.0 }))
            .show_separator_line(false)
            .show(ctx, |ui| {
                let drag = ui.interact(ui.max_rect(), ui.id().with("drag"), Sense::click_and_drag());
                if drag.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                ui.horizontal(|ui| {
                    let title = if self.screen == Screen::Library { "Jeux" } else { "Réglages" };
                    ui.label(RichText::new(title).font(bold(28.0)).color(LABEL));
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if self.screen == Screen::Library {
                            if power_button(ui).clicked() {
                                self.modal = Some(Modal::Power { idx: 0 });
                            }
                            if circle_button(ui, "⚙", "Réglages").clicked() {
                                self.screen = Screen::Settings;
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
            .frame(egui::Frame::none().fill(BG).inner_margin(Margin::symmetric(SIDE, 14.0)))
            .show_separator_line(false)
            .show(ctx, |ui| {
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let hints: &[(&str, &str)] = match (&self.screen, &self.modal) {
                        (_, Some(Modal::Remap { .. })) => &[],
                        (_, Some(Modal::Power { .. })) => &[("B", "Annuler"), ("A", "Valider")],
                        (Screen::Settings, _) => &[("Select", "Alimentation"), ("B", "Retour")],
                        (_, Some(Modal::Profile { .. })) => &[("B", "Annuler"), ("A", "Jouer")],
                        (_, Some(_)) => &[("B", "Fermer"), ("A", "Valider")],
                        _ => &[("Select", "Alimentation"), ("Start", "Réglages"), ("X", "Détails"), ("A", "Jouer")],
                    };
                    for (k, l) in hints {
                        ui.label(RichText::new(*l).size(14.0).color(SECONDARY));
                        keycap(ui, k);
                        ui.add_space(14.0);
                    }
                });
            });
    }

    fn library_ui(&mut self, ctx: &egui::Context) {
        let vis = self.visible();
        if self.selected >= vis.len() {
            self.selected = vis.len().saturating_sub(1);
        }
        egui::CentralPanel::default().frame(egui::Frame::none().fill(BG)).show(ctx, |ui| {
            if vis.is_empty() {
                ui.add_space(ui.available_height() * 0.32);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("Aucun jeu").font(bold(30.0)).color(LABEL));
                    ui.add_space(4.0);
                    ui.label(RichText::new("Configure Eglantine ou ajoute un jeu dans les Réglages.").size(16.0).color(SECONDARY));
                    ui.add_space(16.0);
                    if pill(ui, "Ouvrir les Réglages", true, false).clicked() {
                        self.screen = Screen::Settings;
                    }
                });
                return;
            }
            self.grid(ui, &vis);
        });
    }

    fn grid(&mut self, ui: &mut egui::Ui, vis: &[usize]) {
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            egui::Frame::none().inner_margin(Margin { left: SIDE, right: SIDE, top: 24.0, bottom: 30.0 }).show(ui, |ui| {
                let avail = ui.available_width();
                self.cols = (((avail + GAP) / (CARD_W + GAP)) as usize).max(1);
                let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
                let mut focused: Option<(Rect, usize, f32)> = None;
                let mut double = None;
                let mut details = None;
                for (row, chunk) in vis.chunks(self.cols).enumerate() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = GAP;
                        for (c, &gi) in chunk.iter().enumerate() {
                            let pos = row * self.cols + c;
                            let (rect, resp) = ui.allocate_exact_size(Vec2::new(CARD_W, CARD_H + 34.0), Sense::click());
                            let sel = pos == self.selected;
                            let t = ui.ctx().animate_bool_with_time(egui::Id::new(("focus", &self.lib.games[gi].id)), sel, 0.16);
                            let card = Rect::from_min_size(rect.min, Vec2::new(CARD_W, CARD_H));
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
        if t > 0.0 {
            ui.painter().rect_stroke(scaled, r, Stroke::new(1.5_f32, Color32::from_white_alpha((150.0 * t) as u8)));
        }
        let label_y = card.bottom() + 12.0 + 10.0 * t;
        let label = Rect::from_min_size(Pos2::new(card.left(), label_y), Vec2::new(CARD_W, 20.0));
        let color = if t > 0.5 { LABEL } else { SECONDARY };
        ui.painter_at(label).text(label.left_center(), Align2::LEFT_CENTER, &game.name, FontId::proportional(14.0), color);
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
                Modal::Profile { game, idx, names } => {
                    let gname = self.game_idx(game).map(|i| self.lib.games[i].name.clone()).unwrap_or_default();
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("Qui joue ?").font(bold(32.0)).color(LABEL));
                        ui.label(RichText::new(gname).size(16.0).color(SECONDARY));
                    });
                    ui.add_space(26.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 26.0;
                        for (i, name) in names.iter().enumerate() {
                            let (rect, resp) = ui.allocate_exact_size(Vec2::new(130.0, 170.0), Sense::click());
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
                            ui.painter().circle_filled(c, rad, bottom);
                            ui.painter().circle_filled(c - Vec2::new(0.0, rad * 0.12), rad * 0.86, top.gamma_multiply(0.6));
                            if t > 0.0 {
                                ui.painter().circle_stroke(c, rad + 5.0, Stroke::new(3.0_f32, Color32::from_white_alpha((255.0 * t) as u8)));
                            }
                            let initial = name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
                            ui.painter().text(c, Align2::CENTER_CENTER, initial, bold(46.0), Color32::WHITE);
                            ui.painter().text(
                                rect.center_bottom() - Vec2::new(0.0, 16.0),
                                Align2::CENTER_CENTER,
                                name,
                                FontId::proportional(17.0),
                                if sel { LABEL } else { SECONDARY },
                            );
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
                                Source::Eglantine { rom } => format!("Eglantine · {}", rom.display()),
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
                                    if let Some(p) = rfd::FileDialog::new().add_filter("Image", &["png", "jpg", "jpeg", "webp"]).pick_file() {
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
                Modal::Profile { game, names, .. } => {
                    let user = names.get(i).map(|n| (i, n.clone()));
                    self.launch(&game, user);
                    None
                }
                Modal::Details { game, name, cover, .. } => self.detail_action(game, i, name, cover),
                Modal::Remap { .. } => None,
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
        egui::CentralPanel::default().frame(egui::Frame::none().fill(BG)).show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.set_max_width(760.0);
                    ui.with_layout(egui::Layout::top_down(Align::Min), |ui| {
                        ui.add_space(10.0);
                        self.settings_eglantine(ui);
                        self.settings_controller(ui);
                        self.settings_other(ui);
                        self.settings_manual(ui);
                        self.settings_hidden(ui);
                        ui.add_space(40.0);
                    });
                });
            });
        });
    }

    fn settings_eglantine(&mut self, ui: &mut egui::Ui) {
        let dirs = eglantine::dirs(&self.lib.eglantine.exe);
        let footer = self
            .lib
            .eglantine
            .enabled()
            .then(|| format!("Formats : {}. Config : {}", eglantine::EXTENSIONS, dirs.config_file.display()));
        let profiles = eglantine::profiles(&dirs.data);
        let mut scan = false;
        let m = Margin::symmetric(10.0, 6.0);
        group(ui, "EGLANTINE", footer.as_deref(), |ui| {
            let e = &mut self.lib.eglantine;
            ui.label(RichText::new("Application").font(bold(15.0)).color(LABEL));
            ui.horizontal(|ui| {
                let mut s = e.exe.display().to_string();
                if ui.add(egui::TextEdit::singleline(&mut s).hint_text("Eglantine.app / eglantine.exe").desired_width(470.0).margin(m)).changed() {
                    e.exe = PathBuf::from(s);
                }
                if ui.button("Parcourir…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_file() {
                        e.exe = p;
                    }
                }
            });
            if !e.enabled() {
                ui.label(RichText::new("Pour utiliser Eglantine, indique où se trouve l'application.").color(SECONDARY));
                return;
            }
            separator(ui);
            ui.label(RichText::new("Dossiers de jeux").font(bold(15.0)).color(LABEL));
            let mut rm = None;
            for (i, d) in e.rom_dirs.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(d.display().to_string()).color(SECONDARY));
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Retirer").clicked() {
                            rm = Some(i);
                        }
                    });
                });
            }
            if let Some(i) = rm {
                e.rom_dirs.remove(i);
                scan = true;
            }
            if ui.button("Ajouter un dossier…").clicked() {
                if let Some(p) = rfd::FileDialog::new().pick_folder() {
                    e.rom_dirs.push(p);
                    scan = true;
                }
            }
            separator(ui);
            ui.checkbox(&mut e.fullscreen, "Lancer les jeux en plein écran");
            separator(ui);
            ui.label(RichText::new("Profils").font(bold(15.0)).color(LABEL));
            if profiles.is_empty() {
                ui.label(RichText::new("Aucun profil trouvé : crée-les dans Eglantine.").color(SECONDARY));
            } else {
                ui.label(RichText::new(profiles.join("  ·  ")).color(LABEL));
                ui.label(RichText::new("Avec plusieurs profils, l'app demande « Qui joue ? » avant de lancer un jeu.").size(13.0).color(SECONDARY));
            }
        });
        if scan {
            self.rescan();
        }
    }

    fn settings_controller(&mut self, ui: &mut egui::Ui) {
        let names = self.pad.names();
        let mut remap = None;
        let mut reset = false;
        group(
            ui,
            "MANETTE",
            Some("Avant chaque jeu Eglantine, cette config est écrite pour chaque manette branchée (joueur 1, 2…). Une sauvegarde de la config d'origine est gardée."),
            |ui| {
                if names.is_empty() {
                    ui.label(RichText::new("Aucune manette branchée").color(SECONDARY));
                } else {
                    for (i, n) in names.iter().enumerate() {
                        ui.label(RichText::new(format!("Joueur {} : {n}", i + 1)).color(LABEL));
                    }
                }
                ui.checkbox(&mut self.lib.controls.enabled, "Envoyer la config manette à Eglantine");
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

    fn settings_other(&mut self, ui: &mut egui::Ui) {
        let mut autostart = None;
        group(ui, "GÉNÉRAL", None, |ui| {
            match scan::steam_root() {
                Some(p) => ui.label(RichText::new(format!("Steam : {}", p.display())).color(SECONDARY)),
                None => ui.label(RichText::new("Steam n'est pas installé sur cette machine").color(SECONDARY)),
            };
            ui.checkbox(&mut self.lib.settings.scan_steam, "Afficher aussi les jeux Steam");
            ui.checkbox(&mut self.lib.settings.start_fullscreen, "Ouvrir l'app en plein écran (F11)");
            let r = ui.checkbox(
                &mut self.lib.settings.return_home,
                "Mode console : lancer l'app au démarrage, et revenir en plein écran sur la page des jeux après la veille ou le déverrouillage",
            );
            if r.changed() {
                autostart = Some(self.lib.settings.return_home);
            }
            ui.add_space(4.0);
            if ui.button("Rechercher les jeux maintenant").clicked() {
                self.rescan();
                self.notify("Recherche terminée");
            }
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
                    ui.add(egui::TextEdit::singleline(&mut f.cover).hint_text("URL ou fichier image").desired_width(340.0).margin(m));
                    if ui.button("Parcourir…").clicked() {
                        if let Some(p) = rfd::FileDialog::new().add_filter("Image", &["png", "jpg", "jpeg", "webp"]).pick_file() {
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
