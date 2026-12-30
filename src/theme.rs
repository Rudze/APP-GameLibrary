//! Apple-like dark theme: black background, system grays, SF font, pill buttons.

use eframe::egui::{
    self, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Margin, Painter, Pos2, Rect, Response,
    RichText, Rounding, Sense, Stroke, Vec2,
};

pub const BG: Color32 = Color32::BLACK;
pub const SURFACE: Color32 = Color32::from_rgb(28, 28, 30); // systemGray6
pub const SURFACE2: Color32 = Color32::from_rgb(44, 44, 46); // systemGray5
pub const SURFACE3: Color32 = Color32::from_rgb(58, 58, 60); // systemGray4
pub const SEPARATOR: Color32 = Color32::from_rgb(56, 56, 58);
pub const LABEL: Color32 = Color32::WHITE;
pub const SECONDARY: Color32 = Color32::from_rgb(142, 142, 147);
pub const ACCENT: Color32 = Color32::from_rgb(10, 132, 255);
pub const DESTRUCTIVE: Color32 = Color32::from_rgb(255, 69, 58);

const BOLD: &str = "bold";

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

/// System fonts: SF on macOS, Segoe UI on Windows. Falls back to egui's font.
fn load_fonts(ctx: &egui::Context) {
    let (regular, bold): (&[(&str, u32)], &[(&str, u32)]) = if cfg!(target_os = "macos") {
        (
            &[("/System/Library/Fonts/SFNS.ttf", 0), ("/System/Library/Fonts/HelveticaNeue.ttc", 0)],
            &[("/System/Library/Fonts/HelveticaNeue.ttc", 1)],
        )
    } else if cfg!(windows) {
        (&[("C:\\Windows\\Fonts\\segoeui.ttf", 0)], &[("C:\\Windows\\Fonts\\segoeuib.ttf", 0)])
    } else {
        (&[], &[])
    };
    let read = |list: &[(&str, u32)]| {
        list.iter().find_map(|(p, i)| std::fs::read(p).ok().map(|b| {
            let mut d = FontData::from_owned(b);
            d.index = *i;
            d
        }))
    };

    let mut fonts = FontDefinitions::default();
    let base = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if let Some(d) = read(regular) {
        fonts.font_data.insert("system".into(), d);
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "system".into());
    }
    let mut bold_family = base.clone();
    if let Some(d) = read(bold) {
        fonts.font_data.insert("system-bold".into(), d);
        bold_family.insert(0, "system-bold".into());
    } else if fonts.font_data.contains_key("system") {
        bold_family.insert(0, "system".into());
    }
    fonts.families.insert(FontFamily::Name(BOLD.into()), bold_family);
    ctx.set_fonts(fonts);
}

pub fn setup(ctx: &egui::Context) {
    load_fonts(ctx);
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = SURFACE;
    v.window_stroke = Stroke::NONE;
    v.window_rounding = Rounding::same(22.0);
    v.window_shadow = egui::epaint::Shadow { offset: Vec2::new(0.0, 24.0), blur: 60.0, spread: 0.0, color: Color32::from_black_alpha(220) };
    v.extreme_bg_color = SURFACE2;
    v.faint_bg_color = SURFACE;
    v.selection.bg_fill = ACCENT;
    v.selection.stroke = Stroke::new(1.0_f32, LABEL);
    v.hyperlink_color = ACCENT;
    for (w, fill) in [
        (&mut v.widgets.noninteractive, SURFACE),
        (&mut v.widgets.inactive, SURFACE2),
        (&mut v.widgets.hovered, SURFACE3),
        (&mut v.widgets.active, Color32::from_rgb(72, 72, 74)),
        (&mut v.widgets.open, SURFACE3),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::NONE;
        w.rounding = Rounding::same(8.0);
        w.expansion = 0.0;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, SEPARATOR);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, LABEL);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, LABEL);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, LABEL);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, LABEL);
    v.text_cursor.stroke = Stroke::new(2.0_f32, ACCENT);
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(15.0));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(15.0));
        s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(13.0));
        s.text_styles.insert(egui::TextStyle::Heading, bold(24.0));
        s.spacing.item_spacing = Vec2::new(10.0, 10.0);
        s.spacing.button_padding = Vec2::new(14.0, 7.0);
        s.spacing.interact_size.y = 30.0;
    });
}

