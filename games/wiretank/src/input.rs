//! Turns the bytes a terminal sends into held keys.
//!
//! A plain terminal only says that a key was typed, so holding a key down stutters.
//! Terminals with the kitty keyboard protocol (foot, kitty, ghostty, alacritty) also
//! report releases, which is what a tank needs. Both are read here.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key {
    Forward,
    Back,
    Left,
    Right,
    Fire,
    Pause,
    Restart,
    Quit,
}

#[derive(Default)]
pub struct Input {
    /// When each of the first five keys stops counting as held, in seconds.
    held: [f32; 5],
    /// The terminal has shown that it reports releases.
    pub reports_releases: bool,
    /// Pause, restart and quit presses, for the caller to take.
    pub pressed: Vec<Key>,
}

const PRESS: u32 = 1;
const RELEASE: u32 = 3;
/// How long a key counts as held when the terminal can't say when it was let go.
const TAP: f32 = 0.18;

impl Input {
    pub fn held(&self, key: Key, now: f32) -> bool {
        self.held[key as usize] > now
    }

    pub fn release_all(&mut self) {
        self.held = [0.0; 5];
    }

    fn apply(&mut self, key: Key, event: u32, now: f32) {
        if (key as usize) < self.held.len() {
            self.held[key as usize] = match event {
                RELEASE => 0.0,
                _ if self.reports_releases => f32::INFINITY,
                _ => now + TAP,
            };
        } else if event == PRESS {
            self.pressed.push(key);
        }
    }

    pub fn feed(&mut self, bytes: &[u8], now: f32) {
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == 0x1b && bytes.get(i + 1) == Some(&b'[') {
                // ESC [ parameters final
                let Some(length) = bytes[i + 2..].iter().position(|b| (0x40..=0x7e).contains(b)) else {
                    return;
                };
                let (parameters, last) = (&bytes[i + 2..i + 2 + length], bytes[i + 2 + length]);
                i += length + 3;
                if parameters.first() == Some(&b'?') {
                    // The answer to our question about the protocol.
                    self.reports_releases |= last == b'u';
                    continue;
                }
                // code ; modifiers : event
                let mut fields = parameters.split(|&b| b == b';');
                let number = |field: &[u8]| field.iter().take_while(|b| b.is_ascii_digit()).fold(0u32, |n, b| n * 10 + (b - b'0') as u32);
                let code = number(fields.next().unwrap_or(&[]));
                let mut second = fields.next().unwrap_or(&[]).split(|&b| b == b':');
                let modifiers = number(second.next().unwrap_or(&[])).max(1) - 1;
                let event = second.next().map_or(PRESS, number);
                self.reports_releases |= event == RELEASE;
                let key = match (last, code) {
                    (b'A', _) => Some(Key::Forward),
                    (b'B', _) => Some(Key::Back),
                    (b'C', _) => Some(Key::Right),
                    (b'D', _) => Some(Key::Left),
                    (b'u', 99) if modifiers & 4 != 0 => Some(Key::Quit), // Ctrl-C
                    (b'u', code) => u8::try_from(code).ok().and_then(letter),
                    _ => None,
                };
                if let Some(key) = key {
                    self.apply(key, event, now);
                }
            } else {
                if let Some(key) = letter(bytes[i]) {
                    self.apply(key, PRESS, now);
                }
                i += 1;
            }
        }
    }
}

fn letter(byte: u8) -> Option<Key> {
    Some(match byte.to_ascii_lowercase() {
        b'w' | b'k' => Key::Forward,
        b's' | b'j' => Key::Back,
        b'a' | b'h' => Key::Left,
        b'd' | b'l' => Key::Right,
        b' ' => Key::Fire,
        b'p' => Key::Pause,
        b'r' => Key::Restart,
        b'q' | 3 => Key::Quit,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_keys_are_short_taps() {
        let mut input = Input::default();
        input.feed(b"w\x1b[C", 1.0);
        assert!(input.held(Key::Forward, 1.1) && input.held(Key::Right, 1.1));
        assert!(!input.held(Key::Forward, 1.3));
        input.feed(b"q", 1.0);
        assert_eq!(input.pressed, [Key::Quit]);
    }

    #[test]
    fn reported_keys_stay_held_until_released() {
        let mut input = Input::default();
        input.feed(b"\x1b[?11u", 0.0);
        assert!(input.reports_releases);
        input.feed(b"\x1b[119u\x1b[32;1:1u\x1b[D", 0.0);
        assert!(input.held(Key::Forward, 99.0) && input.held(Key::Fire, 99.0) && input.held(Key::Left, 99.0));
        input.feed(b"\x1b[119;1:2u", 1.0); // a repeat
        assert!(input.held(Key::Forward, 99.0));
        input.feed(b"\x1b[119;1:3u\x1b[1;1:3D", 2.0);
        assert!(!input.held(Key::Forward, 2.0) && !input.held(Key::Left, 2.0));
        assert!(input.held(Key::Fire, 99.0));
    }

    #[test]
    fn actions_fire_once_per_press() {
        let mut input = Input::default();
        input.feed(b"\x1b[112u\x1b[112;1:2u\x1b[112;1:3u\x1b[99;5u", 0.0);
        assert_eq!(input.pressed, [Key::Pause, Key::Quit]);
    }
}
