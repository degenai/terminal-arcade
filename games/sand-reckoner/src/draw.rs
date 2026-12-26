//! Turns the sand into pixels. Each grain is a small square, lit from above, in a color made
//! from the theme: which color depends on the number the grain holds and the age it dates from.

use crate::palette::{BLACK, BLUE, CYAN, GREEN, MAGENTA, Palette, RED, Rgb, YELLOW, mix};
use crate::world::{Cell, DYES, STEPS_A_SECOND, VALUES, World};

/// Shades between a fresh grain and an old one, and between grains of the same color.
const FADES: usize = 16;
const SHADES: usize = 8;
/// The lit edge, the face, and the shaded edge of a grain.
const SIDES: usize = 3;
/// After this many seconds a grain has faded as far as it goes.
const FADED_AFTER: u32 = 150;
/// The picture is about this many grains high, whatever the size of the window.
const GRAINS_HIGH: f32 = 480.0;
const THREADS: usize = 8;

/// How many pixels wide a grain is in a window of this size.
pub fn grain_size(height: usize) -> usize {
    ((height as f32 / GRAINS_HIGH).round() as usize).max(1)
}

/// How many grains it takes to cover a window of this size.
pub fn cells(width: usize, height: usize) -> (usize, usize) {
    let size = grain_size(height);
    (width.div_ceil(size), height.div_ceil(size))
}

fn pack(color: Rgb) -> u32 {
    (color[0] as u32) << 16 | (color[1] as u32) << 8 | color[2] as u32
}

fn unpack(pixel: u32) -> Rgb {
    [pixel >> 16, pixel >> 8, pixel].map(|part| part as u8)
}

/// Every color of sand, worked out once for a palette.
pub struct Paint {
    sand: Vec<u32>,
    sky: [Rgb; 2],
    ink: Rgb,
}

impl Paint {
    pub fn new(palette: &Palette) -> Paint {
        let (back, fore, named) = (palette.background, palette.foreground, &palette.named);
        let deep = named[BLACK];
        let plain = mix(named[YELLOW], fore, 0.35);
        // For each dye: the color of zero, which is most of the sand, then of one, two, three and four.
        let dyes: [[Rgb; VALUES]; DYES] = [
            [plain, named[RED], named[BLUE], named[YELLOW], deep],
            [mix(plain, named[BLUE], 0.55), deep, fore, named[CYAN], named[BLUE]],
            [mix(plain, named[RED], 0.45), fore, named[RED], deep, named[YELLOW]],
            [mix(plain, named[GREEN], 0.5), mix(named[GREEN], deep, 0.65), named[YELLOW], named[RED], fore],
            [mix(plain, named[MAGENTA], 0.5), named[YELLOW], mix(named[MAGENTA], deep, 0.6), fore, named[BLUE]],
            [mix(plain, deep, 0.35), fore, named[GREEN], named[RED], named[CYAN]],
        ];
        let mut sand = Vec::with_capacity(DYES * VALUES * FADES * SHADES * SIDES);
        for dye in dyes {
            for color in dye {
                for fade in 0..FADES {
                    let aged = mix(color, back, 0.45 * fade as f32 / (FADES - 1) as f32);
                    for shade in 0..SHADES {
                        let own = mix(aged, deep, 0.24 * shade as f32 / (SHADES - 1) as f32);
                        sand.extend([mix(own, fore, 0.2), own, mix(own, deep, 0.28)].map(pack));
                    }
                }
            }
        }
        Paint { sand, sky: [mix(back, deep, 0.8), back], ink: fore }
    }

    /// The lit edge, the face and the shaded edge of a grain at a time.
    fn grain(&self, grain: Cell, time: u32) -> [u32; SIDES] {
        let fade = (time.saturating_sub(grain.born) as usize * FADES / (FADED_AFTER * STEPS_A_SECOND) as usize).min(FADES - 1);
        let (dye, number, shade) = (grain.dye as usize, grain.number() as usize, grain.shade as usize % SHADES);
        let at = (((dye * VALUES + number) * FADES + fade) * SHADES + shade) * SIDES;
        [self.sand[at], self.sand[at + 1], self.sand[at + 2]]
    }

