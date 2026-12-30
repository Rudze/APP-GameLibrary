//! Background of the games page: the cover of the selected game, very blurred, fading from one
//! game to the next.

use crate::model::Game;
use crate::theme::{cover_uv, gradient, name_colors};
use eframe::egui::load::ImagePoll;
use eframe::egui::{self, Color32, ColorImage, Painter, Rect, SizeHint, TextureHandle, TextureOptions, Vec2};
use image::imageops::{blur, resize, thumbnail, FilterType};
use image::{Rgba, RgbaImage};
use std::time::Instant;

const FADE: f32 = 0.45;
/// Brightness of the picture, so that texts stay readable.
const LIGHT: f32 = 0.42;

struct Layer {
    key: String,
    texture: TextureHandle,
    since: Instant,
    /// Brightness when a new layer started to cover it.
    from: f32,
}

#[derive(Default)]
pub struct Ambient {
    current: Option<Layer>,
    previous: Option<Layer>,
}

impl Ambient {
    pub fn paint(&mut self, ctx: &egui::Context, painter: &Painter, rect: Rect, game: Option<&Game>) {
        if let Some(game) = game {
            let cover = game.cover_candidates().into_iter().find_map(|uri| {
                match ctx.try_load_image(&uri, SizeHint::default()) {
                    Ok(ImagePoll::Ready { image }) => Some((uri, image)),
                    _ => None,
                }
            });
            let key = cover.as_ref().map_or_else(|| format!("name:{}", game.name), |(uri, _)| uri.clone());
            if self.current.as_ref().map(|l| &l.key) != Some(&key) {
                let small = match &cover {
                    Some((_, image)) => soften(image),
                    None => plain(&game.name),
                };
                let texture = ctx.load_texture(format!("ambient:{key}"), small, TextureOptions::LINEAR);
                self.previous = self.current.take().map(|l| Layer { from: l.light(), ..l });
                self.current = Some(Layer { key, texture, since: Instant::now(), from: 0.0 });
            }
        }
        let Some(current) = &self.current else { return };
        let t = current.light();
        for (layer, light) in [(self.previous.as_ref(), self.previous.as_ref().map_or(0.0, |l| l.from * (1.0 - t))), (Some(current), t)] {
            let Some(layer) = layer else { continue };
            // Added to the black window: a cross-fade keeps the same brightness.
            let v = (255.0 * LIGHT * light) as u8;
            let tint = Color32::from_rgba_premultiplied(v, v, v, 0);
            painter.image(layer.texture.id(), rect, cover_uv(Vec2::new(2.0, 3.0), rect), tint);
        }
        gradient(painter, rect, Color32::from_black_alpha(40), Color32::from_black_alpha(215), true);
        if t < 1.0 {
            ctx.request_repaint();
        } else {
            self.previous = None;
        }
    }
}

impl Layer {
    fn light(&self) -> f32 {
        let t = (self.since.elapsed().as_secs_f32() / FADE).min(1.0);
        t * t * (3.0 - 2.0 * t)
    }
}

/// Small blurred copy of a cover (2:3), smooth once stretched over the window.
fn soften(image: &ColorImage) -> ColorImage {
    let [w, h] = image.size;
    let bytes: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
    let Some(full) = RgbaImage::from_raw(w as u32, h as u32, bytes) else { return plain("") };
    let small = blur(&thumbnail(&full, 32, 48), 4.0);
    to_color(&resize(&small, 128, 192, FilterType::CatmullRom))
}

/// Without a cover: the colors of its card.
fn plain(name: &str) -> ColorImage {
    let (top, bottom) = name_colors(name);
    let small = RgbaImage::from_fn(2, 3, |_, y| {
        let mix = |a: u8, b: u8| ((a as u32 * (2 - y) + b as u32 * y) / 2) as u8;
        Rgba([mix(top.r(), bottom.r()), mix(top.g(), bottom.g()), mix(top.b(), bottom.b()), 255])
    });
    to_color(&resize(&small, 128, 192, FilterType::Triangle))
}

fn to_color(image: &RgbaImage) -> ColorImage {
    ColorImage::from_rgba_premultiplied([image.width() as usize, image.height() as usize], image)
}
