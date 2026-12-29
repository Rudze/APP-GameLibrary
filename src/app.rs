use crate::gamepad::{Nav, Pad};
use crate::launcher;
use crate::model::{now, Emulator, Game, Library, Profile, Source};
use crate::scan;
use crate::theme::*;
use eframe::egui::{
    self, load::TexturePoll, Align, Align2, Color32, FontId, Key, Margin, Pos2, Rect, RichText, Sense, SizeHint,
    Stroke, TextureOptions, Vec2,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const CARD_W: f32 = 176.0;
const CARD_H: f32 = 264.0;
const GAP: f32 = 30.0;
const SIDE: f32 = 44.0;

#[derive(Clone, PartialEq)]
enum Filter {
    All,
    Favorites,
    Recent,
    Steam,
    Emulator(String, String),
    Manual,
}

impl Filter {
    fn label(&self) -> String {
        match self {
            Filter::All => "Tous".into(),
            Filter::Favorites => "Favoris".into(),
            Filter::Recent => "Récents".into(),
            Filter::Steam => "Steam".into(),
            Filter::Emulator(_, name) => name.clone(),
            Filter::Manual => "Ajoutés".into(),
        }
    }

    fn section_title(&self) -> String {
        match self {
            Filter::All => "Tous les jeux".into(),
            Filter::Favorites => "Favoris".into(),
            Filter::Recent => "Joués récemment".into(),
            Filter::Steam => "Steam".into(),
            Filter::Emulator(_, name) => name.clone(),
            Filter::Manual => "Ajoutés manuellement".into(),
        }
    }
}

#[derive(PartialEq)]
enum Screen {
    Library,
    Settings,
}

enum Modal {
    /// "Qui joue ?" before starting an emulator game.
    Profile { game: String, idx: usize },
    Details { game: String, idx: usize, name: String, cover: String },
}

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
    filter: usize,
    selected: usize,
    cols: usize,
    scroll_to_selected: bool,
    modal: Option<Modal>,
    pad: Pad,
    status: Option<(String, Instant)>,
    fullscreen: bool,
    form: ManualForm,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, lib: Library, path: PathBuf) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        setup(&cc.egui_ctx);
        let fullscreen = lib.settings.start_fullscreen;
        let mut app = Self {
            lib,
            path,
            screen: Screen::Library,
            filter: 0,
            selected: 0,
            cols: 1,
            scroll_to_selected: false,
            modal: None,
            pad: Pad::new(),
            status: None,
            fullscreen,
            form: ManualForm::default(),
        };
        app.rescan();
        // Debug views for screenshots (see debug_screenshot).
        match std::env::var("GAMELIB_DEBUG_VIEW").as_deref() {
            Ok("settings") => app.screen = Screen::Settings,
            Ok("profile") => {
                if let Some(g) = app.lib.games.iter().find(|g| matches!(g.source, Source::Emulator { .. })) {
                    app.modal = Some(Modal::Profile { game: g.id.clone(), idx: 0 });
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
        let emus = self.lib.emulators.clone();
        for emu in &emus {
            added += self.lib.merge_detected(&format!("emu:{}:", emu.id), scan::scan_emulator(emu));
        }
        self.save();
        if added > 0 {
            self.notify(format!("{added} jeu(x) détecté(s)"));
        }
    }

    fn filters(&self) -> Vec<Filter> {
        let mut f = vec![Filter::All, Filter::Favorites, Filter::Recent];
        if self.lib.games.iter().any(|g| matches!(g.source, Source::Steam { .. })) {
            f.push(Filter::Steam);
        }
        for e in &self.lib.emulators {
            f.push(Filter::Emulator(e.id.clone(), e.name.clone()));
        }
        if self.lib.games.iter().any(|g| matches!(g.source, Source::Manual { .. })) {
            f.push(Filter::Manual);
        }
        f
    }

    fn current_filter(&self) -> Filter {
        self.filters().get(self.filter).cloned().unwrap_or(Filter::All)
    }

    /// Indexes into `lib.games` for the current filter, sorted.
    fn visible(&self) -> Vec<usize> {
        let filter = self.current_filter();
        let mut v: Vec<usize> = self
            .lib
            .games
            .iter()
            .enumerate()
            .filter(|(_, g)| !g.hidden)
            .filter(|(_, g)| match &filter {
                Filter::All => true,
                Filter::Favorites => g.favorite,
                Filter::Recent => g.last_played.is_some(),
                Filter::Steam => matches!(g.source, Source::Steam { .. }),
                Filter::Emulator(id, _) => matches!(&g.source, Source::Emulator { emulator_id, .. } if emulator_id == id),
                Filter::Manual => matches!(g.source, Source::Manual { .. }),
            })
            .map(|(i, _)| i)
            .collect();
        let games = &self.lib.games;
        if filter == Filter::Recent {
            v.sort_by_key(|&i| std::cmp::Reverse(games[i].last_played));
        } else {
            v.sort_by_key(|&i| (!games[i].favorite, games[i].name.to_lowercase()));
        }
        v
    }

    fn game_idx(&self, id: &str) -> Option<usize> {
        self.lib.games.iter().position(|g| g.id == id)
    }

    fn source_label(&self, g: &Game) -> String {
        match &g.source {
            Source::Steam { .. } => "Steam".to_string(),
            Source::Emulator { emulator_id, .. } => self.lib.emulator(emulator_id).map(|e| e.name.clone()).unwrap_or_default(),
            Source::Manual { .. } => "Ajouté manuellement".into(),
        }
    }

    fn start(&mut self, id: String) {
        let Some(gi) = self.game_idx(&id) else { return };
        if let Source::Emulator { emulator_id, .. } = &self.lib.games[gi].source {
            if let Some(emu) = self.lib.emulator(emulator_id) {
                if !emu.profiles.is_empty() {
                    let idx = emu
                        .last_profile
                        .as_ref()
                        .and_then(|n| emu.profiles.iter().position(|p| &p.name == n))
                        .unwrap_or(0);
                    self.modal = Some(Modal::Profile { game: id, idx });
                    return;
                }
            }
        }
        self.launch(&id, None);
    }

    fn launch(&mut self, id: &str, profile: Option<Profile>) {
        let Some(gi) = self.game_idx(id) else { return };
        let game = self.lib.games[gi].clone();
        match launcher::launch(&game, &self.lib, profile.as_ref()) {
            Ok(()) => {
                self.lib.games[gi].last_played = Some(now());
                if let (Some(p), Source::Emulator { emulator_id, .. }) = (&profile, &game.source) {
                    if let Some(e) = self.lib.emulators.iter_mut().find(|e| &e.id == emulator_id) {
                        e.last_profile = Some(p.name.clone());
                    }
                }
                let who = profile.map(|p| format!(" · {}", p.name)).unwrap_or_default();
                self.notify(format!("Lancement de {}{who}", game.name));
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
                    (Key::Backspace, Nav::Back),
                    (Key::I, Nav::Details),
                    (Key::F, Nav::Favorite),
                    (Key::Q, Nav::PrevTab),
                    (Key::E, Nav::NextTab),
                    (Key::Tab, Nav::NextTab),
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
        if self.screen == Screen::Settings {
            if matches!(nav, Nav::Back | Nav::Menu) {
                self.leave_settings();
            }
            return;
        }
        if let Some(modal) = self.modal.take() {
            self.modal = self.handle_modal(modal, nav);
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
            Nav::PrevTab | Nav::NextTab => {
                let count = self.filters().len();
                self.filter = if nav == Nav::NextTab { (self.filter + 1) % count } else { (self.filter + count - 1) % count };
                self.selected = 0;
                self.scroll_to_selected = true;
            }
            Nav::Accept => {
                if let Some(&gi) = vis.get(self.selected) {
                    self.start(self.lib.games[gi].id.clone());
                }
            }
            Nav::Favorite => {
                if let Some(&gi) = vis.get(self.selected) {
                    self.toggle_favorite(gi);
                }
            }
            Nav::Details => {
                if let Some(&gi) = vis.get(self.selected) {
                    self.open_details(gi);
                }
            }
            Nav::Menu => self.screen = Screen::Settings,
            Nav::Back => {}
        }
        if before != self.selected {
            self.scroll_to_selected = true;
        }
    }

    fn toggle_favorite(&mut self, gi: usize) {
        self.lib.games[gi].favorite = !self.lib.games[gi].favorite;
        self.save();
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
            Modal::Profile { game, mut idx } => {
                let profiles = self.profiles_for(&game);
                match nav {
                    Nav::Up | Nav::Left => idx = idx.saturating_sub(1),
                    Nav::Down | Nav::Right => idx = (idx + 1).min(profiles.len().saturating_sub(1)),
                    Nav::Accept => {
                        self.launch(&game, profiles.get(idx).cloned());
                        return None;
                    }
                    Nav::Back => return None,
                    _ => {}
                }
                Some(Modal::Profile { game, idx })
            }
            Modal::Details { game, mut idx, name, cover } => {
                let actions = DETAIL_ACTIONS.len();
                match nav {
                    Nav::Up | Nav::Left => idx = idx.saturating_sub(1),
                    Nav::Down | Nav::Right => idx = (idx + 1).min(actions - 1),
                    Nav::Accept => return self.detail_action(game, idx, name, cover),
                    Nav::Back | Nav::Details => return None,
                    _ => {}
                }
                Some(Modal::Details { game, idx, name, cover })
            }
        }
    }

    fn profiles_for(&self, game_id: &str) -> Vec<Profile> {
        self.game_idx(game_id)
            .and_then(|gi| match &self.lib.games[gi].source {
                Source::Emulator { emulator_id, .. } => self.lib.emulator(emulator_id).map(|e| e.profiles.clone()),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// Returns the modal to keep open (if any).
    fn detail_action(&mut self, game: String, idx: usize, name: String, cover: String) -> Option<Modal> {
        let gi = self.game_idx(&game)?;
        match idx {
            0 => {
                self.start(game);
                return self.modal.take();
            }
            1 => self.lib.games[gi].favorite = !self.lib.games[gi].favorite,
            2 => {
                let g = &mut self.lib.games[gi];
                g.name = if name.trim().is_empty() { g.name.clone() } else { name.trim().to_string() };
                g.cover = Some(cover.trim().to_string()).filter(|c| !c.is_empty());
                self.notify("Modifications enregistrées");
            }
            3 => {
                self.lib.games[gi].hidden = true;
                self.notify("Jeu masqué (réaffichable dans Réglages)");
                self.save();
                return None;
            }
            4 => {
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

    fn leave_settings(&mut self) {
        self.screen = Screen::Library;
        self.save();
        self.rescan();
    }
}

const DETAIL_ACTIONS: [&str; 6] = ["Jouer", "Favori", "Enregistrer", "Masquer", "Supprimer", "Fermer"];

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        for nav in self.collect_input(ctx) {
            self.handle(nav);
        }
        // Keep polling the controller even without mouse activity.
        ctx.request_repaint_after(Duration::from_millis(33));

        self.top_bar(ctx);
        self.bottom_bar(ctx);
        match self.screen {
            Screen::Library => self.library_ui(ctx),
            Screen::Settings => self.settings_ui(ctx),
        }
        self.modal_ui(ctx);
        self.toast(ctx);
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

// ---------- drawing helpers ----------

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
            .frame(egui::Frame::none().fill(BG).inner_margin(Margin { left: SIDE + left, right: SIDE, top: 22.0, bottom: 14.0 }))
            .show_separator_line(false)
            .show(ctx, |ui| {
                // Drag the window from the empty part of the bar.
                let drag = ui.interact(ui.max_rect(), ui.id().with("drag"), Sense::click_and_drag());
                if drag.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                ui.horizontal(|ui| {
                    let title = if self.screen == Screen::Library { "Bibliothèque" } else { "Réglages" };
                    ui.label(RichText::new(title).font(bold(26.0)).color(LABEL));
                    ui.add_space(28.0);
                    if self.screen == Screen::Library {
                        let labels: Vec<String> = self.filters().iter().map(|f| f.label()).collect();
                        if let Some(i) = segmented(ui, &labels, self.filter) {
                            self.filter = i;
                            self.selected = 0;
                            self.scroll_to_selected = true;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let fs = if self.fullscreen { "Quitter le plein écran" } else { "Plein écran" };
                        if circle_button(ui, "🗖", fs).clicked() {
                            self.toggle_fullscreen(ctx);
                        }
                        if self.screen == Screen::Library {
                            if circle_button(ui, "⚙", "Réglages").clicked() {
                                self.screen = Screen::Settings;
                            }
                        } else if pill(ui, "Terminé", true, false).clicked() {
                            self.leave_settings();
                        }
                        if self.pad.available() {
                            ui.label(RichText::new("🎮").size(18.0).color(SECONDARY)).on_hover_text("Manette connectée");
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
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let hints: &[(&str, &str)] = match (&self.screen, &self.modal) {
                            (Screen::Settings, _) => &[("B", "Retour")],
                            (_, Some(Modal::Profile { .. })) => &[("B", "Annuler"), ("A", "Jouer")],
                            (_, Some(_)) => &[("B", "Fermer"), ("A", "Valider")],
                            _ => &[("☰", "Réglages"), ("LB RB", "Catégorie"), ("Y", "Favori"), ("X", "Détails"), ("A", "Jouer")],
                        };
                        for (k, l) in hints {
                            ui.label(RichText::new(*l).size(14.0).color(SECONDARY));
                            keycap(ui, k);
                            ui.add_space(14.0);
                        }
                    });
                });
            });
    }

    fn library_ui(&mut self, ctx: &egui::Context) {
        let vis = self.visible();
        if self.selected >= vis.len() {
            self.selected = vis.len().saturating_sub(1);
        }
        egui::CentralPanel::default().frame(egui::Frame::none().fill(BG)).show(ctx, |ui| {
            let Some(&sel_gi) = vis.get(self.selected) else {
                ui.add_space(ui.available_height() * 0.3);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("Aucun jeu").font(bold(30.0)).color(LABEL));
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Ajoute un émulateur, un dossier de jeux ou un jeu dans les Réglages.")
                            .size(16.0)
                            .color(SECONDARY),
                    );
                    ui.add_space(16.0);
                    if pill(ui, "Ouvrir les Réglages", true, false).clicked() {
                        self.screen = Screen::Settings;
                    }
                });
                return;
            };

            self.hero(ui, sel_gi);

            let title = self.current_filter().section_title();
            egui::Frame::none().inner_margin(Margin { left: SIDE, right: SIDE, top: 6.0, bottom: 0.0 }).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(title).font(bold(20.0)).color(LABEL));
                    ui.label(RichText::new(vis.len().to_string()).size(16.0).color(SECONDARY));
                });
            });
            self.grid(ui, &vis);
        });
    }

    /// Big artwork of the selected game, faded into the black background.
    fn hero(&mut self, ui: &mut egui::Ui, gi: usize) {
        let full = ui.max_rect();
        let h = (full.height() * 0.42).clamp(200.0, 380.0);
        let rect = Rect::from_min_size(full.min, Vec2::new(full.width(), h));
        ui.allocate_rect(rect, Sense::hover());
        let painter = ui.painter_at(rect);
        let game = self.lib.games[gi].clone();

        if let Some(tex) = load(ui, &game.hero_candidates()) {
            painter.image(tex.id, rect, cover_uv(tex.size, rect), Color32::WHITE);
        } else {
            let (top, _) = name_colors(&game.name);
            gradient(&painter, rect, top.gamma_multiply(0.5), BG, true);
        }
        // Fade to black on the left (for the text) and at the bottom.
        let left = Rect::from_min_max(rect.min, Pos2::new(rect.left() + rect.width() * 0.7, rect.bottom()));
        gradient(&painter, left, Color32::from_black_alpha(235), Color32::TRANSPARENT, false);
        let bottom = Rect::from_min_max(Pos2::new(rect.left(), rect.top() + h * 0.3), rect.max - Vec2::new(0.0, 6.0));
        gradient(&painter, bottom, Color32::TRANSPARENT, BG, true);
        painter.rect_filled(Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - 7.0), rect.max + Vec2::new(0.0, 1.0)), 0.0, BG);

        // Title, details and actions.
        let x = rect.left() + SIDE;
        let mut y = rect.bottom() - 150.0;
        let galley = painter.layout(game.name.clone(), bold(40.0), LABEL, rect.width() * 0.6);
        let gh = galley.size().y;
        y -= (gh - 48.0).max(0.0);
        painter.galley(Pos2::new(x, y), galley, LABEL);
        y += gh + 6.0;
        let mut meta = self.source_label(&game);
        if game.favorite {
            meta.push_str("  ·  ★ Favori");
        }
        if let Source::Emulator { emulator_id, .. } = &game.source {
            if let Some(n) = self.lib.emulator(emulator_id).map(|e| e.profiles.len()).filter(|n| *n > 0) {
                meta.push_str(&format!("  ·  {n} profil{}", if n > 1 { "s" } else { "" }));
            }
        }
        painter.text(Pos2::new(x, y), Align2::LEFT_TOP, meta, FontId::proportional(16.0), SECONDARY);
        y += 36.0;

        let play = paint_pill(ui, Pos2::new(x, y), "▶  Jouer", true, false, "hero_play");
        let fav_label = if game.favorite { "★  Favori" } else { "☆  Favori" };
        let fav = paint_pill(ui, Pos2::new(play.rect.right() + 12.0, y), fav_label, false, false, "hero_fav");
        let det = paint_pill(ui, Pos2::new(fav.rect.right() + 12.0, y), "Détails", false, false, "hero_det");
        if play.clicked() {
            self.start(game.id.clone());
        }
        if fav.clicked() {
            self.toggle_favorite(gi);
        }
        if det.clicked() {
            self.open_details(gi);
        }
    }

    fn grid(&mut self, ui: &mut egui::Ui, vis: &[usize]) {
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            egui::Frame::none().inner_margin(Margin { left: SIDE, right: SIDE, top: 18.0, bottom: 30.0 }).show(ui, |ui| {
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
        if game.favorite {
            let c = scaled.right_top() + Vec2::new(-20.0, 20.0);
            ui.painter().circle_filled(c, 13.0, Color32::from_black_alpha(150));
            ui.painter().text(c, Align2::CENTER_CENTER, "★", FontId::proportional(14.0), Color32::from_rgb(255, 214, 10));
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
                Modal::Profile { game, idx } => {
                    let gname = self.game_idx(game).map(|i| self.lib.games[i].name.clone()).unwrap_or_default();
                    let profiles = self.profiles_for(game);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("Qui joue ?").font(bold(32.0)).color(LABEL));
                        ui.label(RichText::new(gname).size(16.0).color(SECONDARY));
                    });
                    ui.add_space(26.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 26.0;
                        for (i, p) in profiles.iter().enumerate() {
                            let (rect, resp) = ui.allocate_exact_size(Vec2::new(130.0, 170.0), Sense::click());
                            let sel = i == *idx;
                            let t = ui.ctx().animate_bool_with_time(egui::Id::new(("prof", i)), sel, 0.16);
                            let c = rect.center_top() + Vec2::new(0.0, 62.0);
                            let rad = 52.0 + 6.0 * t;
                            let (top, bottom) = name_colors(&p.name);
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
                            let initial = p.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
                            ui.painter().text(c, Align2::CENTER_CENTER, initial, bold(46.0), Color32::WHITE);
                            ui.painter().text(
                                rect.center_bottom() - Vec2::new(0.0, 16.0),
                                Align2::CENTER_CENTER,
                                &p.name,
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
                                Source::Emulator { rom, .. } => rom.display().to_string(),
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
                            let label = match i {
                                0 => "▶  Jouer",
                                1 if g.favorite => "★  Retirer des favoris",
                                1 => "☆  Favori",
                                _ => a,
                            };
                            let r = pill(ui, label, i == *idx, i == 4);
                            if r.hovered() {
                                *idx = i;
                            }
                            if r.clicked() {
                                action = Some(i);
                            }
                        }
                    });
                }
            });

        if let Some(i) = action {
            next = match next.take().unwrap() {
                Modal::Profile { game, .. } => {
                    let p = self.profiles_for(&game).get(i).cloned();
                    self.launch(&game, p);
                    None
                }
                Modal::Details { game, name, cover, .. } => self.detail_action(game, i, name, cover),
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
                        self.settings_general(ui);
                        self.settings_emulators(ui);
                        self.settings_manual(ui);
                        self.settings_hidden(ui);
                        ui.add_space(40.0);
                    });
                });
            });
        });
    }

    fn settings_general(&mut self, ui: &mut egui::Ui) {
        group(ui, "GÉNÉRAL", None, |ui| {
            match scan::steam_root() {
                Some(p) => ui.label(RichText::new(format!("Steam détecté : {}", p.display())).color(SECONDARY)),
                None => ui.label(RichText::new("Steam n'est pas installé sur cette machine").color(SECONDARY)),
            };
            ui.checkbox(&mut self.lib.settings.scan_steam, "Détecter automatiquement les jeux Steam");
            ui.checkbox(&mut self.lib.settings.start_fullscreen, "Démarrer en plein écran");
            ui.add_space(4.0);
            if ui.button("Rechercher les jeux maintenant").clicked() {
                self.rescan();
                self.notify("Recherche terminée");
            }
        });
    }

    fn settings_emulators(&mut self, ui: &mut egui::Ui) {
        let mut remove = None;
        let mut scan_one = None;
        let note = "Arguments : {rom} = chemin du jeu, {rom_dir} = son dossier. Arguments de profil : ajoutés quand un joueur est choisi, {profile} = valeur du profil.";
        if self.lib.emulators.is_empty() {
            group(ui, "ÉMULATEURS", Some(note), |ui| {
                ui.label(RichText::new("Aucun émulateur").color(SECONDARY));
            });
        }
        let count = self.lib.emulators.len();
        for (i, emu) in self.lib.emulators.iter_mut().enumerate() {
            let header = if i == 0 { "ÉMULATEURS" } else { "" };
            let footer = if i + 1 == count { Some(note) } else { None };
            group(ui, header, footer, |ui| {
                egui::CollapsingHeader::new(RichText::new(&emu.name).font(bold(17.0)).color(LABEL))
                    .id_salt(&emu.id)
                    .show(ui, |ui| emulator_form(ui, emu, &mut remove, &mut scan_one, i));
            });
        }
        if ui.button("Ajouter un émulateur").clicked() {
            self.lib.emulators.push(Emulator::new());
        }
        ui.add_space(20.0);
        if let Some(i) = scan_one {
            let emu = self.lib.emulators[i].clone();
            let found = scan::scan_emulator(&emu);
            let total = found.len();
            self.lib.merge_detected(&format!("emu:{}:", emu.id), found);
            self.save();
            self.notify(format!("{} : {total} jeu(x) trouvé(s)", emu.name));
        }
        if let Some(i) = remove {
            let id = self.lib.emulators.remove(i).id;
            self.lib.games.retain(|g| !matches!(&g.source, Source::Emulator { emulator_id, .. } if *emulator_id == id));
            self.filter = 0;
            self.save();
        }
    }

    fn settings_manual(&mut self, ui: &mut egui::Ui) {
        let mut add = false;
        group(ui, "AJOUTER UN JEU", Some("N'importe quelle application ou exécutable."), |ui| {
            let f = &mut self.form;
            egui::Grid::new("manual").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
                ui.label("Nom");
                ui.add(egui::TextEdit::singleline(&mut f.name).desired_width(440.0).margin(Margin::symmetric(10.0, 6.0)));
                ui.end_row();
                ui.label("Application");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut f.exe).desired_width(340.0).margin(Margin::symmetric(10.0, 6.0)));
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
                ui.add(egui::TextEdit::singleline(&mut f.args).desired_width(440.0).margin(Margin::symmetric(10.0, 6.0)));
                ui.end_row();
                ui.label("Jaquette");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut f.cover)
                            .hint_text("URL ou fichier image")
                            .desired_width(340.0)
                            .margin(Margin::symmetric(10.0, 6.0)),
                    );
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
                favorite: false,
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

