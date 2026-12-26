//! Which keys are held, from the window's reports of keys going down and up.
//! Keys are known by where they sit on the keyboard, so the layout doesn't matter.

use std::collections::HashSet;

/// Linux's numbers for the keys the game uses.
pub mod key {
    pub const ESCAPE: u32 = 1;
    pub const ONE: u32 = 2;
    pub const TWO: u32 = 3;
    pub const MINUS: u32 = 12;
    pub const EQUAL: u32 = 13;
    pub const TAB: u32 = 15;
    pub const W: u32 = 17;
    pub const T: u32 = 20;
    pub const Y: u32 = 21;
    pub const U: u32 = 22;
    pub const I: u32 = 23;
    pub const LEFT_BRACKET: u32 = 26;
    pub const RIGHT_BRACKET: u32 = 27;
    pub const ENTER: u32 = 28;
    pub const A: u32 = 30;
    pub const S: u32 = 31;
    pub const D: u32 = 32;
    pub const G: u32 = 34;
    pub const H: u32 = 35;
    pub const J: u32 = 36;
    pub const K: u32 = 37;
    pub const SEMICOLON: u32 = 39;
    pub const APOSTROPHE: u32 = 40;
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
