//! Controllers through SDL3, the same library Eglantine uses: navigation, button capture for
//! remapping, and the exact controller ids / bindings Eglantine expects in its config.

use crate::model::{Controls, PadInput};
use crate::sound::{Player, Sound};
use sdl3_sys::everything::*;
use std::collections::HashMap;
use std::ffi::{c_char, CStr};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nav {
    Up,
    Down,
    Left,
    Right,
    Accept,
    Back,
    Details,
    Menu,
    Power,
    PrevTab,
    NextTab,
    Discord,
}

/// Players' `[Controls]` values for Eglantine.
pub type Players = Vec<Vec<(String, String)>>;
type Request = (Controls, mpsc::Sender<Players>);

/// Player slots in Eglantine.
const MAX_PLAYERS: usize = 8;

#[derive(Default)]
struct Shared {
    navs: Vec<Nav>,
    last_input: Option<PadInput>,
    names: Vec<String>,
}

/// Controller access for the UI. SDL runs on its own thread: on macOS its device scan spins the
/// run loop, which must not happen inside the window's event handling.
pub struct Pad {
    shared: Arc<Mutex<Shared>>,
    requests: mpsc::Sender<Request>,
    sounds: mpsc::Sender<Sound>,
}

impl Pad {
    /// `raw_input`: Eglantine's own "raw input" setting, see `eglantine::raw_input`.
    pub fn new(raw_input: bool) -> Self {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (tx, rx) = mpsc::channel::<Request>();
        let (sounds, to_play) = mpsc::channel::<Sound>();
        let state = shared.clone();
        std::thread::spawn(move || {
            let mut w = Worker::new(raw_input);
            if !w.ready {
                return;
            }
            let mut player = Player::default();
            loop {
                let navs = w.poll();
                if let Ok(mut s) = state.lock() {
                    s.navs.extend(navs);
                    if let Some(i) = w.last_input.take() {
                        s.last_input = Some(i);
                    }
                    s.names = w.names();
                }
                loop {
                    match rx.try_recv() {
                        Ok((controls, reply)) => {
                            let _ = reply.send(w.eglantine_players(&controls));
                        }
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => return,
                    }
                }
                // Only the last one if several are waiting.
                match to_play.try_iter().last() {
                    Some(sound) => player.play(sound),
                    None => player.close_if_idle(),
                }
                std::thread::sleep(Duration::from_millis(8));
            }
        });
        Self { shared, requests: tx, sounds }
    }

    pub fn play(&self, sound: Sound) {
        let _ = self.sounds.send(sound);
    }

    pub fn available(&self) -> bool {
        self.shared.lock().map(|s| !s.names.is_empty()).unwrap_or(false)
    }

    pub fn names(&self) -> Vec<String> {
        self.shared.lock().map(|s| s.names.clone()).unwrap_or_default()
    }

    pub fn poll(&mut self) -> Vec<Nav> {
        self.shared.lock().map(|mut s| std::mem::take(&mut s.navs)).unwrap_or_default()
    }

    /// Last button / trigger pressed (for remapping).
    pub fn take_input(&mut self) -> Option<PadInput> {
        self.shared.lock().ok().and_then(|mut s| s.last_input.take())
    }

    pub fn clear_input(&mut self) {
        let _ = self.take_input();
    }

    pub fn eglantine_players(&self, controls: &Controls) -> Players {
        let (tx, rx) = mpsc::channel();
        if self.requests.send((controls.clone(), tx)).is_err() {
            return Vec::new();
        }
        rx.recv_timeout(Duration::from_secs(1)).unwrap_or_default()
    }
}

struct Worker {
    /// False if SDL could not start: no controller support.
    ready: bool,
    /// Open controllers, in connection order (player 1, 2…).
    controllers: Vec<*mut SDL_Gamepad>,
    /// Controller used last: player 1 in Eglantine.
    active: Option<SDL_JoystickID>,
    stick: (i8, i8),
    triggers: [bool; 2],
    /// Last button / trigger pressed, for remapping.
    pub last_input: Option<PadInput>,
}

