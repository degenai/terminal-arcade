//! A game controller, read straight from Linux's input devices with no library.
//!
//! A thread looks through the list of input devices for one that has a gamepad's buttons,
//! opens it, and keeps a note of where its stick is and which buttons are down. If the
//! controller is unplugged it goes back to looking, so one can be plugged in at any time.

use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Linux's numbers for a gamepad's buttons: on a PlayStation pad these are cross, circle,
/// triangle, square, the two top shoulder buttons, and Options.
pub mod button {
    pub const SOUTH: u16 = 0x130;
    pub const EAST: u16 = 0x131;
    pub const NORTH: u16 = 0x133;
    pub const WEST: u16 = 0x134;
    pub const LEFT_SHOULDER: u16 = 0x136;
    pub const RIGHT_SHOULDER: u16 = 0x137;
    pub const START: u16 = 0x13b;
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Pad {
    pub connected: bool,
    /// The stick or the direction buttons, whichever is pushed: right and down are positive.
    pub x: f32,
    pub y: f32,
    /// The buttons that are down.
    pub held: Vec<u16>,
    /// The buttons that went down since this list was last emptied.
    pub pressed: Vec<u16>,
    stick: [f32; 2],
    hat: [f32; 2],
    /// Whether the stick has been seen to report numbers outside 0..255, as some pads do.
    wide: bool,
}

impl Pad {
    /// Takes in one report from the device: a kind (1 a button, 3 a stick or direction
    /// button), which one, and its value.
    pub fn report(&mut self, kind: u16, code: u16, value: i32) {
        match (kind, code) {
            (1, _) if value == 1 => {
                if !self.held.contains(&code) {
                    self.held.push(code);
                    self.pressed.push(code);
                }
            }
            (1, _) if value == 0 => self.held.retain(|held| *held != code),
            (3, 0 | 1) => {
                // Some pads count a stick from 0 to 255, others from -32768 to 32767.
                self.wide |= !(0..=255).contains(&value);
                let place = if self.wide { value as f32 / 32768.0 } else { (value as f32 - 127.5) / 127.5 };
                // A stick never rests quite in the middle.
                self.stick[code as usize] = if place.abs() < 0.3 { 0.0 } else { place.clamp(-1.0, 1.0) };
            }
            (3, 16 | 17) => self.hat[code as usize - 16] = value.signum() as f32,
            _ => {}
        }
        for axis in 0..2 {
            let pushed = if self.hat[axis] != 0.0 { self.hat[axis] } else { self.stick[axis] };
            *[&mut self.x, &mut self.y][axis] = pushed;
        }
    }
}

/// The event devices in Linux's list of input devices that have a gamepad's main button.
/// The list is the text of /proc/bus/input/devices.
pub fn gamepads(list: &str) -> Vec<String> {
    let mut found = Vec::new();
    for device in list.split("\n\n") {
        let line = |start: &str| device.lines().find_map(|line| line.strip_prefix(start));
        // The buttons a device has are given as bits, in words of sixteen hex digits, the last
        // word holding buttons 0 to 63. A gamepad's main button is number 0x130.
        let has_pad_button = line("B: KEY=").is_some_and(|keys| {
            let words: Vec<&str> = keys.split_whitespace().rev().collect();
            words.get(0x130 / 64).and_then(|word| u64::from_str_radix(word, 16).ok()).is_some_and(|word| word >> (0x130 % 64) & 1 == 1)
        });
        let event = line("H: Handlers=").and_then(|handlers| handlers.split_whitespace().find(|h| h.starts_with("event")));
        if let (true, Some(event)) = (has_pad_button, event) {
            found.push(format!("/dev/input/{event}"));
        }
    }
    found
}

/// Starts watching for a controller. The pad it gives back is kept up to date.
pub fn watch() -> Arc<Mutex<Pad>> {
    let pad = Arc::new(Mutex::new(Pad::default()));
    let theirs = Arc::clone(&pad);
    std::thread::spawn(move || {
        loop {
            let list = std::fs::read_to_string("/proc/bus/input/devices").unwrap_or_default();
            let device = gamepads(&list).into_iter().find_map(|path| std::fs::File::open(path).ok());
            if let Some(mut device) = device {
                *theirs.lock().unwrap() = Pad { connected: true, ..Pad::default() };
                // Each report is 24 bytes: a time (16), a kind (2), a code (2) and a value (4).
                let mut report = [0u8; 24];
                while device.read_exact(&mut report).is_ok() {
                    let kind = u16::from_le_bytes([report[16], report[17]]);
                    let code = u16::from_le_bytes([report[18], report[19]]);
                    let value = i32::from_le_bytes([report[20], report[21], report[22], report[23]]);
                    theirs.lock().unwrap().report(kind, code, value);
                }
                *theirs.lock().unwrap() = Pad::default();
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
    pad
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gamepad_is_told_from_a_keyboard() {
        let list = "I: Bus=0003 Vendor=1532\nN: Name=\"A Keyboard\"\nH: Handlers=sysrq kbd leds event3 \nB: EV=120013\nB: KEY=1000000000007 ff9f207ac14057ff febeffdfffefffff fffffffffffffffe\n\n\
I: Bus=0003 Vendor=054c\nN: Name=\"A Wireless Controller\"\nH: Handlers=event21 js0 \nB: EV=20000b\nB: KEY=7fdb000000000000 0 0 0 0\nB: ABS=3003f\n\n\
I: Bus=0003 Vendor=054c\nN: Name=\"A Wireless Controller Motion Sensors\"\nH: Handlers=event22 \nB: EV=19\nB: ABS=3f\n";
        assert_eq!(gamepads(list), ["/dev/input/event21"]);
        assert!(gamepads("").is_empty());
    }

    #[test]
    fn sticks_buttons_and_direction_buttons_are_read() {
        let mut pad = Pad::default();
        pad.report(3, 0, 255);
        pad.report(3, 1, 128);
        assert_eq!((pad.x, pad.y), (1.0, 0.0));
        // The direction buttons win over the stick.
        pad.report(3, 16, -1);
        assert_eq!(pad.x, -1.0);
        pad.report(3, 16, 0);
        pad.report(1, button::WEST, 1);
        pad.report(1, button::WEST, 1);
        assert_eq!((pad.pressed.clone(), pad.held.clone()), (vec![button::WEST], vec![button::WEST]));
        pad.report(1, button::WEST, 0);
        assert!(pad.held.is_empty());
        // A pad that counts the other way is understood once it shows itself.
        pad.report(3, 0, -32768);
        assert_eq!(pad.x, -1.0);
        pad.report(3, 0, 2000);
        assert_eq!(pad.x, 0.0);
    }
}
