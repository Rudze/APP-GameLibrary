//! Controllers through SDL2, the same library Eglantine uses: navigation, button capture for
//! remapping, and the exact controller ids / bindings Eglantine expects in its config.

use crate::model::{Controls, PadInput};
use sdl2::controller::{Axis, Button, GameController};
use sdl2::event::Event;
use sdl2::sys;
use std::collections::HashMap;
use std::ffi::CString;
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
}

struct Sdl {
    _ctx: sdl2::Sdl,
    gc: sdl2::GameControllerSubsystem,
    pump: sdl2::EventPump,
}

/// Players' `[Controls]` values for Eglantine.
pub type Players = Vec<Vec<(String, String)>>;
type Request = (Controls, mpsc::Sender<Players>);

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
}

impl Pad {
    pub fn new() -> Self {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (tx, rx) = mpsc::channel::<Request>();
        let state = shared.clone();
        std::thread::spawn(move || {
            let mut w = Worker::new();
            if w.sdl.is_none() {
                return;
            }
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
                std::thread::sleep(Duration::from_millis(8));
            }
        });
        Self { shared, requests: tx }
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
    sdl: Option<Sdl>,
    controllers: Vec<GameController>,
    stick: (i8, i8),
    triggers: [bool; 2],
    /// Last button / trigger pressed, for remapping.
    pub last_input: Option<PadInput>,
}

