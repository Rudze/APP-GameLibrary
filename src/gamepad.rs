//! Controller input (Xbox / PlayStation / Switch pads) mapped to UI navigation.

use gilrs::{Axis, Button, EventType, Gilrs};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nav {
    Up,
    Down,
    Left,
    Right,
    Accept,
    Back,
    Details,
    Favorite,
    PrevTab,
    NextTab,
    Menu,
}

pub struct Pad {
    gilrs: Option<Gilrs>,
    stick: (i8, i8),
}

impl Pad {
    pub fn new() -> Self {
        Self { gilrs: Gilrs::new().ok(), stick: (0, 0) }
    }

    pub fn available(&self) -> bool {
        self.gilrs.as_ref().map(|g| g.gamepads().next().is_some()).unwrap_or(false)
    }

    pub fn poll(&mut self) -> Vec<Nav> {
        let mut out = Vec::new();
        let Some(g) = self.gilrs.as_mut() else { return out };
        while let Some(ev) = g.next_event() {
            match ev.event {
                EventType::ButtonPressed(b, _) => {
                    let n = match b {
                        Button::DPadUp => Nav::Up,
                        Button::DPadDown => Nav::Down,
                        Button::DPadLeft => Nav::Left,
                        Button::DPadRight => Nav::Right,
                        Button::South => Nav::Accept,
                        Button::East => Nav::Back,
                        Button::West => Nav::Details,
                        Button::North => Nav::Favorite,
                        Button::LeftTrigger | Button::LeftTrigger2 => Nav::PrevTab,
                        Button::RightTrigger | Button::RightTrigger2 => Nav::NextTab,
                        Button::Start | Button::Mode => Nav::Menu,
                        _ => continue,
                    };
                    out.push(n);
                }
                EventType::AxisChanged(Axis::LeftStickX, v, _) => {
                    let s = step(self.stick.0, v);
                    if s != self.stick.0 && s != 0 {
                        out.push(if s > 0 { Nav::Right } else { Nav::Left });
                    }
                    self.stick.0 = s;
                }
                EventType::AxisChanged(Axis::LeftStickY, v, _) => {
                    let s = step(self.stick.1, v);
                    if s != self.stick.1 && s != 0 {
                        out.push(if s > 0 { Nav::Up } else { Nav::Down });
                    }
                    self.stick.1 = s;
                }
                _ => {}
            }
        }
        out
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
