use crate::gamepad::{Nav, Pad};
use crate::launcher;
use crate::model::{now, Emulator, Game, Library, Profile, Source};
use crate::scan;
use eframe::egui::{
    self, load::{SizedTexture, TexturePoll}, Align, Align2, Color32, FontId, Key, Margin, Pos2, Rect, RichText,
    Rounding, Sense, SizeHint, Stroke, TextureOptions, Vec2,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const BG: Color32 = Color32::from_rgb(14, 20, 27);
const PANEL: Color32 = Color32::from_rgb(23, 32, 43);
const ACCENT: Color32 = Color32::from_rgb(26, 159, 255);
const DIM: Color32 = Color32::from_rgb(140, 155, 170);
const CARD_W: f32 = 200.0;
const CARD_H: f32 = 300.0;
const GAP: f32 = 26.0;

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
            Filter::Favorites => "★ Favoris".into(),
            Filter::Recent => "Récents".into(),
            Filter::Steam => "Steam".into(),
            Filter::Emulator(_, name) => name.clone(),
            Filter::Manual => "Ajoutés".into(),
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
        setup_style(&cc.egui_ctx);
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

    /// Indexes into `lib.games` for the current filter, sorted.
    fn visible(&self) -> Vec<usize> {
        let filters = self.filters();
        let filter = filters.get(self.filter).cloned().unwrap_or(Filter::All);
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
                let who = profile.map(|p| format!(" ({})", p.name)).unwrap_or_default();
                self.notify(format!("Lancement de {}{who}…", game.name));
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
                    self.lib.games[gi].favorite = !self.lib.games[gi].favorite;
                    self.save();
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
                self.notify("Jeu masqué (réaffichable dans Paramètres)");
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

const DETAIL_ACTIONS: [&str; 6] = ["▶  Jouer", "★  Favori", "💾  Enregistrer", "👁  Masquer", "🗑  Supprimer", "✖  Fermer"];

impl eframe::App for App {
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
    }
}

// ---------- UI ----------

fn setup_style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.extreme_bg_color = Color32::from_rgb(10, 14, 19);
    v.selection.bg_fill = ACCENT;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(16.0));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(16.0));
        s.text_styles.insert(egui::TextStyle::Heading, FontId::proportional(26.0));
        s.spacing.item_spacing = Vec2::new(10.0, 10.0);
        s.spacing.button_padding = Vec2::new(12.0, 6.0);
    });
}

fn name_color(name: &str) -> Color32 {
    let h = name.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    let hue = (h % 360) as f32 / 360.0;
    egui::ecolor::Hsva::new(hue, 0.45, 0.35, 1.0).into()
}

/// Crops the texture so it fills `rect` (like CSS `object-fit: cover`).
fn cover_uv(tex: &SizedTexture, rect: Rect) -> Rect {
    let ta = tex.size.x / tex.size.y.max(1.0);
    let ra = rect.width() / rect.height().max(1.0);
    if ta > ra {
        let w = ra / ta;
        Rect::from_min_max(Pos2::new((1.0 - w) / 2.0, 0.0), Pos2::new((1.0 + w) / 2.0, 1.0))
    } else {
        let h = ta / ra;
        Rect::from_min_max(Pos2::new(0.0, (1.0 - h) / 2.0), Pos2::new(1.0, (1.0 + h) / 2.0))
    }
}

fn paint_cover(ui: &egui::Ui, rect: Rect, game: &Game) {
    let painter = ui.painter_at(rect);
    let r = Rounding::same(10.0);
    painter.rect_filled(rect, r, name_color(&game.name));
    for uri in game.cover_candidates() {
        match ui.ctx().try_load_texture(&uri, TextureOptions::LINEAR, SizeHint::default()) {
            Ok(TexturePoll::Ready { texture }) => {
                egui::Image::from_texture(texture).uv(cover_uv(&texture, rect)).rounding(r).paint_at(ui, rect);
                return;
            }
            Ok(TexturePoll::Pending { .. }) => break,
            Err(_) => continue,
        }
    }
    let galley = painter.layout(game.name.clone(), FontId::proportional(22.0), Color32::WHITE, rect.width() - 24.0);
    painter.galley(rect.center() - galley.size() / 2.0, galley, Color32::WHITE);
}

