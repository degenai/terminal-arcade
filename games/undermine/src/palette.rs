//! The terminal's theme colors. The game asks the terminal what its colors are and builds
//! every shade from the answers, so it follows the theme, and a theme switch recolors it.

use crate::raster::Rgb;

#[derive(Clone, PartialEq)]
pub struct Palette {
    pub background: Rgb,
    pub foreground: Rgb,
    /// The sixteen named colors: black, red, green, yellow, blue, magenta, cyan, white, then the bright ones.
    pub named: [Rgb; 16],
}

pub const RED: usize = 1;
pub const GREEN: usize = 2;
pub const YELLOW: usize = 3;
pub const BLUE: usize = 4;
pub const MAGENTA: usize = 5;
pub const CYAN: usize = 6;
pub const WHITE: usize = 7;
pub const GREY: usize = 8;

impl Default for Palette {
    /// A plain dark palette, for a terminal that doesn't answer.
    fn default() -> Palette {
        Palette {
            background: [26, 27, 38],
            foreground: [192, 202, 245],
            named: [
                [50, 52, 74], [247, 118, 142], [158, 206, 106], [224, 175, 104],
                [122, 162, 247], [187, 154, 247], [125, 207, 255], [169, 177, 214],
                [86, 95, 137], [255, 137, 157], [185, 242, 124], [255, 199, 119],
                [141, 176, 255], [199, 169, 255], [180, 249, 248], [192, 202, 245],
            ],
        }
    }
}

impl Palette {
    /// What to send the terminal to ask for every color (OSC 10, 11 and 4).
    pub fn question() -> String {
        let mut text = String::from("\x1b]10;?\x07\x1b]11;?\x07");
        for i in 0..16 {
            text.push_str(&format!("\x1b]4;{i};?\x07"));
        }
        text
    }

    /// Takes one answer, such as `4;1;rgb:f7f7/7676/8e8e` or `11;rgb:1a/1b/26`.
    pub fn answer(&mut self, body: &[u8]) {
        let Ok(body) = std::str::from_utf8(body) else { return };
        let mut fields = body.split(';');
        let slot = match fields.next() {
            Some("10") => &mut self.foreground,
            Some("11") => &mut self.background,
            Some("4") => match fields.next().and_then(|n| n.parse::<usize>().ok()) {
                Some(n) if n < 16 => &mut self.named[n],
                _ => return,
            },
            _ => return,
        };
        let Some(color) = fields.next().and_then(|spec| spec.strip_prefix("rgb:").or(spec.strip_prefix("rgba:"))) else {
            return;
        };
        // Each channel is one to four hex digits; the first two are enough.
        let mut channels = color.split('/').map(|hex| match hex.len() {
            1 => u8::from_str_radix(hex, 16).ok().map(|v| v * 17),
            2..=4 => u8::from_str_radix(&hex[..2], 16).ok(),
            _ => None,
        });
        if let (Some(Some(r)), Some(Some(g)), Some(Some(b))) = (channels.next(), channels.next(), channels.next()) {
            *slot = [r, g, b];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_set_colors() {
        let mut palette = Palette::default();
        palette.answer(b"4;1;rgb:ffff/8080/0000");
        palette.answer(b"11;rgb:1a/1b/26");
        palette.answer(b"10;rgb:f/0/a");
        palette.answer(b"4;99;rgb:ff/ff/ff");
        palette.answer(b"4;2;nonsense");
        palette.answer(b"52;c;aGk=");
        assert_eq!(palette.named[RED], [255, 128, 0]);
        assert_eq!(palette.background, [0x1a, 0x1b, 0x26]);
        assert_eq!(palette.foreground, [255, 0, 170]);
        assert_eq!(palette.named[GREEN], Palette::default().named[GREEN]);
        assert_eq!(Palette::question().matches('?').count(), 18);
    }
}