impl Worker {
    fn new(raw_input: bool) -> Self {
        for (hint, value) in [
            // The window belongs to winit, not SDL: keep receiving events.
            (c"SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", c"1"),
            // GameController.framework needs the main thread; IOKit / HIDAPI see the same pads.
            (c"SDL_JOYSTICK_MFI", c"0"),
            // Same drivers as Eglantine (sdl_driver.cpp): the driver is part of the controller id
            // and decides the button / axis numbers.
            (c"SDL_JOYSTICK_RAWINPUT", if raw_input { c"1" } else { c"0" }),
            (c"SDL_JOYSTICK_HIDAPI_XBOX", c"0"),
            (c"SDL_JOYSTICK_HIDAPI_STEAM", c"1"),
            (c"SDL_JOYSTICK_ENHANCED_REPORTS", c"1"),
        ] {
            // SAFETY: both are valid C strings, copied by SDL.
            unsafe { SDL_SetHint(hint.as_ptr(), value.as_ptr()) };
        }
        // SAFETY: SDL is only used from this thread.
        let ready = unsafe { SDL_Init(SDL_INIT_GAMEPAD) };
        Self { ready, controllers: Vec::new(), active: None, stick: (0, 0), triggers: [false; 2], last_input: None }
    }

    fn names(&self) -> Vec<String> {
        // SAFETY: the controllers are open.
        self.controllers.iter().map(|&c| unsafe { text(SDL_GetGamepadName(c)) }).collect()
    }

