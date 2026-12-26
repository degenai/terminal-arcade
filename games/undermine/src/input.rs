//! Which keys are held, from the window's reports of keys going down and up.
//! Keys are known by where they sit on the keyboard, so the layout doesn't matter.

use std::collections::HashSet;

/// Linux's numbers for the keys the game uses.
pub mod key {
    pub const ESCAPE: u32 = 1;
    pub const MINUS: u32 = 12;
    pub const EQUAL: u32 = 13;
    pub const W: u32 = 17;
    pub const R: u32 = 19;
    pub const I: u32 = 23;
    pub const P: u32 = 25;
    pub const ENTER: u32 = 28;
    pub const LEFT_CONTROL: u32 = 29;
    pub const A: u32 = 30;
    pub const S: u32 = 31;
    pub const D: u32 = 32;
    pub const F: u32 = 33;
    pub const V: u32 = 47;
    pub const SPACE: u32 = 57;
    pub const F11: u32 = 87;
    pub const UP: u32 = 103;
    pub const LEFT: u32 = 105;
    pub const RIGHT: u32 = 106;
    pub const DOWN: u32 = 108;
}

#[derive(Default)]
pub struct Input {
    held: HashSet<u32>,
    /// Keys that went down since the list was last emptied, in order.
    pub pressed: Vec<u32>,
}

impl Input {
    pub fn key(&mut self, code: u32, down: bool) {
        if !down {
            self.held.remove(&code);
        } else if self.held.insert(code) {
            self.pressed.push(code);
        }
    }

    pub fn held(&self, code: u32) -> bool {
        self.held.contains(&code)
    }

    /// 1 while `more` is held, -1 while `less` is, 0 for both or neither.
    pub fn axis(&self, more: u32, less: u32) -> f32 {
        self.held(more) as i32 as f32 - self.held(less) as i32 as f32
    }

    pub fn release_all(&mut self) {
        self.held.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_held_until_let_go() {
        let mut input = Input::default();
        input.key(key::W, true);
        input.key(key::W, true);
        input.key(key::A, true);
        assert_eq!(input.pressed, [key::W, key::A]);
        assert_eq!((input.axis(key::W, key::S), input.axis(key::D, key::A)), (1.0, -1.0));
        input.key(key::D, true);
        assert_eq!(input.axis(key::D, key::A), 0.0);
        input.key(key::W, false);
        assert!(!input.held(key::W));
        input.release_all();
        assert_eq!(input.axis(key::D, key::A), 0.0);
    }
}