pub fn name_colors(name: &str) -> (Color32, Color32) {
    let h = name.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    let hue = (h % 360) as f32 / 360.0;
    (
        egui::ecolor::Hsva::new(hue, 0.55, 0.62, 1.0).into(),
        egui::ecolor::Hsva::new((hue + 0.06) % 1.0, 0.65, 0.24, 1.0).into(),
    )
}

/// UV rect that crops a texture of `size` to fill `rect` (like CSS `object-fit: cover`).
pub fn cover_uv(size: Vec2, rect: Rect) -> Rect {
    let ta = size.x / size.y.max(1.0);
    let ra = rect.width() / rect.height().max(1.0);
    if ta > ra {
        let w = ra / ta;
        Rect::from_min_max(Pos2::new((1.0 - w) / 2.0, 0.0), Pos2::new((1.0 + w) / 2.0, 1.0))
    } else {
        let h = ta / ra;
        Rect::from_min_max(Pos2::new(0.0, (1.0 - h) / 2.0), Pos2::new(1.0, (1.0 + h) / 2.0))
    }
}

/// Linear gradient from `a` to `b`, top→bottom when `vertical`, else left→right.
pub fn gradient(painter: &Painter, rect: Rect, a: Color32, b: Color32, vertical: bool) {
    let mut m = egui::Mesh::default();
    let (lt, rt, rb, lb) = if vertical { (a, a, b, b) } else { (a, b, b, a) };
    m.colored_vertex(rect.left_top(), lt);
    m.colored_vertex(rect.right_top(), rt);
    m.colored_vertex(rect.right_bottom(), rb);
    m.colored_vertex(rect.left_bottom(), lb);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    painter.add(m);
}

fn pill_size(ui: &egui::Ui, text: &str) -> (Vec2, std::sync::Arc<egui::Galley>) {
    // PLACEHOLDER: the color is chosen when painting.
    let galley = ui.painter().layout_no_wrap(text.to_string(), bold(15.0), Color32::PLACEHOLDER);
    (Vec2::new(galley.size().x + 40.0, 40.0), galley)
}

fn draw_pill(ui: &egui::Ui, rect: Rect, galley: std::sync::Arc<egui::Galley>, primary: bool, destructive: bool, hovered: bool) {
    let (fill, text) = if primary {
        (if hovered { Color32::from_gray(225) } else { LABEL }, Color32::BLACK)
    } else {
        (if hovered { SURFACE3 } else { SURFACE2 }, if destructive { DESTRUCTIVE } else { LABEL })
    };
    ui.painter().rect_filled(rect, rect.height() / 2.0, fill);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, text);
}

/// Rounded "capsule" button. `primary` = white with black text (focused / main action).
pub fn pill(ui: &mut egui::Ui, text: &str, primary: bool, destructive: bool) -> Response {
    let (size, galley) = pill_size(ui, text);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    draw_pill(ui, rect, galley, primary, destructive, resp.hovered());
    resp
}

pub fn circle_button(ui: &mut egui::Ui, icon: &str, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
    ui.painter().circle_filled(rect.center(), 18.0, if resp.hovered() { SURFACE3 } else { SURFACE2 });
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, icon, FontId::proportional(16.0), LABEL);
    resp.on_hover_text(tip)
}

/// Round button with a white picture.
pub fn picture_button(ui: &mut egui::Ui, picture: egui::ImageSource, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
    ui.painter().circle_filled(rect.center(), 18.0, if resp.hovered() { SURFACE3 } else { SURFACE2 });
    // The picture is larger than the button: mipmaps keep it smooth.
    let options = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
    egui::Image::new(picture).texture_options(options).tint(LABEL).paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(20.0)));
    resp.on_hover_text(tip)
}