    /// Draws the world on a canvas of width times height pixels.
    pub fn draw(&self, world: &World, canvas: &mut [u32], width: usize, height: usize) {
        let size = grain_size(height);
        let rows = height.div_ceil(size);
        // Each thread has a band of whole grains.
        let band = rows.div_ceil(THREADS).max(1);
        std::thread::scope(|scope| {
            for (i, part) in canvas.chunks_mut(band * size * width).enumerate() {
                scope.spawn(move || self.draw_band(world, part, width, size, i * band, rows));
            }
        });
    }

    fn draw_band(&self, world: &World, part: &mut [u32], width: usize, size: usize, first: usize, rows: usize) {
        for (i, lines) in part.chunks_mut(size * width).enumerate() {
            let y = first + i;
            let sky = pack(mix(self.sky[0], self.sky[1], y as f32 / rows as f32));
            lines.fill(sky);
            if y >= world.height {
                continue;
            }
            let (row, above) = (world.row(y), world.row_above(y));
            for (line_number, line) in lines.chunks_mut(width).enumerate() {
                for ((pixels, grain), above) in line.chunks_mut(size).zip(row).zip(above) {
                    if !grain.is_grain() {
                        continue;
                    }
                    let [lit, face, dark] = self.grain(*grain, world.time);
                    // A grain with nothing on it catches the light all over.
                    let face = if above.is_empty() { lit } else { face };
                    pixels.fill(face);
                    if size > 2 && line_number == 0 {
                        pixels[0] = lit;
                    }
                    if size > 1 && line_number == size - 1 && pixels.len() == size {
                        pixels[size - 1] = dark;
                    }
                }
            }
        }
        // The grains in the air, each where it is to the pixel.
        let (top, high) = (first * size, part.len() / width);
        for mote in &world.motes {
            let (x, y) = (((mote.x - 0.5).max(0.0) * size as f32) as usize, ((mote.y - 0.5).max(0.0) * size as f32) as usize);
            if y + size <= top || y >= top + high {
                continue;
            }
            let color = self.grain(mote.grain, world.time)[1];
            for y in y.max(top)..(y + size).min(top + high) {
                let line = (y - top) * width;
                part[line + x.min(width)..line + (x + size).min(width)].fill(color);
            }
        }
    }

    /// Draws a ring around the pointer. `strength` goes from 0, unseen, to 1.
    pub fn ring(&self, canvas: &mut [u32], width: usize, (x, y): (f32, f32), radius: f32, strength: f32) {
        let height = canvas.len() / width.max(1);
        let steps = (radius * 7.0) as usize;
        for i in 0..steps {
            let (sin, cos) = (i as f32 / steps as f32 * std::f32::consts::TAU).sin_cos();
            let (x, y) = (x + cos * radius, y + sin * radius);
            if x >= 0.0 && y >= 0.0 && (x as usize) < width && (y as usize) < height {
                self.tint(&mut canvas[y as usize * width + x as usize], strength);
            }
        }
    }

    /// Writes a line of text along the top edge, on a patch of sky so that it reads on sand too.
    pub fn caption(&self, canvas: &mut [u32], width: usize, text: &str, strength: f32) {
        let height = canvas.len() / width.max(1);
        // As big as reads well, or smaller if the window is narrow.
        let dot = (height / 360).max(1).min(width / (text.chars().count() * 4 + 8));
        let wide = text.chars().count() * 4 * dot;
        if dot == 0 || height < 20 * dot {
            return;
        }
        let (left, top) = ((width - wide) / 2, 8 * dot);
        for y in top - 3 * dot..top + 8 * dot {
            for pixel in &mut canvas[y * width + left - 3 * dot..y * width + left + wide + 2 * dot] {
                *pixel = pack(mix(unpack(*pixel), self.sky[1], strength));
            }
        }
        for (i, glyph) in text.chars().enumerate() {
            let bits = letter(glyph);
            for spot in (0..15).filter(|spot| bits >> (14 - spot) & 1 == 1) {
                let (x, y) = (left + (i * 4 + spot % 3) * dot, top + spot / 3 * dot);
                for y in y..y + dot {
                    canvas[y * width + x..y * width + x + dot].iter_mut().for_each(|pixel| self.tint(pixel, strength));
                }
            }
        }
    }

