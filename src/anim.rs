//! Animated covers: GIF, WebP and APNG.
//!
//! egui shows the first picture of these files. For the animated ones, a thread decodes the
//! pictures one after the other into a single texture: an animated cover would take hundreds of MB
//! if all its pictures were kept. It waits while the cover is not on screen, or another window
//! (a game) is in front.

use eframe::egui::load::{BytesPoll, SizedTexture};
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use image::codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder};
use image::{AnimationDecoder, Frames, ImageDecoder, ImageFormat, RgbaImage};
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

/// Larger pictures are reduced to this height, enough for a cover.
const MAX_HEIGHT: u32 = 900;
/// Larger pictures are not animated.
const MAX_SIDE: u32 = 4096;
/// A cover not painted for this long is off screen.
const HIDDEN: Duration = Duration::from_millis(500);

struct Shared {
    /// Next picture to show.
    next: Mutex<Option<ColorImage>>,
    painted: Mutex<Instant>,
}

struct Animation {
    shared: Arc<Shared>,
    texture: Option<TextureHandle>,
}

/// `None`: not animated.
type Animations = Arc<Mutex<HashMap<String, Option<Animation>>>>;

/// Current picture of an animated cover. `None` if it isn't animated, or not ready yet.
pub fn texture(ctx: &egui::Context, uri: &str) -> Option<SizedTexture> {
    let all = ctx.data_mut(|d| d.get_temp_mut_or_default::<Animations>(egui::Id::new("animated covers")).clone());
    let mut all = all.lock().ok()?;
    if !all.contains_key(uri) {
        let Ok(BytesPoll::Ready { bytes, .. }) = ctx.try_load_bytes(uri) else { return None };
        let animated = frames(&bytes).is_some();
        let animation = animated.then(|| {
            let shared = Arc::new(Shared { next: Mutex::new(None), painted: Mutex::new(Instant::now()) });
            let (weak, ctx) = (Arc::downgrade(&shared), ctx.clone());
            std::thread::spawn(move || play(&bytes, &weak, &ctx));
            Animation { shared, texture: None }
        });
        all.insert(uri.to_string(), animation);
    }
    let animation = all.get_mut(uri)?.as_mut()?;
    if ctx.input(|i| i.focused) {
        *animation.shared.painted.lock().ok()? = Instant::now();
    }
    if let Some(picture) = animation.shared.next.lock().ok()?.take() {
        match &mut animation.texture {
            Some(t) => t.set(picture, TextureOptions::LINEAR),
            None => animation.texture = Some(ctx.load_texture(uri, picture, TextureOptions::LINEAR)),
        }
    }
    animation.texture.as_ref().map(SizedTexture::from_handle)
}

/// Pictures of an animated file. `None` for the other files.
fn frames(bytes: &[u8]) -> Option<Frames<'_>> {
    fn fits(decoder: &impl ImageDecoder) -> bool {
        let (w, h) = decoder.dimensions();
        w <= MAX_SIDE && h <= MAX_SIDE
    }
    let data = Cursor::new(bytes);
    match image::guess_format(bytes).ok()? {
        ImageFormat::Gif => GifDecoder::new(data).ok().filter(fits).map(|d| d.into_frames()),
        ImageFormat::WebP => WebPDecoder::new(data).ok().filter(|d| fits(d) && d.has_animation()).map(|d| d.into_frames()),
        ImageFormat::Png => {
            let decoder = PngDecoder::new(data).ok().filter(fits)?;
            decoder.is_apng().ok()?.then(|| decoder.apng().ok()).flatten().map(|d| d.into_frames())
        }
        _ => None,
    }
}

/// Shows the pictures in a loop, until the app closes or a picture can't be read.
fn play(bytes: &[u8], shared: &Weak<Shared>, ctx: &egui::Context) {
    let mut due = Instant::now();
    loop {
        let Some(frames) = frames(bytes) else { return };
        let mut count = 0;
        for frame in frames {
            let Ok(frame) = frame else { return };
            let time = duration(frame.delay().numer_denom_ms());
            let picture = picture(frame.into_buffer());
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
            loop {
                let Some(shared) = shared.upgrade() else { return };
                let Ok(painted) = shared.painted.lock().map(|p| *p) else { return };
                if painted.elapsed() < HIDDEN {
                    if let Ok(mut next) = shared.next.lock() {
                        *next = Some(picture);
                    }
                    break;
                }
                drop(shared);
                std::thread::sleep(Duration::from_millis(100));
            }
            ctx.request_repaint();
            // Late (slow decoding, or it was hidden): go on from now instead of catching up.
            due = due.max(Instant::now().checked_sub(time).unwrap_or(due)) + time;
            count += 1;
        }
        if count < 2 {
            return;
        }
    }
}

