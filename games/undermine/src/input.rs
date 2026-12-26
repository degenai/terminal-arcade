//! Turns the bytes a terminal sends into held keys, presses, and the terminal's answers.
//!
//! A plain terminal only says that a key was typed, so holding a key down stutters.
//! Terminals with the kitty keyboard protocol (foot, kitty, ghostty, alacritty) also
//! report releases, which is what flying needs. Both are read here.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Faster,
    Slower,
    Fire,
    // The rest are presses, not holds.
    Camera,
    Pause,
    Invert,
    Again,
    Quit,
}

const HOLDS: usize = 7;
const PRESS: u32 = 1;
const RELEASE: u32 = 3;
/// How long a key counts as held when the terminal can't say when it was let go.
const TAP: f32 = 0.18;

#[derive(Default)]
pub struct Input {
    /// When each holdable key stops counting as held, in seconds.
    held: [f32; HOLDS],
    /// The terminal has shown that it reports releases.
    pub reports_releases: bool,
    pub pressed: Vec<Key>,
    /// The terminal's answers to questions (the body of each OSC reply).
    pub answers: Vec<Vec<u8>>,
    /// The start of a sequence whose end has not arrived yet.
    partial: Vec<u8>,
}

impl Input {
    pub fn held(&self, key: Key, now: f32) -> bool {
        self.held[key as usize] > now
    }

    /// 1 when `plus` is held, -1 when `minus` is, 0 for both or neither.
    pub fn axis(&self, plus: Key, minus: Key, now: f32) -> f32 {
        self.held(plus, now) as i8 as f32 - self.held(minus, now) as i8 as f32
    }

    pub fn release_all(&mut self) {
        self.held = [0.0; HOLDS];
    }

    fn apply(&mut self, key: Key, event: u32, now: f32) {
        if (key as usize) < HOLDS {
            self.held[key as usize] = match event {
                RELEASE => 0.0,
                _ if self.reports_releases => f32::INFINITY,
                _ => now + TAP,
            };
        } else if event == PRESS {
            self.pressed.push(key);
        }
    }

    pub fn feed(&mut self, new: &[u8], now: f32) {
        let mut bytes = std::mem::take(&mut self.partial);
        bytes.extend_from_slice(new);
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] != 0x1b {
                if let Some(key) = letter(bytes[i]) {
                    self.apply(key, PRESS, now);
                }
                i += 1;
                continue;
            }
            let rest = &bytes[i..];
            let length = match rest.get(1) {
                // ESC [ parameters final
                Some(b'[') => rest[2..].iter().position(|b| (0x40..=0x7e).contains(b)).map(|n| n + 3),
                // ESC ] body, ended by BEL or by ESC \
                Some(b']') => rest[2..].iter().position(|&b| b == 0x07).map(|n| n + 3).or_else(|| {
                    rest[2..].windows(2).position(|w| w == [0x1b, b'\\']).map(|n| n + 4)
                }),
                Some(_) => Some(1),
                None => None,
            };
            let Some(length) = length else {
                // The rest of this sequence comes with the next read.
                if rest.len() < 512 && !new.is_empty() {
                    self.partial = rest.to_vec();
                }
                return;
            };
            let sequence = &rest[..length];
            i += length;
            match sequence.get(1) {
                Some(b'[') => self.control(&sequence[2..length - 1], sequence[length - 1], now),
                Some(b']') => {
                    let end = if sequence[length - 1] == 0x07 { length - 1 } else { length - 2 };
                    self.answers.push(sequence[2..end].to_vec());
                }
                _ => {}
            }
        }
    }

    /// A control sequence: `code ; modifiers : event`, then a final byte.
    fn control(&mut self, parameters: &[u8], last: u8, now: f32) {
        if parameters.first() == Some(&b'?') {
            // The answer to our question about the keyboard protocol.
            self.reports_releases |= last == b'u';
            return;
        }
        let number = |field: &[u8]| field.iter().take_while(|b| b.is_ascii_digit()).fold(0u32, |n, b| n.wrapping_mul(10) + (b - b'0') as u32);
        let mut fields = parameters.split(|&b| b == b';');
        let code = number(fields.next().unwrap_or(&[]));
        let mut second = fields.next().unwrap_or(&[]).split(|&b| b == b':');
        let modifiers = number(second.next().unwrap_or(&[])).max(1) - 1;
        let event = second.next().map_or(PRESS, number);
        self.reports_releases |= event == RELEASE;
        let key = match (last, code) {
            (b'A', _) => Some(Key::Up),
            (b'B', _) => Some(Key::Down),
            (b'C', _) => Some(Key::Right),
            (b'D', _) => Some(Key::Left),
            (b'u', 99) if modifiers & 4 != 0 => Some(Key::Quit), // Ctrl-C
            (b'u', code) => u8::try_from(code).ok().and_then(letter),
            _ => None,
        };
        if let Some(key) = key {
            self.apply(key, event, now);
        }
    }
}