    fn tint(&self, pixel: &mut u32, strength: f32) {
        *pixel = pack(mix(unpack(*pixel), self.ink, strength));
    }
}

/// The letters of the key help: three dots wide and five high, a row of three bits at a time
/// from the top. Anything not listed is a blank.
fn letter(glyph: char) -> u16 {
    let rows: [u8; 5] = match glyph {
        'A' => [2, 5, 7, 5, 5], 'B' => [6, 5, 6, 5, 6], 'C' => [3, 4, 4, 4, 3], 'D' => [6, 5, 5, 5, 6],
        'E' => [7, 4, 6, 4, 7], 'F' => [7, 4, 6, 4, 4], 'G' => [3, 4, 5, 5, 3], 'H' => [5, 5, 7, 5, 5],
        'I' => [7, 2, 2, 2, 7], 'J' => [1, 1, 1, 5, 2], 'K' => [5, 5, 6, 5, 5], 'L' => [4, 4, 4, 4, 7],
        'M' => [5, 7, 7, 5, 5], 'N' => [6, 5, 5, 5, 5], 'O' => [2, 5, 5, 5, 2], 'P' => [6, 5, 6, 4, 4],
        'Q' => [2, 5, 5, 7, 3], 'R' => [6, 5, 6, 5, 5], 'S' => [3, 4, 2, 1, 6], 'T' => [7, 2, 2, 2, 2],
        'U' => [5, 5, 5, 5, 7], 'V' => [5, 5, 5, 5, 2], 'W' => [5, 5, 7, 7, 5], 'X' => [5, 5, 2, 5, 5],
        'Y' => [5, 5, 2, 2, 2], 'Z' => [7, 1, 2, 4, 7], '1' => [2, 6, 2, 2, 7],
        _ => [0; 5],
    };
    rows.iter().fold(0, |bits, row| bits << 3 | *row as u16)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Down;

    #[test]
    fn any_size_of_window_and_way_down_is_drawn_to_the_edges() {
        let paint = Paint::new(&Palette::default());
        for (width, height) in [(1, 1), (7, 5), (333, 1000), (1281, 723), (2560, 1440)] {
            let (w, h) = cells(width, height);
            let mut world = World::new(w, h, 1);
            for down in Down::ALL {
                world.turn(down);
                (0..300).for_each(|_| world.step());
                let mut canvas = vec![u32::MAX; width * height];
                paint.draw(&world, &mut canvas, width, height);
                paint.ring(&mut canvas, width, (0.0, height as f32), 30.0, 1.0);
                paint.caption(&mut canvas, width, "HELP", 0.5);
                assert!(canvas.iter().all(|pixel| pixel >> 24 == 0), "{width}x{height}");
            }
        }
    }

    #[test]
    fn every_color_comes_from_the_palette() {
        // With a theme of one single color there is nothing else to mix.
        let one = [90, 91, 92];
        let paint = Paint::new(&Palette { background: one, foreground: one, named: [one; 16] });
        let mut world = World::new(80, 60, 1);
        (0..2000).for_each(|_| world.step());
        let mut canvas = vec![0; 160 * 120];
        paint.draw(&world, &mut canvas, 160, 120);
        paint.caption(&mut canvas, 160, "HELP", 1.0);
        assert!(canvas.iter().all(|pixel| *pixel == pack(one)));
    }
}
