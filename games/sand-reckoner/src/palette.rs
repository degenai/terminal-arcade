//! The desktop theme's colors. Every shade in the picture is built from these, so it follows
//! the theme, and a theme switch recolors it.

pub type Rgb = [u8; 3];

/// A color part of the way from `a` to `b`.
pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8)
}

#[derive(Clone, PartialEq)]
pub struct Palette {
    pub background: Rgb,
    pub foreground: Rgb,
    /// The sixteen named colors: black, red, green, yellow, blue, magenta, cyan, white, then the bright ones.
    pub named: [Rgb; 16],
}

pub const BLACK: usize = 0;
pub const RED: usize = 1;
pub const GREEN: usize = 2;
pub const YELLOW: usize = 3;
pub const BLUE: usize = 4;
pub const MAGENTA: usize = 5;
pub const CYAN: usize = 6;

impl Default for Palette {
    /// A plain dark palette, for a desktop whose theme can't be read.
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
    /// The palette of the desktop's current theme, if it can be found: Omarchy keeps the
    /// colors of the theme in use in one small file, and rewrites it when the theme changes.
    pub fn of_the_theme() -> Option<Palette> {
        let home = std::env::var("HOME").ok()?;
        let text = std::fs::read_to_string(format!("{home}/.local/state/omarchy/current/theme/colors.toml")).ok()?;
        Palette::read(&text)
    }

    /// Reads lines such as `red = "#c34043"`. A name the theme leaves out keeps its plain color,
    /// or the nearest thing the theme does give.
    pub fn read(text: &str) -> Option<Palette> {
        let color = |name: &str| -> Option<Rgb> {
            let line = text.lines().find(|line| line.split('=').next().is_some_and(|key| key.trim() == name))?;
            let hex = line.split('#').nth(1)?.get(..6)?;
            let part = |at: usize| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok();
            Some([part(0)?, part(2)?, part(4)?])
        };
        let mut palette = Palette { background: color("background")?, foreground: color("foreground")?, ..Palette::default() };
        let names = ["darker_background", "red", "green", "yellow", "blue", "magenta", "cyan", "light_foreground"];
        for (i, name) in names.iter().enumerate() {
            let plain = color(name);
            if let Some(plain) = plain {
                palette.named[i] = plain;
            }
            let bright = if i == 0 { color("muted") } else if i == 7 { color("bright_foreground") } else { color(&format!("bright_{name}")) };
            if let Some(bright) = bright.or(plain) {
                palette.named[i + 8] = bright;
            }
        }
        Some(palette)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_file_is_read() {
        let text = "mode = \"dark\"\nbackground = \"#1f1f28\"\nforeground = \"#dcd7ba\"\nred = \"#c34043\"\nbright_red = \"#e82424\"\nblue = \"#7e9cd8\"\nmuted = \"#54546D\"\n";
        let palette = Palette::read(text).unwrap();
        assert_eq!((palette.background, palette.foreground), ([0x1f, 0x1f, 0x28], [0xdc, 0xd7, 0xba]));
        assert_eq!((palette.named[RED], palette.named[RED + 8]), ([0xc3, 0x40, 0x43], [0xe8, 0x24, 0x24]));
        // With no bright blue given, the plain one stands in. Green is not given at all.
        assert_eq!((palette.named[BLUE + 8], palette.named[BLACK + 8]), ([0x7e, 0x9c, 0xd8], [0x54, 0x54, 0x6d]));
        assert_eq!(palette.named[GREEN], Palette::default().named[GREEN]);
        assert!(Palette::read("background = \"#12\"").is_none());
    }
}