fn letter(byte: u8) -> Option<Key> {
    Some(match byte.to_ascii_lowercase() {
        b'w' | b'k' => Key::Up,
        b's' | b'j' => Key::Down,
        b'a' | b'h' => Key::Left,
        b'd' | b'l' => Key::Right,
        b'r' => Key::Faster,
        b'f' => Key::Slower,
        b' ' => Key::Fire,
        b'v' => Key::Camera,
        b'p' => Key::Pause,
        b'i' => Key::Invert,
        b'\r' | b'\n' => Key::Again,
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
        assert!(input.held(Key::Up, 1.1) && input.held(Key::Right, 1.1));
        assert!(!input.held(Key::Up, 1.3));
        assert_eq!(input.axis(Key::Right, Key::Left, 1.1), 1.0);
        input.feed(b"qv\n", 1.0);
        assert_eq!(input.pressed, [Key::Quit, Key::Camera, Key::Again]);
    }

    #[test]
    fn reported_keys_stay_held_until_released() {
        let mut input = Input::default();
        input.feed(b"\x1b[?11u", 0.0);
        assert!(input.reports_releases);
        input.feed(b"\x1b[119u\x1b[32;1:1u\x1b[D", 0.0);
        assert!(input.held(Key::Up, 99.0) && input.held(Key::Fire, 99.0) && input.held(Key::Left, 99.0));
        input.feed(b"\x1b[119;1:2u", 1.0);
        assert!(input.held(Key::Up, 99.0));
        input.feed(b"\x1b[119;1:3u\x1b[1;1:3D", 2.0);
        assert!(!input.held(Key::Up, 2.0) && !input.held(Key::Left, 2.0));
        input.feed(b"\x1b[112u\x1b[112;1:2u\x1b[112;1:3u\x1b[99;5u\x1b[13u", 0.0);
        assert_eq!(input.pressed, [Key::Pause, Key::Quit, Key::Again]);
    }

    #[test]
    fn answers_are_collected_even_when_split_across_reads() {
        let mut input = Input::default();
        input.feed(b"\x1b]11;rgb:1a1a/1b1b/2626\x07a\x1b]4;1;rgb:ff", 0.0);
        assert_eq!(input.answers, [b"11;rgb:1a1a/1b1b/2626".to_vec()]);
        assert!(input.held(Key::Left, 0.1));
        input.feed(b"ff/0000/0000\x1b\\\x1b[11", 0.0);
        assert_eq!(input.answers[1], b"4;1;rgb:ffff/0000/0000".to_vec());
        input.feed(b"9u", 0.0);
        assert!(input.held(Key::Up, 0.1));
        // Nothing arrived to finish a sequence: it is dropped, not kept for ever.
        input.feed(b"\x1b[", 0.0);
        input.feed(b"", 0.0);
        input.feed(b"d", 0.0);
        assert!(input.held(Key::Right, 0.1));
    }
}