/// Time of a picture on screen. Like browsers, almost no time means 100 ms.
fn duration((numer, denom): (u32, u32)) -> Duration {
    let time = Duration::from_micros(numer as u64 * 1000 / denom.max(1) as u64);
    if time <= Duration::from_millis(10) {
        Duration::from_millis(100)
    } else {
        time
    }
}

fn picture(mut image: RgbaImage) -> ColorImage {
    if image.height() > MAX_HEIGHT {
        let width = (image.width() * MAX_HEIGHT / image.height()).max(1);
        image = image::imageops::thumbnail(&image, width, MAX_HEIGHT);
    }
    ColorImage::from_rgba_unmultiplied([image.width() as usize, image.height() as usize], &image)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use image::{Delay, Frame, Rgba};

    const COLORS: [[u8; 4]; 3] = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]];

    fn still(color: [u8; 4], format: ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        RgbaImage::from_pixel(60, 90, Rgba(color)).write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    fn gif() -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut out);
        for c in COLORS {
            let image = RgbaImage::from_pixel(60, 90, Rgba(c));
            encoder.encode_frame(Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(200, 1))).unwrap();
        }
        drop(encoder);
        out
    }

    fn webp() -> Vec<u8> {
        let chunk = |name: &[u8], data: &[u8]| [name, &(data.len() as u32).to_le_bytes(), data, &vec![0; data.len() % 2]].concat();
        let size = [59, 0, 0, 89, 0, 0];
        let mut body = b"WEBP".to_vec();
        body.extend(chunk(b"VP8X", &[&[0x12, 0, 0, 0][..], &size].concat()));
        body.extend(chunk(b"ANIM", &[0; 6]));
        for c in COLORS {
            // The still file is `RIFF` + size + `WEBP` + its picture.
            let picture = still(c, ImageFormat::WebP)[12..].to_vec();
            body.extend(chunk(b"ANMF", &[&[0; 6][..], &size, &[200, 0, 0, 0], &picture].concat()));
        }
        chunk(b"RIFF", &body)
    }

    fn apng() -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, 60, 90);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_animated(3, 0).unwrap();
        encoder.set_frame_delay(200, 1000).unwrap();
        let mut writer = encoder.write_header().unwrap();
        for c in COLORS {
            writer.write_image_data(&c.repeat(60 * 90)).unwrap();
        }
        writer.finish().unwrap();
        out
    }

    #[test]
    fn animated_files() {
        for (name, bytes) in [("gif", gif()), ("webp", webp()), ("png", apng())] {
            // GAMELIB_TEST_COVERS: also write them, to try them in the app.
            if let Some(dir) = std::env::var_os("GAMELIB_TEST_COVERS") {
                std::fs::write(std::path::Path::new(&dir).join(format!("anim.{name}")), &bytes).unwrap();
            }
            let got: Vec<_> = frames(&bytes).unwrap().map(|f| f.unwrap()).collect();
            assert_eq!(got.len(), 3, "{name}");
            for (frame, color) in got.iter().zip(COLORS) {
                assert_eq!(frame.buffer().get_pixel(30, 45).0, color, "{name}");
                assert_eq!(duration(frame.delay().numer_denom_ms()), Duration::from_millis(200), "{name}");
            }
        }
    }

    #[test]
    fn still_files() {
        for format in [ImageFormat::Png, ImageFormat::WebP] {
            assert!(frames(&still(COLORS[0], format)).is_none());
        }
        assert!(frames(b"not an image").is_none());
    }

    #[test]
    fn sizes_and_times() {
        assert_eq!(picture(RgbaImage::new(1200, 1800)).size, [600, 900]);
        assert_eq!(picture(RgbaImage::new(60, 90)).size, [60, 90]);
        assert_eq!(duration((0, 1)), Duration::from_millis(100));
    }
}