impl Worker {
    fn new() -> Self {
        // The window belongs to winit, not SDL: keep receiving events.
        sdl2::hint::set("SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "1");
        // GameController.framework needs the main thread; IOKit / HIDAPI see the same pads.
        sdl2::hint::set("SDL_JOYSTICK_MFI", "0");
        let sdl = sdl2::init().ok().and_then(|ctx| {
            let gc = ctx.game_controller().ok()?;
            let pump = ctx.event_pump().ok()?;
            Some(Sdl { _ctx: ctx, gc, pump })
        });
        Self { sdl, controllers: Vec::new(), stick: (0, 0), triggers: [false; 2], last_input: None }
    }

    fn names(&self) -> Vec<String> {
        self.controllers.iter().map(|c| c.name()).collect()
    }

    fn poll(&mut self) -> Vec<Nav> {
        let mut out = Vec::new();
        let Some(sdl) = self.sdl.as_mut() else { return out };
        let events: Vec<Event> = sdl.pump.poll_iter().collect();
        for ev in events {
            match ev {
                Event::ControllerDeviceAdded { which, .. } => {
                    if let Ok(c) = sdl.gc.open(which) {
                        if !self.controllers.iter().any(|x| x.instance_id() == c.instance_id()) {
                            self.controllers.push(c);
                        }
                    }
                }
                Event::ControllerDeviceRemoved { which, .. } => self.controllers.retain(|c| c.instance_id() != which),
                Event::ControllerButtonDown { button, .. } => {
                    self.last_input = Some(PadInput::Button(button.string()));
                    let n = match button {
                        Button::DPadUp => Nav::Up,
                        Button::DPadDown => Nav::Down,
                        Button::DPadLeft => Nav::Left,
                        Button::DPadRight => Nav::Right,
                        Button::A => Nav::Accept,
                        Button::B => Nav::Back,
                        Button::X | Button::Y => Nav::Details,
                        Button::Start => Nav::Menu,
                        Button::Back => Nav::Power,
                        _ => continue,
                    };
                    out.push(n);
                }
                Event::ControllerAxisMotion { axis, value, .. } => {
                    let v = value as f32 / 32767.0;
                    match axis {
                        Axis::LeftX => {
                            let s = step(self.stick.0, v);
                            if s != self.stick.0 && s != 0 {
                                out.push(if s > 0 { Nav::Right } else { Nav::Left });
                            }
                            self.stick.0 = s;
                        }
                        Axis::LeftY => {
                            // SDL: positive Y = down.
                            let s = step(self.stick.1, v);
                            if s != self.stick.1 && s != 0 {
                                out.push(if s > 0 { Nav::Down } else { Nav::Up });
                            }
                            self.stick.1 = s;
                        }
                        Axis::TriggerLeft | Axis::TriggerRight => {
                            let i = (axis == Axis::TriggerRight) as usize;
                            let pressed = v > 0.6;
                            if pressed && !self.triggers[i] {
                                self.last_input = Some(PadInput::Axis(axis.string()));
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

    /// `[Controls]` values for Eglantine, one list per connected controller (player 1, 2…).
    fn eglantine_players(&self, controls: &Controls) -> Players {
        let mut ports: HashMap<String, usize> = HashMap::new();
        let mut players = Vec::new();
        for (i, c) in self.controllers.iter().enumerate().take(8) {
            // SAFETY: the controller is open (owned by `self.controllers`), SDL returns its handle.
            let raw = unsafe { sys::SDL_GameControllerFromInstanceID(c.instance_id() as i32) };
            if raw.is_null() {
                continue;
            }
            let guid = unsafe { guid_of(raw) };
            let port = *ports.entry(guid.clone()).and_modify(|p| *p += 1).or_insert(0);
            let base = format!("engine:sdl,port:{port},guid:{guid}");
            let p = format!("player_{i}_");
            let mut kv = vec![(format!("{p}type"), "0".to_string()), (format!("{p}connected"), "true".to_string())];
            for (key, input) in &controls.map {
                if let Some(param) = unsafe { bind_param(raw, &base, input) } {
                    kv.push((format!("{p}{key}"), format!("\"{param}\"")));
                }
            }
            for (key, x, y) in [("lstick", "leftx", "lefty"), ("rstick", "rightx", "righty")] {
                let (Some(ax), Some(ay)) = (unsafe { axis_index(raw, x) }, unsafe { axis_index(raw, y) }) else { continue };
                kv.push((
                    format!("{p}{key}"),
                    format!("\"{base},axis_x:{ax},axis_y:{ay},deadzone:0.150000,range:0.950000,invert_x:+,invert_y:+,offset_x:0.000000,offset_y:0.000000\""),
                ));
            }
            players.push(kv);
        }
        players
    }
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

/// Controller id as written by yuzu / Eden / Eglantine: SDL GUID with the name CRC (bytes 2-3) cleared.
unsafe fn guid_of(raw: *mut sys::SDL_GameController) -> String {
    let joy = sys::SDL_GameControllerGetJoystick(raw);
    let mut data = sys::SDL_JoystickGetGUID(joy).data;
    data[2] = 0;
    data[3] = 0;
    data.iter().map(|b| format!("{b:02x}")).collect()
}

unsafe fn axis_index(raw: *mut sys::SDL_GameController, name: &str) -> Option<i32> {
    let c = CString::new(name).ok()?;
    let axis = sys::SDL_GameControllerGetAxisFromString(c.as_ptr());
    if (axis as i32) < 0 {
        return None;
    }
    let bind = sys::SDL_GameControllerGetBindForAxis(raw, axis);
    (bind.bindType == sys::SDL_GameControllerBindType::SDL_CONTROLLER_BINDTYPE_AXIS).then(|| bind.value.axis)
}

/// Raw SDL joystick binding of a controller input, in Eden's param format.
unsafe fn bind_param(raw: *mut sys::SDL_GameController, base: &str, input: &PadInput) -> Option<String> {
    use sys::SDL_GameControllerBindType as T;
    let bind = match input {
        PadInput::Button(n) => {
            let c = CString::new(n.as_str()).ok()?;
            let b = sys::SDL_GameControllerGetButtonFromString(c.as_ptr());
            if (b as i32) < 0 {
                return None;
            }
            sys::SDL_GameControllerGetBindForButton(raw, b)
        }
        PadInput::Axis(n) => {
            let c = CString::new(n.as_str()).ok()?;
            let a = sys::SDL_GameControllerGetAxisFromString(c.as_ptr());
            if (a as i32) < 0 {
                return None;
            }
            sys::SDL_GameControllerGetBindForAxis(raw, a)
        }
    };
    match bind.bindType {
        T::SDL_CONTROLLER_BINDTYPE_BUTTON => Some(format!("{base},button:{}", bind.value.button)),
        T::SDL_CONTROLLER_BINDTYPE_AXIS => Some(format!("{base},axis:{},threshold:0.500000,invert:+", bind.value.axis)),
        T::SDL_CONTROLLER_BINDTYPE_HAT => {
            let dir = match bind.value.hat.hat_mask {
                1 => "up",
                2 => "right",
                4 => "down",
                8 => "left",
                _ => return None,
            };
            Some(format!("{base},hat:{},direction:{dir}", bind.value.hat.hat))
        }
        T::SDL_CONTROLLER_BINDTYPE_NONE => None,
    }
}