fn emulator_form(ui: &mut egui::Ui, emu: &mut Emulator, remove: &mut Option<usize>, scan_one: &mut Option<usize>, i: usize) {
    ui.add_space(6.0);
    let m = Margin::symmetric(10.0, 6.0);
    egui::Grid::new(("emu", &emu.id)).num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
        ui.label("Nom");
        ui.add(egui::TextEdit::singleline(&mut emu.name).desired_width(420.0).margin(m));
        ui.end_row();

        ui.label("Application");
        ui.horizontal(|ui| {
            let mut s = emu.exe.display().to_string();
            if ui.add(egui::TextEdit::singleline(&mut s).desired_width(320.0).margin(m)).changed() {
                emu.exe = PathBuf::from(s);
            }
            if ui.button("Parcourir…").clicked() {
                if let Some(p) = rfd::FileDialog::new().pick_file() {
                    emu.exe = p;
                }
            }
        });
        ui.end_row();

        ui.label("Arguments");
        ui.add(egui::TextEdit::singleline(&mut emu.args).hint_text("{rom}").desired_width(420.0).margin(m));
        ui.end_row();

        ui.label("Arguments de profil");
        ui.add(egui::TextEdit::singleline(&mut emu.profile_args).hint_text("ex : --profile {profile}").desired_width(420.0).margin(m));
        ui.end_row();

        ui.label("Extensions");
        ui.add(egui::TextEdit::singleline(&mut emu.extensions).hint_text("ex : nsp, xci, iso").desired_width(420.0).margin(m));
        ui.end_row();
    });

    separator(ui);
    ui.label(RichText::new("Dossiers de jeux").font(bold(15.0)).color(LABEL));
    let mut rm_dir = None;
    for (d, dir) in emu.rom_dirs.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.label(RichText::new(dir.display().to_string()).color(SECONDARY));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("Retirer").clicked() {
                    rm_dir = Some(d);
                }
            });
        });
    }
    if let Some(d) = rm_dir {
        emu.rom_dirs.remove(d);
    }
    if ui.button("Ajouter un dossier…").clicked() {
        if let Some(p) = rfd::FileDialog::new().pick_folder() {
            emu.rom_dirs.push(p);
        }
    }

    separator(ui);
    ui.label(RichText::new("Profils joueurs").font(bold(15.0)).color(LABEL));
    ui.label(
        RichText::new("Avec au moins un profil, l'app demande « Qui joue ? » avant de lancer un jeu de cet émulateur.")
            .size(13.0)
            .color(SECONDARY),
    );
    let mut rm_prof = None;
    for (p, prof) in emu.profiles.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut prof.name).hint_text("Nom affiché").desired_width(180.0).margin(m));
            ui.add(egui::TextEdit::singleline(&mut prof.value).hint_text("Valeur {profile} (sinon le nom)").desired_width(260.0).margin(m));
            if ui.small_button("Retirer").clicked() {
                rm_prof = Some(p);
            }
        });
    }
    if let Some(p) = rm_prof {
        emu.profiles.remove(p);
    }
    if ui.button("Ajouter un profil").clicked() {
        emu.profiles.push(Profile { name: format!("Joueur {}", emu.profiles.len() + 1), value: String::new() });
    }

    separator(ui);
    ui.horizontal(|ui| {
        if ui.button("Rechercher les jeux").clicked() {
            *scan_one = Some(i);
        }
        if ui.button(RichText::new("Supprimer l'émulateur").color(DESTRUCTIVE)).clicked() {
            *remove = Some(i);
        }
    });
}