impl App {
    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top")
            .frame(egui::Frame::none().fill(BG).inner_margin(Margin::symmetric(28.0, 16.0)))
            .show_separator_line(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("GAME LIBRARY").size(22.0).strong().color(Color32::WHITE));
                    ui.add_space(30.0);
                    if self.screen == Screen::Library {
                        ui.label(RichText::new("[LB]").color(DIM).small());
                        for (i, f) in self.filters().iter().enumerate() {
                            let sel = i == self.filter;
                            let text = RichText::new(f.label()).size(18.0).color(if sel { Color32::WHITE } else { DIM });
                            let resp = ui.add(egui::Label::new(text).sense(Sense::click()));
                            if sel {
                                let r = resp.rect;
                                ui.painter().hline(r.x_range(), r.bottom() + 4.0, Stroke::new(3.0_f32, ACCENT));
                            }
                            if resp.clicked() {
                                self.filter = i;
                                self.selected = 0;
                            }
                        }
                        ui.label(RichText::new("[RB]").color(DIM).small());
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let fs = if self.fullscreen { "Fenêtré" } else { "Plein écran" };
                        if ui.button(fs).clicked() {
                            self.toggle_fullscreen(ctx);
                        }
                        let label = if self.screen == Screen::Library { "⚙ Paramètres" } else { "← Bibliothèque" };
                        if ui.button(label).clicked() {
                            if self.screen == Screen::Library {
                                self.screen = Screen::Settings;
                            } else {
                                self.leave_settings();
                            }
                        }
                        if self.pad.available() {
                            ui.label(RichText::new("🎮").size(20.0).color(ACCENT));
                        }
                    });
                });
            });
    }

    fn bottom_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("bottom")
            .frame(egui::Frame::none().fill(PANEL).inner_margin(Margin::symmetric(28.0, 10.0)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some((msg, t)) = &self.status {
                        if t.elapsed() < Duration::from_secs(5) {
                            ui.label(RichText::new(msg).color(Color32::WHITE));
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let hints = match (&self.screen, &self.modal) {
                            (Screen::Settings, _) => "[B] / [Start] Retour",
                            (_, Some(Modal::Profile { .. })) => "[A] Jouer avec ce profil    [B] Annuler",
                            (_, Some(_)) => "[A] Valider    [B] Fermer",
                            _ => "[A] Jouer    [X] Détails    [Y] Favori    [LB/RB] Catégorie    [Start] Paramètres",
                        };
                        ui.label(RichText::new(hints).color(DIM));
                    });
                });
            });
    }

    fn library_ui(&mut self, ctx: &egui::Context) {
        let vis = self.visible();
        if self.selected >= vis.len() {
            self.selected = vis.len().saturating_sub(1);
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG).inner_margin(Margin::symmetric(28.0, 8.0)))
            .show(ctx, |ui| {
                // Hero: selected game info.
                if let Some(g) = vis.get(self.selected).map(|&i| &self.lib.games[i]) {
                    ui.label(RichText::new(&g.name).size(32.0).strong().color(Color32::WHITE));
                    let src = match &g.source {
                        Source::Steam { .. } => "Steam".to_string(),
                        Source::Emulator { emulator_id, .. } => {
                            self.lib.emulator(emulator_id).map(|e| e.name.clone()).unwrap_or_default()
                        }
                        Source::Manual { .. } => "Ajouté manuellement".into(),
                    };
                    let fav = if g.favorite { "  ★" } else { "" };
                    ui.label(RichText::new(format!("{src}{fav}")).color(ACCENT));
                    ui.add_space(10.0);
                } else {
                    ui.add_space(80.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("Aucun jeu ici").size(28.0).color(Color32::WHITE));
                        ui.label(RichText::new("Ouvre les Paramètres pour ajouter un émulateur, un dossier de ROMs ou un jeu.").color(DIM));
                    });
                    return;
                }

                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    let avail = ui.available_width();
                    self.cols = (((avail + GAP) / (CARD_W + GAP)) as usize).max(1);
                    let mut clicked = None;
                    let mut double = None;
                    let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
                    for (row, chunk) in vis.chunks(self.cols).enumerate() {
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = GAP;
                            for (c, &gi) in chunk.iter().enumerate() {
                                let pos = row * self.cols + c;
                                let (rect, resp) = ui.allocate_exact_size(Vec2::new(CARD_W, CARD_H + 30.0), Sense::click());
                                let sel = pos == self.selected;
                                let card = Rect::from_min_size(rect.min, Vec2::new(CARD_W, CARD_H));
                                let card = if sel { card.expand(6.0) } else { card };
                                let game = &self.lib.games[gi];
                                if sel {
                                    ui.painter().rect_filled(card.expand(4.0), 14.0, ACCENT.gamma_multiply(0.25));
                                }
                                paint_cover(ui, card, game);
                                if sel {
                                    ui.painter().rect_stroke(card, 10.0, Stroke::new(3.0_f32, ACCENT));
                                }
                                if game.favorite {
                                    ui.painter().text(card.right_top() + Vec2::new(-12.0, 10.0), Align2::RIGHT_TOP, "★", FontId::proportional(22.0), Color32::GOLD);
                                }
                                let label_rect = Rect::from_min_size(Pos2::new(rect.left(), rect.top() + CARD_H + 8.0), Vec2::new(CARD_W, 22.0));
                                ui.painter_at(label_rect).text(
                                    label_rect.left_center(),
                                    Align2::LEFT_CENTER,
                                    &game.name,
                                    FontId::proportional(15.0),
                                    if sel { Color32::WHITE } else { DIM },
                                );
                                if resp.hovered() && moved {
                                    self.selected = pos;
                                }
                                if resp.clicked() {
                                    clicked = Some(pos);
                                }
                                if resp.double_clicked() {
                                    double = Some(gi);
                                }
                                if resp.secondary_clicked() {
                                    self.selected = pos;
                                    self.open_details(gi);
                                }
                                if sel && self.scroll_to_selected {
                                    resp.scroll_to_me(Some(Align::Center));
                                    self.scroll_to_selected = false;
                                }
                            }
                        });
                    }
                    ui.add_space(20.0);
                    if let Some(p) = clicked {
                        self.selected = p;
                    }
                    if let Some(gi) = double {
                        self.start(self.lib.games[gi].id.clone());
                    }
                });
            });
    }

    fn modal_ui(&mut self, ctx: &egui::Context) {
        let Some(modal) = self.modal.take() else { return };
        // Dim background.
        egui::Area::new(egui::Id::new("dim")).fixed_pos(Pos2::ZERO).order(egui::Order::Middle).show(ctx, |ui| {
            let r = ctx.screen_rect();
            ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(170));
            ui.allocate_rect(r, Sense::click());
        });
        let mut next = Some(modal);
        let mut action: Option<(usize, bool)> = None; // (index, activate)
        egui::Window::new("modal")
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .order(egui::Order::Foreground)
            .frame(egui::Frame::window(&ctx.style()).fill(PANEL).inner_margin(Margin::same(28.0)).rounding(16.0))
            .show(ctx, |ui| match next.as_mut().unwrap() {
                Modal::Profile { game, idx } => {
                    let gname = self.game_idx(game).map(|i| self.lib.games[i].name.clone()).unwrap_or_default();
                    ui.label(RichText::new("Qui joue ?").size(30.0).strong().color(Color32::WHITE));
                    ui.label(RichText::new(gname).color(DIM));
                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 22.0;
                        for (i, p) in self.profiles_for(game).iter().enumerate() {
                            let (rect, resp) = ui.allocate_exact_size(Vec2::new(130.0, 160.0), Sense::click());
                            let sel = i == *idx;
                            let c = rect.center_top() + Vec2::new(0.0, 60.0);
                            let rad = if sel { 56.0 } else { 50.0 };
                            ui.painter().circle_filled(c, rad, name_color(&p.name));
                            if sel {
                                ui.painter().circle_stroke(c, rad + 4.0, Stroke::new(4.0_f32, ACCENT));
                            }
                            let initial = p.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
                            ui.painter().text(c, Align2::CENTER_CENTER, initial, FontId::proportional(44.0), Color32::WHITE);
                            ui.painter().text(
                                rect.center_bottom() - Vec2::new(0.0, 14.0),
                                Align2::CENTER_CENTER,
                                &p.name,
                                FontId::proportional(18.0),
                                if sel { Color32::WHITE } else { DIM },
                            );
                            if resp.hovered() {
                                *idx = i;
                            }
                            if resp.clicked() {
                                action = Some((i, true));
                            }
                        }
                    });
                }
                Modal::Details { game, idx, name, cover } => {
                    let g = self.game_idx(game).map(|i| self.lib.games[i].clone());
                    let Some(g) = g else { return };
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(160.0, 240.0), Sense::hover());
                        paint_cover(ui, rect, &g);
                        ui.add_space(12.0);
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&g.name).size(26.0).strong().color(Color32::WHITE));
                            match &g.source {
                                Source::Steam { app_id } => ui.label(RichText::new(format!("Steam · AppID {app_id}")).color(DIM)),
                                Source::Emulator { rom, .. } => ui.label(RichText::new(rom.display().to_string()).color(DIM)),
                                Source::Manual { exe, .. } => ui.label(RichText::new(exe.display().to_string()).color(DIM)),
                            };
                            ui.add_space(6.0);
                            ui.label("Nom");
                            ui.add(egui::TextEdit::singleline(name).desired_width(380.0));
                            ui.label("Jaquette (URL ou fichier)");
                            ui.horizontal(|ui| {
                                ui.add(egui::TextEdit::singleline(cover).desired_width(280.0));
                                if ui.button("Parcourir…").clicked() {
                                    if let Some(p) = rfd::FileDialog::new().add_filter("Image", &["png", "jpg", "jpeg", "webp"]).pick_file() {
                                        *cover = p.display().to_string();
                                    }
                                }
                            });
                        });
                    });
                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        for (i, a) in DETAIL_ACTIONS.iter().enumerate() {
                            let label = if i == 1 && g.favorite { "★  Retirer des favoris" } else { a };
                            let b = egui::Button::new(RichText::new(label).size(17.0))
                                .fill(if i == *idx { ACCENT } else { Color32::from_rgb(40, 52, 66) });
                            let r = ui.add(b);
                            if r.hovered() {
                                *idx = i;
                            }
                            if r.clicked() {
                                action = Some((i, true));
                            }
                        }
                    });
                }
            });

        if let Some((i, _)) = action {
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

    fn settings_ui(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG).inner_margin(Margin::symmetric(40.0, 10.0)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.set_max_width(900.0);
                    self.settings_general(ui);
                    ui.add_space(20.0);
                    self.settings_emulators(ui);
                    ui.add_space(20.0);
                    self.settings_manual(ui);
                    ui.add_space(20.0);
                    self.settings_hidden(ui);
                    ui.add_space(40.0);
                });
            });
    }

    fn settings_general(&mut self, ui: &mut egui::Ui) {
        ui.heading("Général");
        section(ui, |ui| {
            match scan::steam_root() {
                Some(p) => ui.label(format!("Steam détecté : {}", p.display())),
                None => ui.label(RichText::new("Steam non détecté sur cette machine").color(DIM)),
            };
            ui.checkbox(&mut self.lib.settings.scan_steam, "Détecter automatiquement les jeux Steam");
            ui.checkbox(&mut self.lib.settings.start_fullscreen, "Démarrer en plein écran (mode TV)");
            if ui.button("🔄 Rescanner tous les jeux").clicked() {
                self.rescan();
                self.notify("Scan terminé");
            }
        });
    }

    fn settings_emulators(&mut self, ui: &mut egui::Ui) {
        ui.heading("Émulateurs");
        ui.label(RichText::new(
            "Arguments : {rom} = chemin du jeu, {rom_dir} = son dossier. Arguments de profil : ajoutés quand un joueur est choisi, {profile} = valeur du profil.",
        ).color(DIM));
        let mut remove = None;
        let mut scan_one = None;
        for (i, emu) in self.lib.emulators.iter_mut().enumerate() {
            section(ui, |ui| {
                egui::CollapsingHeader::new(RichText::new(&emu.name).size(19.0).strong())
                    .id_salt(&emu.id)
                    .show(ui, |ui| emulator_form(ui, emu, &mut remove, &mut scan_one, i));
            });
        }
        if ui.button("➕ Ajouter un émulateur").clicked() {
            self.lib.emulators.push(Emulator::new());
        }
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
        ui.heading("Ajouter un jeu manuellement");
        let mut add = false;
        section(ui, |ui| {
            let f = &mut self.form;
            egui::Grid::new("manual").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                ui.label("Nom");
                ui.add(egui::TextEdit::singleline(&mut f.name).desired_width(420.0));
                ui.end_row();
                ui.label("Exécutable");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut f.exe).desired_width(320.0));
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
                ui.add(egui::TextEdit::singleline(&mut f.args).desired_width(420.0));
                ui.end_row();
                ui.label("Jaquette");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut f.cover).hint_text("URL ou fichier image").desired_width(320.0));
                    if ui.button("Parcourir…").clicked() {
                        if let Some(p) = rfd::FileDialog::new().add_filter("Image", &["png", "jpg", "jpeg", "webp"]).pick_file() {
                            f.cover = p.display().to_string();
                        }
                    }
                });
                ui.end_row();
            });
            add = ui.add_enabled(!f.name.trim().is_empty() && !f.exe.trim().is_empty(), egui::Button::new("➕ Ajouter le jeu")).clicked();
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
        ui.heading("Jeux masqués");
        let mut changed = false;
        section(ui, |ui| {
            for g in self.lib.games.iter_mut().filter(|g| g.hidden) {
                ui.horizontal(|ui| {
                    ui.label(&g.name);
                    if ui.small_button("Réafficher").clicked() {
                        g.hidden = false;
                        changed = true;
                    }
                });
            }
        });
        if changed {
            self.save();
        }
    }
}