/// Round button with a power symbol.
pub fn power_button(ui: &mut egui::Ui) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
    let c = rect.center();
    ui.painter().circle_filled(c, 18.0, if resp.hovered() { SURFACE3 } else { SURFACE2 });
    let stroke = Stroke::new(1.8_f32, LABEL);
    let r = 7.5;
    // Open circle (gap at the top) + vertical bar.
    // Angle measured clockwise from the top, leaving a gap of ±40° around the bar.
    let points: Vec<Pos2> = (0..=40)
        .map(|i| {
            let a = (40.0_f32 + 280.0 * i as f32 / 40.0).to_radians();
            Pos2::new(c.x + a.sin() * r, c.y - a.cos() * r)
        })
        .collect();
    ui.painter().add(egui::Shape::line(points, stroke));
    ui.painter().line_segment([c - Vec2::new(0.0, 9.0), c - Vec2::new(0.0, 1.5)], stroke);
    resp.on_hover_text("Alimentation")
}

/// Round button with a speaker.
pub fn sound_button(ui: &mut egui::Ui) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
    let c = rect.center();
    let at = |x: f32, y: f32| Pos2::new(c.x + x, c.y + y);
    ui.painter().circle_filled(c, 18.0, if resp.hovered() { SURFACE3 } else { SURFACE2 });
    ui.painter().rect_filled(Rect::from_min_max(at(-9.0, -3.0), at(-5.0, 3.0)), 1.0, LABEL);
    let cone = vec![at(-6.0, -3.0), at(-1.0, -7.5), at(-1.0, 7.5), at(-6.0, 3.0)];
    ui.painter().add(egui::Shape::convex_polygon(cone, LABEL, Stroke::NONE));
    for r in [4.5_f32, 8.5] {
        let wave = (-10..=10).map(|i| (i as f32 * 4.5).to_radians()).map(|a| at(a.cos() * r, a.sin() * r)).collect();
        ui.painter().add(egui::Shape::line(wave, Stroke::new(1.8_f32, LABEL)));
    }
    resp.on_hover_text("Son et micro")
}

/// Entry of a list of choices: `tag` on the right says what uses it.
pub fn choice_item(ui: &mut egui::Ui, text: &str, tag: &str, focused: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(400.0, 46.0), Sense::click());
    let (fill, color) = if focused { (LABEL, Color32::BLACK) } else if resp.hovered() { (SURFACE3, LABEL) } else { (SURFACE2, LABEL) };
    ui.painter().rect_filled(rect, 23.0, fill);
    let tag = ui.painter().layout_no_wrap(tag.to_string(), bold(13.0), Color32::PLACEHOLDER);
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), bold(15.0), Color32::PLACEHOLDER);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 52.0 - tag.size().x);
    let name = ui.painter().layout_job(job);
    ui.painter().galley(Pos2::new(rect.left() + 20.0, rect.center().y - name.size().y / 2.0), name, color);
    ui.painter().galley(Pos2::new(rect.right() - 20.0 - tag.size().x, rect.center().y - tag.size().y / 2.0), tag, color);
    resp
}

/// Full-width menu entry: white when focused.
pub fn menu_item(ui: &mut egui::Ui, text: &str, focused: bool) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), bold(16.0), Color32::PLACEHOLDER);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(300.0, 46.0), Sense::click());
    let (fill, color) = if focused { (LABEL, Color32::BLACK) } else if resp.hovered() { (SURFACE3, LABEL) } else { (SURFACE2, LABEL) };
    ui.painter().rect_filled(rect, 23.0, fill);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    resp
}

/// Small rounded key label for the controller hints.
pub fn keycap(ui: &mut egui::Ui, key: &str) {
    let galley = ui.painter().layout_no_wrap(key.to_string(), bold(12.0), LABEL);
    let size = Vec2::new((galley.size().x + 12.0).max(22.0), 22.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 11.0, SURFACE2);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, LABEL);
}

/// Grouped section like in System Settings: small caps header, rounded box, optional footer.
pub fn group(ui: &mut egui::Ui, header: &str, footer: Option<&str>, add: impl FnOnce(&mut egui::Ui)) {
    if !header.is_empty() {
        ui.add_space(14.0);
        ui.label(RichText::new(header).size(12.0).color(SECONDARY));
    }
    egui::Frame::none().fill(SURFACE).rounding(12.0).inner_margin(Margin::same(16.0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
    if let Some(f) = footer {
        ui.label(RichText::new(f).size(12.0).color(SECONDARY));
    }
    ui.add_space(4.0);
}

pub fn separator(ui: &mut egui::Ui) {
    ui.add_space(6.0);
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0_f32, SEPARATOR));
    ui.add_space(6.0);
}