    fn poll(&mut self) -> Vec<Nav> {
        let mut out = Vec::new();
        let mut ev = SDL_Event::default();
        // SAFETY: `ev` is written by SDL, and each union field is read only for its own event type.
        while unsafe { SDL_PollEvent(&mut ev) } {
            match SDL_EventType(unsafe { ev.r#type }) {
                SDL_EVENT_GAMEPAD_ADDED => {
                    // Opening an already open controller returns the same handle.
                    let c = unsafe { SDL_OpenGamepad(ev.gdevice.which) };
                    if !c.is_null() && !self.controllers.contains(&c) {
                        self.controllers.push(c);
                    }
                }
                SDL_EVENT_GAMEPAD_REMOVED => {
                    let id = unsafe { ev.gdevice.which };
                    self.controllers.retain(|&c| {
                        let gone = unsafe { SDL_GetGamepadID(c) } == id;
                        if gone {
                            unsafe { SDL_CloseGamepad(c) };
                        }
                        !gone
                    });
                }
                SDL_EVENT_GAMEPAD_BUTTON_DOWN => {
                    self.active = Some(unsafe { ev.gbutton.which });
                    let button = SDL_GamepadButton(unsafe { ev.gbutton.button } as _);
                    self.last_input = Some(PadInput::Button(unsafe { text(SDL_GetGamepadStringForButton(button)) }));
                    out.push(match button {
                        SDL_GAMEPAD_BUTTON_DPAD_UP => Nav::Up,
                        SDL_GAMEPAD_BUTTON_DPAD_DOWN => Nav::Down,
                        SDL_GAMEPAD_BUTTON_DPAD_LEFT => Nav::Left,
                        SDL_GAMEPAD_BUTTON_DPAD_RIGHT => Nav::Right,
                        SDL_GAMEPAD_BUTTON_SOUTH => Nav::Accept,
                        SDL_GAMEPAD_BUTTON_EAST => Nav::Back,
                        SDL_GAMEPAD_BUTTON_WEST => Nav::Details,
                        SDL_GAMEPAD_BUTTON_NORTH => Nav::Discord,
                        SDL_GAMEPAD_BUTTON_START => Nav::Menu,
                        SDL_GAMEPAD_BUTTON_BACK => Nav::Power,
                        SDL_GAMEPAD_BUTTON_LEFT_SHOULDER => Nav::PrevTab,
                        SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER => Nav::NextTab,
                        _ => continue,
                    });
                }
                SDL_EVENT_GAMEPAD_AXIS_MOTION => {
                    let (axis, value) = unsafe { (SDL_GamepadAxis(ev.gaxis.axis as _), ev.gaxis.value) };
                    let v = value as f32 / 32767.0;
                    if v.abs() > 0.6 {
                        self.active = Some(unsafe { ev.gaxis.which });
                    }
                    match axis {
                        SDL_GAMEPAD_AXIS_LEFTX => {
                            let s = step(self.stick.0, v);
                            if s != self.stick.0 && s != 0 {
                                out.push(if s > 0 { Nav::Right } else { Nav::Left });
                            }
                            self.stick.0 = s;
                        }
                        SDL_GAMEPAD_AXIS_LEFTY => {
                            // SDL: positive Y = down.
                            let s = step(self.stick.1, v);
                            if s != self.stick.1 && s != 0 {
                                out.push(if s > 0 { Nav::Down } else { Nav::Up });
                            }
                            self.stick.1 = s;
                        }
                        SDL_GAMEPAD_AXIS_LEFT_TRIGGER | SDL_GAMEPAD_AXIS_RIGHT_TRIGGER => {
                            let i = (axis == SDL_GAMEPAD_AXIS_RIGHT_TRIGGER) as usize;
                            let pressed = v > 0.6;
                            if pressed && !self.triggers[i] {
                                self.last_input = Some(PadInput::Axis(unsafe { text(SDL_GetGamepadStringForAxis(axis)) }));
                            }
                            if pressed || v < 0.3 {
                                self.triggers[i] = pressed;
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// `[Controls]` values for Eglantine: one list per connected controller, the one used last
    /// first (player 1), then the other players set as disconnected. Empty without any controller.
    fn eglantine_players(&self, controls: &Controls) -> Players {
        // SAFETY: the controllers are open.
        let guids: Vec<String> = self.controllers.iter().map(|&c| unsafe { guid_of(c) }).collect();
        let active = self.controllers.iter().position(|&c| Some(unsafe { SDL_GetGamepadID(c) }) == self.active);
        let mut players: Vec<_> = player_order(&guids, active)
            .into_iter()
            .take(MAX_PLAYERS)
            .enumerate()
            .map(|(player, (i, port))| {
                // SAFETY: the controller is open.
                let binds = unsafe { bindings(self.controllers[i]) };
                player_values(player, &format!("engine:sdl,port:{port},guid:{}", guids[i]), &binds, controls)
            })
            .collect();
        if !players.is_empty() {
            for i in players.len()..MAX_PLAYERS {
                players.push(vec![(format!("player_{i}_connected"), "false".to_string())]);
            }
        }
        players
    }
}

/// Players in order, as (controller index, Eglantine port): `active` first, then connection order.
/// The port counts the controllers of the same model in connection order, whoever plays with them.
fn player_order(guids: &[String], active: Option<usize>) -> Vec<(usize, usize)> {
    let mut ports: HashMap<&str, usize> = HashMap::new();
    let mut order = Vec::new();
    for (i, guid) in guids.iter().enumerate() {
        let port = ports.entry(guid).or_default();
        order.push((i, *port));
        *port += 1;
    }
    if let Some(i) = active.filter(|&i| i < order.len()) {
        order[..=i].rotate_right(1);
    }
    order
}

/// Stick direction with hysteresis so one push = one move.
fn step(prev: i8, v: f32) -> i8 {
    if v > 0.6 {
        1
    } else if v < -0.6 {
        -1
    } else if v.abs() < 0.3 {
        0
    } else {
        prev
    }
}

/// Text owned by SDL, copied. Empty if null.
unsafe fn text(s: *const c_char) -> String {
    if s.is_null() {
        String::new()
    } else {
        CStr::from_ptr(s).to_string_lossy().into_owned()
    }
}

/// Controller id as written by yuzu / Eden / Eglantine: SDL GUID with the name CRC (bytes 2-3) cleared.
unsafe fn guid_of(raw: *mut SDL_Gamepad) -> String {
    let mut data = SDL_GetJoystickGUID(SDL_GetGamepadJoystick(raw)).data;
    data[2] = 0;
    data[3] = 0;
    data.iter().map(|b| format!("{b:02x}")).collect()
}

/// Raw joystick input behind a controller button or axis.
#[derive(Debug, Clone, Copy, PartialEq)]
enum RawInput {
    Button(i32),
    Axis(i32),
    Hat(i32, i32),
}

unsafe fn bindings(raw: *mut SDL_Gamepad) -> Vec<(PadInput, RawInput)> {
    let mut count = 0;
    let list = SDL_GetGamepadBindings(raw, &mut count);
    if list.is_null() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for i in 0..count as usize {
        let b = &**list.add(i);
        let output = match b.output_type {
            SDL_GAMEPAD_BINDTYPE_BUTTON => PadInput::Button(text(SDL_GetGamepadStringForButton(b.output.button))),
            SDL_GAMEPAD_BINDTYPE_AXIS => PadInput::Axis(text(SDL_GetGamepadStringForAxis(b.output.axis.axis))),
            _ => continue,
        };
        let input = match b.input_type {
            SDL_GAMEPAD_BINDTYPE_BUTTON => RawInput::Button(b.input.button),
            SDL_GAMEPAD_BINDTYPE_AXIS => RawInput::Axis(b.input.axis.axis),
            SDL_GAMEPAD_BINDTYPE_HAT => RawInput::Hat(b.input.hat.hat, b.input.hat.hat_mask),
            _ => continue,
        };
        out.push((output, input));
    }
    SDL_free(list.cast());
    out
}

/// One player's `[Controls]` values. `base` = engine, port and guid of the controller.
fn player_values(i: usize, base: &str, binds: &[(PadInput, RawInput)], controls: &Controls) -> Vec<(String, String)> {
    let find = |input: &PadInput| binds.iter().find(|(o, _)| o == input).map(|(_, r)| *r);
    let p = format!("player_{i}_");
    let mut kv = vec![(format!("{p}type"), "0".to_string()), (format!("{p}connected"), "true".to_string())];
    for (key, input) in &controls.map {
        if let Some(param) = find(input).and_then(|r| button_param(base, r)) {
            kv.push((format!("{p}{key}"), format!("\"{param}\"")));
        }
    }
    let axis = |name: &str| match find(&PadInput::Axis(name.into())) {
        Some(RawInput::Axis(a)) => Some(a),
        _ => None,
    };
    for (key, x, y) in [("lstick", "leftx", "lefty"), ("rstick", "rightx", "righty")] {
        let (Some(ax), Some(ay)) = (axis(x), axis(y)) else { continue };
        kv.push((
            format!("{p}{key}"),
            format!("\"{base},axis_x:{ax},axis_y:{ay},deadzone:0.150000,range:0.950000,invert_x:+,invert_y:+,offset_x:0.000000,offset_y:0.000000\""),
        ));
    }
    kv
}

/// Raw joystick input in Eden's param format.
fn button_param(base: &str, input: RawInput) -> Option<String> {
    Some(match input {
        RawInput::Button(b) => format!("{base},button:{b}"),
        RawInput::Axis(a) => format!("{base},axis:{a},threshold:0.500000,invert:+"),
        RawInput::Hat(hat, mask) => {
            let dir = match mask {
                1 => "up",
                2 => "right",
                4 => "down",
                8 => "left",
                _ => return None,
            };
            format!("{base},hat:{hat},direction:{dir}")
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_controller_is_player_one() {
        let guids = ["remote", "xbox", "xbox"].map(String::from);
        assert_eq!(player_order(&guids, None), [(0, 0), (1, 0), (2, 1)]);
        assert_eq!(player_order(&guids, Some(0)), [(0, 0), (1, 0), (2, 1)]);
        assert_eq!(player_order(&guids, Some(2)), [(2, 1), (0, 0), (1, 0)]);
        assert_eq!(player_order(&guids, Some(9)), [(0, 0), (1, 0), (2, 1)]);
        assert!(player_order(&[], None).is_empty());
    }

    #[test]
    fn xbox_player() {
        let b = |s: &str| PadInput::Button(s.into());
        let a = |s: &str| PadInput::Axis(s.into());
        // Xbox pad through XInput, as reported by SDL3.
        let binds = [
            (b("b"), RawInput::Button(1)),
            (b("dpup"), RawInput::Hat(0, 1)),
            (a("lefttrigger"), RawInput::Axis(2)),
            (a("rightx"), RawInput::Axis(3)),
            (a("righty"), RawInput::Axis(4)),
        ];
        let kv = player_values(1, "engine:sdl,port:0,guid:x", &binds, &Controls::default());
        let get = |k: &str| kv.iter().find(|(key, _)| key == k).map(|(_, v)| v.as_str());
        assert_eq!(get("player_1_connected"), Some("true"));
        assert_eq!(get("player_1_button_a"), Some("\"engine:sdl,port:0,guid:x,button:1\""));
        assert_eq!(get("player_1_button_dup"), Some("\"engine:sdl,port:0,guid:x,hat:0,direction:up\""));
        assert_eq!(get("player_1_button_zl"), Some("\"engine:sdl,port:0,guid:x,axis:2,threshold:0.500000,invert:+\""));
        assert!(get("player_1_rstick").unwrap().contains("axis_x:3,axis_y:4"));
        assert_eq!(get("player_1_lstick"), None);
    }

    /// Needs a connected controller: `cargo test connected_controller -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn connected_controller() {
        let mut w = Worker::new(false);
        assert!(w.ready);
        for _ in 0..200 {
            w.poll();
            std::thread::sleep(Duration::from_millis(10));
        }
        println!("{:?}", w.names());
        let players = w.eglantine_players(&Controls::default());
        for (k, v) in players.iter().flatten() {
            println!("{k}={v}");
        }
        assert_eq!(players.len(), MAX_PLAYERS);
        assert!(players[0].iter().any(|(k, _)| k == "player_0_button_a"));
        assert_eq!(players[MAX_PLAYERS - 1], vec![("player_7_connected".to_string(), "false".to_string())]);
    }
}