fn section(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none().fill(PANEL).rounding(12.0).inner_margin(Margin::same(16.0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
    ui.add_space(8.0);
}

fn emulator_form(ui: &mut egui::Ui, emu: &mut Emulator, remove: &mut Option<usize>, scan_one: &mut Option<usize>, i: usize) {
    egui::Grid::new(("emu", &emu.id)).num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
        ui.label("Nom");
        ui.add(egui::TextEdit::singleline(&mut emu.name).desired_width(420.0));
        ui.end_row();

        ui.label("Application");
        ui.horizontal(|ui| {
            let mut s = emu.exe.display().to_string();
            if ui.add(egui::TextEdit::singleline(&mut s).desired_width(320.0)).changed() {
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
        ui.add(egui::TextEdit::singleline(&mut emu.args).hint_text("{rom}").desired_width(420.0));
        ui.end_row();

        ui.label("Arguments de profil");
        ui.add(egui::TextEdit::singleline(&mut emu.profile_args).hint_text("ex : --profile {profile}").desired_width(420.0));
        ui.end_row();

        ui.label("Extensions");
        ui.add(egui::TextEdit::singleline(&mut emu.extensions).hint_text("ex : nsp, xci, iso").desired_width(420.0));
        ui.end_row();
    });

    ui.add_space(6.0);
    ui.label(RichText::new("Dossiers de jeux").strong());
    let mut rm_dir = None;
    for (d, dir) in emu.rom_dirs.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.label(dir.display().to_string());
            if ui.small_button("✖").clicked() {
                rm_dir = Some(d);
            }
        });
    }
    if let Some(d) = rm_dir {
        emu.rom_dirs.remove(d);
    }
    if ui.button("📁 Ajouter un dossier").clicked() {
        if let Some(p) = rfd::FileDialog::new().pick_folder() {
            emu.rom_dirs.push(p);
        }
    }

    ui.add_space(6.0);
    ui.label(RichText::new("Profils joueurs").strong());
    ui.label(RichText::new("Si au moins un profil existe, l'app demande « Qui joue ? » avant de lancer un jeu de cet émulateur.").color(DIM));
    let mut rm_prof = None;
    for (p, prof) in emu.profiles.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut prof.name).hint_text("Nom affiché").desired_width(180.0));
            ui.add(egui::TextEdit::singleline(&mut prof.value).hint_text("Valeur {profile} (sinon le nom)").desired_width(260.0));
            if ui.small_button("✖").clicked() {
                rm_prof = Some(p);
            }
        });
    }
    if let Some(p) = rm_prof {
        emu.profiles.remove(p);
    }
    if ui.button("👤 Ajouter un profil").clicked() {
        emu.profiles.push(Profile { name: format!("Joueur {}", emu.profiles.len() + 1), value: String::new() });
    }

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        if ui.button("🔍 Scanner les jeux").clicked() {
            *scan_one = Some(i);
        }
        if ui.button(RichText::new("Supprimer l'émulateur").color(Color32::from_rgb(255, 110, 110))).clicked() {
            *remove = Some(i);
        }
    });
}
