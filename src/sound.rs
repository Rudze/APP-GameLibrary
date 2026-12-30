//! Short interface sounds, made by the app itself: no audio file.
//!
//! The audio device is closed when nothing was played for a while: an open one keeps Windows from
//! going to sleep, and is of no use while a game is running.

use sdl3_sys::everything::*;
use std::f32::consts::TAU;
use std::time::{Duration, Instant};

const RATE: usize = 48_000;
const IDLE: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    /// Another game, button or tab is selected.
    Move,
    /// A page or a window opens.
    Open,
    Back,
    /// A game starts.
    Launch,
}

/// What is selected on screen. The sound to play comes from what changed since the last frame,
/// whatever moved it: controller, keyboard or mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Place {
    /// 0 = games, 1 = settings.
    pub screen: u8,
    /// Kind of window shown over the page, 0 = none.
    pub window: u8,
    /// Position in the window, else in the page.
    pub index: usize,
}

pub fn between(before: Place, after: Place) -> Option<Sound> {
    if before == after {
        None
    } else if after.window != before.window {
        Some(if after.window == 0 { Sound::Back } else { Sound::Open })
    } else if after.screen != before.screen {
        Some(if after.screen == 0 { Sound::Back } else { Sound::Open })
    } else {
        Some(Sound::Move)
    }
}

/// Notes of a sound: (start in seconds, frequency, volume, fade time in seconds).
fn notes(sound: Sound) -> &'static [(f32, f32, f32, f32)] {
    match sound {
        Sound::Move => &[(0.0, 740.0, 0.16, 0.014), (0.0, 1480.0, 0.05, 0.007)],
        Sound::Open => &[(0.0, 587.3, 0.13, 0.05), (0.055, 880.0, 0.13, 0.08)],
        Sound::Back => &[(0.0, 587.3, 0.12, 0.04), (0.05, 392.0, 0.12, 0.07)],
        Sound::Launch => {
            &[(0.0, 392.0, 0.11, 0.25), (0.08, 587.3, 0.11, 0.25), (0.16, 784.0, 0.11, 0.3), (0.24, 1174.7, 0.1, 0.4)]
        }
    }
}

fn samples(sound: Sound) -> Vec<f32> {
    let notes = notes(sound);
    // After 6 fade times a note is silent.
    let length = notes.iter().map(|(start, _, _, fade)| start + fade * 6.0).fold(0.0, f32::max);
    (0..(length * RATE as f32) as usize)
        .map(|i| {
            let time = i as f32 / RATE as f32;
            let left = length - time;
            let sum: f32 = notes
                .iter()
                .filter(|(start, ..)| time >= *start)
                .map(|(start, freq, volume, fade)| {
                    let t = time - start;
                    // 2 ms to rise, else it clicks.
                    (TAU * freq * t).sin() * volume * (t / 0.002).min(1.0) * (-t / fade).exp()
                })
                .sum();
            sum * (left / 0.004).min(1.0)
        })
        .collect()
}

/// Lives on the SDL thread, see `gamepad`.
#[derive(Default)]
pub struct Player {
    ready: Option<bool>,
    stream: Option<*mut SDL_AudioStream>,
    last: Option<Instant>,
}

impl Player {
    pub fn play(&mut self, sound: Sound) {
        // SAFETY: SDL is only used from this thread; the stream is open until `close`.
        unsafe {
            if !*self.ready.get_or_insert_with(|| SDL_InitSubSystem(SDL_INIT_AUDIO)) {
                return;
            }
            let stream = match self.stream {
                Some(s) => s,
                None => {
                    let spec = SDL_AudioSpec { format: SDL_AUDIO_F32, channels: 1, freq: RATE as i32 };
                    let s = SDL_OpenAudioDeviceStream(SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK, &spec, None, std::ptr::null_mut());
                    if s.is_null() {
                        return;
                    }
                    SDL_ResumeAudioStreamDevice(s);
                    self.stream = Some(s);
                    s
                }
            };
            // The new sound replaces the end of the last one.
            SDL_ClearAudioStream(stream);
            let data = samples(sound);
            SDL_PutAudioStreamData(stream, data.as_ptr().cast(), std::mem::size_of_val(&data[..]) as i32);
            SDL_FlushAudioStream(stream);
            self.last = Some(Instant::now());
        }
    }

    pub fn close_if_idle(&mut self) {
        if self.last.is_some_and(|t| t.elapsed() > IDLE) {
            if let Some(stream) = self.stream.take() {
                // SAFETY: it was open, and is forgotten.
                unsafe { SDL_DestroyAudioStream(stream) };
            }
            self.last = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_changed() {
        let games = Place::default();
        let picker = Place { window: 1, ..games };
        assert_eq!(between(games, games), None);
        assert_eq!(between(games, Place { index: 1, ..games }), Some(Sound::Move));
        assert_eq!(between(games, Place { screen: 1, ..games }), Some(Sound::Open));
        assert_eq!(between(Place { screen: 1, index: 3, window: 0 }, games), Some(Sound::Back));
        assert_eq!(between(games, picker), Some(Sound::Open));
        assert_eq!(between(picker, Place { index: 1, ..picker }), Some(Sound::Move));
        assert_eq!(between(picker, Place { window: 2, index: 1, ..games }), Some(Sound::Open));
        assert_eq!(between(picker, games), Some(Sound::Back));
    }

    #[test]
    fn clean_sounds() {
        for sound in [Sound::Move, Sound::Open, Sound::Back, Sound::Launch] {
            let s = samples(sound);
            let peak = s.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!((0.05..0.6).contains(&peak), "{sound:?}: {peak}");
            // No click at both ends.
            assert!(s[0].abs() < 0.001 && s[s.len() - 1].abs() < 0.001, "{sound:?}");
        }
        assert!(samples(Sound::Move).len() < RATE / 8, "short enough to move fast");
    }

    /// Needs speakers: `cargo test plays -- --ignored`.
    #[test]
    #[ignore]
    fn plays() {
        let mut p = Player::default();
        for sound in [Sound::Move, Sound::Open, Sound::Back, Sound::Launch] {
            p.play(sound);
            let stream = p.stream.expect("audio device");
            std::thread::sleep(Duration::from_secs_f32(samples(sound).len() as f32 / RATE as f32 + 0.3));
            // SAFETY: the stream is open.
            assert_eq!(unsafe { SDL_GetAudioStreamQueued(stream) }, 0, "{sound:?} was played");
        }
        p.last = Instant::now().checked_sub(IDLE * 2);
        p.close_if_idle();
        assert!(p.stream.is_none());
    }
}
