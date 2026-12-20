use std::collections::BTreeSet;

use tracing::debug;

use crate::{
    input::InputEvent,
    qemu::{self, GuestCommand},
};

// evdev pointer button codes.
const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;
const BTN_SIDE: u32 = 0x113;
const BTN_EXTRA: u32 = 0x114;

// QEMU's InputButton values.
const BUTTON_LEFT: u32 = 0;
const BUTTON_MIDDLE: u32 = 1;
const BUTTON_RIGHT: u32 = 2;
const BUTTON_WHEEL_UP: u32 = 3;
const BUTTON_WHEEL_DOWN: u32 = 4;
const BUTTON_SIDE: u32 = 5;
const BUTTON_EXTRA: u32 = 6;
const BUTTON_WHEEL_LEFT: u32 = 7;
const BUTTON_WHEEL_RIGHT: u32 = 8;

/// libinput reports one wheel notch as 15 degrees of scroll.
const SCROLL_NOTCH: f64 = 15.0;

fn qemu_button(evdev_button: u32) -> Option<u32> {
    match evdev_button {
        BTN_LEFT => Some(BUTTON_LEFT),
        BTN_RIGHT => Some(BUTTON_RIGHT),
        BTN_MIDDLE => Some(BUTTON_MIDDLE),
        BTN_SIDE => Some(BUTTON_SIDE),
        BTN_EXTRA => Some(BUTTON_EXTRA),
        _ => None,
    }
}

/// Turns host input events into commands for the foreground guest.
pub struct Router {
    absolute: bool,
    guest_width: u32,
    guest_height: u32,
    x: f64,
    y: f64,
    remainder_x: f64,
    remainder_y: f64,
    scroll_x: f64,
    scroll_y: f64,
    held_keys: BTreeSet<u32>,
    held_buttons: BTreeSet<u32>,
}

impl Router {
    pub fn new() -> Self {
        Self {
            absolute: false,
            guest_width: 0,
            guest_height: 0,
            x: 0.0,
            y: 0.0,
            remainder_x: 0.0,
            remainder_y: 0.0,
            scroll_x: 0.0,
            scroll_y: 0.0,
            held_keys: BTreeSet::new(),
            held_buttons: BTreeSet::new(),
        }
    }

    pub fn set_absolute(&mut self, absolute: bool) {
        self.absolute = absolute;
    }

    /// Tracks the guest's resolution, centring the pointer when it changes.
    pub fn set_guest_size(&mut self, width: u32, height: u32) {
        if (width, height) != (self.guest_width, self.guest_height) {
            self.guest_width = width;
            self.guest_height = height;
            self.x = f64::from(width) / 2.0;
            self.y = f64::from(height) / 2.0;
        }
    }

    pub fn route(&mut self, event: &InputEvent) -> Vec<GuestCommand> {
        match *event {
            InputEvent::Key { code, pressed } => self.key(code, pressed).into_iter().collect(),
            InputEvent::PointerMotion { dx, dy } => vec![self.motion(dx, dy)],
            InputEvent::PointerButton { code, pressed } => qemu_button(code)
                .and_then(|button| self.button(button, pressed))
                .into_iter()
                .collect(),
            InputEvent::Scroll {
                horizontal,
                vertical,
            } => self.scroll(horizontal, vertical),
            InputEvent::DeviceAdded { .. } | InputEvent::DeviceRemoved { .. } => Vec::new(),
        }
    }

    /// Releases every key and button the guest has seen pressed, for when
    /// input is taken away from it.
    pub fn release_all(&mut self) -> Vec<GuestCommand> {
        let keys = std::mem::take(&mut self.held_keys)
            .into_iter()
            .map(GuestCommand::KeyRelease);
        let buttons = std::mem::take(&mut self.held_buttons)
            .into_iter()
            .map(GuestCommand::ButtonRelease);
        keys.chain(buttons).collect()
    }

    /// A release is only forwarded when the guest saw the press, so keys that
    /// were pressed while input went elsewhere don't reach it half-way.
    fn key(&mut self, code: u32, pressed: bool) -> Option<GuestCommand> {
        let Some(qnum) = qemu::qnum(code) else {
            debug!(code, "key has no QEMU equivalent");
            return None;
        };
        if pressed {
            self.held_keys.insert(qnum);
            Some(GuestCommand::KeyPress(qnum))
        } else {
            self.held_keys
                .remove(&qnum)
                .then_some(GuestCommand::KeyRelease(qnum))
        }
    }

    fn button(&mut self, button: u32, pressed: bool) -> Option<GuestCommand> {
        if pressed {
            self.held_buttons.insert(button);
            Some(GuestCommand::ButtonPress(button))
        } else {
            self.held_buttons
                .remove(&button)
                .then_some(GuestCommand::ButtonRelease(button))
        }
    }

    fn motion(&mut self, dx: f64, dy: f64) -> GuestCommand {
        if self.absolute {
            let max_x = f64::from(self.guest_width.saturating_sub(1));
            let max_y = f64::from(self.guest_height.saturating_sub(1));
            self.x = (self.x + dx).clamp(0.0, max_x);
            self.y = (self.y + dy).clamp(0.0, max_y);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            return GuestCommand::Position {
                x: self.x as u32,
                y: self.y as u32,
            };
        }

        let (dx, remainder_x) = whole_and_remainder(self.remainder_x + dx);
        let (dy, remainder_y) = whole_and_remainder(self.remainder_y + dy);
        self.remainder_x = remainder_x;
        self.remainder_y = remainder_y;
        GuestCommand::Motion { dx, dy }
    }

    fn scroll(&mut self, horizontal: f64, vertical: f64) -> Vec<GuestCommand> {
        let (down, scroll_y) = notches(self.scroll_y + vertical);
        let (right, scroll_x) = notches(self.scroll_x + horizontal);
        self.scroll_y = scroll_y;
        self.scroll_x = scroll_x;

        let vertical = wheel_clicks(down, BUTTON_WHEEL_DOWN, BUTTON_WHEEL_UP);
        let horizontal = wheel_clicks(right, BUTTON_WHEEL_RIGHT, BUTTON_WHEEL_LEFT);
        vertical.chain(horizontal).collect()
    }
}

#[allow(clippy::cast_possible_truncation)]
fn whole_and_remainder(value: f64) -> (i32, f64) {
    let whole = value.trunc();
    (whole as i32, value - whole)
}

#[allow(clippy::cast_possible_truncation)]
fn notches(value: f64) -> (i32, f64) {
    let whole = (value / SCROLL_NOTCH).trunc();
    (whole as i32, value - whole * SCROLL_NOTCH)
}

/// A press and release of `positive` or `negative` for each notch.
fn wheel_clicks(notches: i32, positive: u32, negative: u32) -> impl Iterator<Item = GuestCommand> {
    let button = if notches > 0 { positive } else { negative };
    (0..notches.unsigned_abs()).flat_map(move |_| {
        [
            GuestCommand::ButtonPress(button),
            GuestCommand::ButtonRelease(button),
        ]
    })
}
