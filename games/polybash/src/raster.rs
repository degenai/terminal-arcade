//! A small software rasterizer for the terminal.
//!
//! The picture is a grid of pixels, two per character cell (the top and bottom halves of
//! a "▀"), each with its own color. Triangles are filled with one flat color, and a depth
//! buffer keeps whatever is nearest at each pixel, so near things hide far things.


pub type Rgb = [u8; 3];

pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8)
}

/// Things fade into this color with distance.
#[derive(Clone, Copy)]
pub struct Fog {
    pub color: Rgb,
    pub start: f32,
    pub end: f32,
}

/// How many steps the fade has. Few steps mean fewer colors, so less to redraw.
const FOG_STEPS: usize = 12;

/// What one character cell shows.
pub struct Frame {
    /// In pixels.
    pub width: usize,
    pub height: usize,
    color: Vec<Rgb>,
    /// One over the distance, so bigger is nearer and 0 is empty.
    depth: Vec<f32>,
}

/// The letters of the game: three dots wide and five high, a row of three bits at a time
/// from the top. Anything not listed is a blank.
fn letter(glyph: char) -> u16 {
    let rows: [u8; 5] = match glyph.to_ascii_uppercase() {
        'A' => [2, 5, 7, 5, 5], 'B' => [6, 5, 6, 5, 6], 'C' => [3, 4, 4, 4, 3], 'D' => [6, 5, 5, 5, 6],
        'E' => [7, 4, 6, 4, 7], 'F' => [7, 4, 6, 4, 4], 'G' => [3, 4, 5, 5, 3], 'H' => [5, 5, 7, 5, 5],
        'I' => [7, 2, 2, 2, 7], 'J' => [1, 1, 1, 5, 2], 'K' => [5, 5, 6, 5, 5], 'L' => [4, 4, 4, 4, 7],
        'M' => [5, 7, 7, 5, 5], 'N' => [6, 5, 5, 5, 5], 'O' => [2, 5, 5, 5, 2], 'P' => [6, 5, 6, 4, 4],
        'Q' => [2, 5, 5, 7, 3], 'R' => [6, 5, 6, 5, 5], 'S' => [3, 4, 2, 1, 6], 'T' => [7, 2, 2, 2, 2],
        'U' => [5, 5, 5, 5, 7], 'V' => [5, 5, 5, 5, 2], 'W' => [5, 5, 7, 7, 5], 'X' => [5, 5, 2, 5, 5],
        'Y' => [5, 5, 2, 2, 2], 'Z' => [7, 1, 2, 4, 7],
        '0' => [7, 5, 5, 5, 7], '1' => [2, 6, 2, 2, 7], '2' => [6, 1, 2, 4, 7], '3' => [6, 1, 2, 1, 6],
        '4' => [5, 5, 7, 1, 1], '5' => [7, 4, 6, 1, 6], '6' => [3, 4, 7, 5, 7], '7' => [7, 1, 2, 2, 2],
        '8' => [7, 5, 7, 5, 7], '9' => [7, 5, 7, 1, 6],
        '+' => [0, 2, 7, 2, 0], '-' => [0, 0, 7, 0, 0], '/' => [1, 1, 2, 4, 4], '.' => [0, 0, 0, 0, 2], ',' => [0, 0, 0, 2, 4],
        ':' => [0, 2, 0, 2, 0], '=' => [0, 7, 0, 7, 0], '<' => [1, 2, 4, 2, 1], '>' => [4, 2, 1, 2, 4],
        ';' => [0, 2, 0, 2, 4], '\'' => [2, 2, 0, 0, 0], '[' => [6, 4, 4, 4, 6], ']' => [3, 1, 1, 1, 3],
        _ => [0; 5],
    };
    rows.iter().fold(0, |bits, row| bits << 3 | *row as u16)
}

impl Frame {
    pub fn new(width: usize, height: usize) -> Frame {
        Frame { width, height, color: vec![[0; 3]; width * height], depth: vec![0.0; width * height] }
    }

    pub fn clear(&mut self, sky: Rgb) {
        self.color.fill(sky);
        self.depth.fill(0.0);
    }

    /// Fills a triangle. Each corner is (x, y, 1 / distance) in pixels.
    pub fn triangle(&mut self, [a, b, c]: [[f32; 3]; 3], color: Rgb, fog: &Fog) {
        let edge = |p: [f32; 3], q: [f32; 3], x: f32, y: f32| (q[0] - p[0]) * (y - p[1]) - (q[1] - p[1]) * (x - p[0]);
        let area = edge(a, b, c[0], c[1]);
        if area.abs() < 1e-6 || !area.is_finite() {
            return;
        }
        let low = |f: fn(f32, f32) -> f32, i: usize| f(f(a[i], b[i]), c[i]);
        let (x0, x1) = (low(f32::min, 0).floor().max(0.0), low(f32::max, 0).ceil().min(self.width as f32 - 1.0));
        let (y0, y1) = (low(f32::min, 1).floor().max(0.0), low(f32::max, 1).ceil().min(self.height as f32 - 1.0));
        if x0 > x1 || y0 > y1 {
            return;
        }
        let shades: [Rgb; FOG_STEPS + 1] = std::array::from_fn(|i| mix(color, fog.color, i as f32 / FOG_STEPS as f32));
        let sign = area.signum();
        for y in y0 as usize..=y1 as usize {
            for x in x0 as usize..=x1 as usize {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let (wa, wb, wc) = (edge(b, c, px, py) * sign, edge(c, a, px, py) * sign, edge(a, b, px, py) * sign);
                if wa < 0.0 || wb < 0.0 || wc < 0.0 {
                    continue;
                }
                let nearness = (wa * a[2] + wb * b[2] + wc * c[2]) / area.abs();
                let at = y * self.width + x;
                if nearness > self.depth[at] {
                    self.depth[at] = nearness;
                    let faded = ((1.0 / nearness - fog.start) / (fog.end - fog.start)).clamp(0.0, 1.0);
                    self.color[at] = shades[(faded * FOG_STEPS as f32) as usize];
                }
            }
        }
    }

    /// How wide a line of text is, in pixels, with dots `size` pixels big.
    pub fn text_width(text: &str, size: usize) -> usize {
        text.chars().count() * 4 * size + size
    }

    /// Writes text with its top left corner at (x, y), on a darkened patch of the picture
    /// so that it reads on any ground.
    pub fn write(&mut self, x: usize, y: usize, text: &str, ink: Rgb, size: usize) {
        let (wide, high) = (Frame::text_width(text, size), 7 * size);
        for py in y..(y + high).min(self.height) {
            for px in x..(x + wide).min(self.width) {
                let at = py * self.width + px;
                self.color[at] = mix(self.color[at], [0; 3], 0.45);
            }
        }
        for (i, glyph) in text.chars().enumerate() {
            let bits = letter(glyph);
            for dot in 0..15 {
                if bits >> (14 - dot) & 1 == 1 {
                    self.fill(x + size + i * 4 * size + dot % 3 * size, y + size + dot / 3 * size, size, size, ink);
                }
            }
        }
    }

    pub fn write_centered(&mut self, y: usize, text: &str, ink: Rgb, size: usize) {
        self.write(self.width.saturating_sub(Frame::text_width(text, size)) / 2, y, text, ink, size);
    }

    /// Fills a rectangle, as much of it as is in the picture.
    pub fn fill(&mut self, x: usize, y: usize, wide: usize, high: usize, color: Rgb) {
        for py in y..(y + high).min(self.height) {
            for px in x..(x + wide).min(self.width) {
                self.color[py * self.width + px] = color;
            }
        }
    }

    /// Copies the picture onto a window's canvas of `width` by `height` pixels, each pixel
    /// of ours `scale` pixels big there.
    pub fn blit(&self, canvas: &mut [u32], width: usize, height: usize, scale: usize) {
        let mut line = vec![0u32; width];
        for (row, ours) in self.color.chunks_exact(self.width).enumerate() {
            let top = row * scale;
            if top >= height {
                break;
            }
            for (x, pixel) in line.iter_mut().enumerate() {
                let [r, g, b] = ours[(x / scale).min(self.width - 1)];
                *pixel = (r as u32) << 16 | (g as u32) << 8 | b as u32;
            }
            for y in top..(top + scale).min(height) {
                canvas[y * width..(y + 1) * width].copy_from_slice(&line);
            }
        }
    }

    /// Mixes some of a color into the whole picture.
    pub fn tint(&mut self, color: Rgb, amount: f32) {
        for pixel in &mut self.color {
            *pixel = mix(*pixel, color, amount);
        }
    }

    /// The picture as a PPM image file, for looking at a frame without a window.
    pub fn ppm(&self) -> Vec<u8> {
        let mut bytes = format!("P6 {} {} 255\n", self.width, self.height).into_bytes();
        bytes.extend(self.color.iter().flatten());
        bytes
    }
}

pub type Vec3 = [f32; 3];

pub fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn unit(a: Vec3) -> Vec3 {
    let length = dot(a, a).sqrt().max(1e-9);
    [a[0] / length, a[1] / length, a[2] / length]
}

/// Which way something points. Yaw 0 faces +z and grows to the right; pitch up is positive;
/// a positive roll lifts the right side.
#[derive(Clone, Copy, Default)]
pub struct Turn {
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
}

impl Turn {
    /// A point of a model (x right, y up, z ahead), turned.
    pub fn apply(&self, [x, y, z]: Vec3) -> Vec3 {
        let (sr, cr) = self.roll.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let (sy, cy) = self.yaw.sin_cos();
        let (x, y) = (x * cr - y * sr, x * sr + y * cr);
        let (y, z) = (y * cp + z * sp, z * cp - y * sp);
        [x * cy + z * sy, y, z * cy - x * sy]
    }

    /// The opposite: a direction in the world, as seen by something turned this way.
    pub fn undo(&self, [x, y, z]: Vec3) -> Vec3 {
        let (sr, cr) = self.roll.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let (sy, cy) = self.yaw.sin_cos();
        let (x, z) = (x * cy - z * sy, x * sy + z * cy);
        let (y, z) = (y * cp - z * sp, z * cp + y * sp);
        [x * cr + y * sr, y * cr - x * sr, z]
    }

    pub fn ahead(&self) -> Vec3 {
        self.apply([0.0, 0.0, 1.0])
    }
}

const NEAR: f32 = 0.3;

/// The eye: where it is, which way it looks, and how the scene is lit and fogged.
pub struct View {
    pub eye: Vec3,
    pub turn: Turn,
    /// Light comes from this direction.
    pub sun: Vec3,
    pub fog: Fog,
}

/// Where a point seen by the eye (x right, y up, z ahead) lands: (x, y, 1 / distance) in pixels.
fn on_screen(frame: &Frame, [x, y, z]: Vec3) -> Vec3 {
    let focal = frame.width as f32 * 0.85;
    [frame.width as f32 / 2.0 + x / z * focal, frame.height as f32 / 2.0 - y / z * focal, 1.0 / z]
}

impl View {
    /// The pixel where a point of the world is seen, or nothing if it is behind the eye.
    /// It may lie outside the picture.
    pub fn project(&self, frame: &Frame, point: Vec3) -> Option<[f32; 2]> {
        let seen = self.turn.undo(sub(point, self.eye));
        (seen[2] >= NEAR).then(|| on_screen(frame, seen)).map(|[x, y, _]| [x, y])
    }

    /// Draws one flat triangle of the world, lit by the sun.
    pub fn triangle(&self, frame: &mut Frame, corners: [Vec3; 3], color: Rgb) {
        // A face is lit on the side that faces the eye.
        let mut normal = unit(cross(sub(corners[1], corners[0]), sub(corners[2], corners[0])));
        if dot(normal, sub(self.eye, corners[0])) < 0.0 {
            normal = [-normal[0], -normal[1], -normal[2]];
        }
        let lit = 0.38 + 0.62 * dot(normal, self.sun).max(0.0);
        self.glow(frame, corners, color.map(|v| (v as f32 * lit) as u8));
    }

    /// Draws one flat triangle of the world in its own color, whatever the light.
    pub fn glow(&self, frame: &mut Frame, corners: [Vec3; 3], color: Rgb) {
        let [a, b, c] = corners.map(|p| self.turn.undo(sub(p, self.eye)));
        if a[2] < NEAR && b[2] < NEAR && c[2] < NEAR {
            return;
        }
        // Cut away the part behind the eye, which leaves three or four corners.
        let mut kept: [Vec3; 4] = [[0.0; 3]; 4];
        let mut count = 0;
        let all = [a, b, c];
        for i in 0..3 {
            let (p, q) = (all[i], all[(i + 1) % 3]);
            if p[2] >= NEAR {
                kept[count] = p;
                count += 1;
            }
            if (p[2] < NEAR) != (q[2] < NEAR) {
                let t = (NEAR - p[2]) / (q[2] - p[2]);
                kept[count] = [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t, NEAR];
                count += 1;
            }
        }
        for i in 1..count.saturating_sub(1) {
            let corners = [kept[0], kept[i], kept[i + 1]].map(|p| on_screen(frame, p));
            frame.triangle(corners, color, &self.fog);
        }
    }

    /// Draws a model at a place, turned.
    pub fn model(&self, frame: &mut Frame, model: &[([Vec3; 3], Rgb)], place: Vec3, turn: Turn) {
        for (corners, color) in model {
            self.triangle(frame, corners.map(|p| add(turn.apply(p), place)), *color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLEAR: Fog = Fog { color: [0; 3], start: 1e8, end: 2e8 };

    #[test]
    fn the_nearer_triangle_wins_whatever_the_order() {
        let far = [[0.0, 0.0, 0.1], [20.0, 0.0, 0.1], [0.0, 20.0, 0.1]];
        let near = [[0.0, 0.0, 0.5], [20.0, 0.0, 0.5], [0.0, 20.0, 0.5]];
        for order in [[far, near], [near, far]] {
            let mut frame = Frame::new(10, 10);
            for (i, t) in order.iter().enumerate() {
                let color = if *t == near { [255, 0, 0] } else { [0, 0, 255] };
                let _ = i;
                frame.triangle(*t, color, &CLEAR);
            }
            assert_eq!(frame.color[2 * 10 + 2], [255, 0, 0]);
        }
    }

    #[test]
    fn both_windings_fill_and_the_outside_stays_empty() {
        let mut frame = Frame::new(10, 10);
        frame.triangle([[1.0, 1.0, 1.0], [8.0, 1.0, 1.0], [1.0, 8.0, 1.0]], [9; 3], &CLEAR);
        frame.triangle([[9.0, 9.0, 1.0], [2.0, 9.0, 1.0], [9.0, 2.0, 1.0]], [7; 3], &CLEAR);
        assert_eq!(frame.color[2 * 10 + 2], [9; 3]);
        assert_eq!(frame.color[8 * 10 + 8], [7; 3]);
        assert_eq!(frame.color[0], [0; 3]);
    }

    #[test]
    fn distance_fades_to_the_fog() {
        let fog = Fog { color: [100; 3], start: 10.0, end: 20.0 };
        let mut frame = Frame::new(10, 10);
        frame.triangle([[0.0, 0.0, 1.0 / 30.0], [20.0, 0.0, 1.0 / 30.0], [0.0, 20.0, 1.0 / 30.0]], [0; 3], &fog);
        assert_eq!(frame.color[0], [100; 3]);
    }

    #[test]
    fn turning_and_undoing_agree() {
        let turn = Turn { yaw: 0.7, pitch: -0.3, roll: 0.4 };
        let p = [1.0, 2.0, 3.0];
        let back = turn.undo(turn.apply(p));
        assert!((0..3).all(|i| (back[i] - p[i]).abs() < 1e-5));
        let up = Turn { yaw: 0.0, pitch: 0.5, roll: 0.0 }.ahead();
        assert!(up[1] > 0.4 && up[2] > 0.8);
        let right = Turn { yaw: 0.5, pitch: 0.0, roll: 0.0 }.ahead();
        assert!(right[0] > 0.4);
    }

    #[test]
    fn text_is_written_in_ink_on_a_darkened_patch() {
        let mut frame = Frame::new(40, 20);
        frame.clear([200, 200, 200]);
        frame.write(2, 3, "I.", [255, 0, 0], 2);
        // The top bar of the I, one dot in from the patch's corner; the patch; and beyond it.
        assert_eq!(frame.color[5 * 40 + 4], [255, 0, 0]);
        assert_eq!(frame.color[3 * 40 + 2], [110, 110, 110]);
        assert_eq!(frame.color[3 * 40 + 2 + Frame::text_width("I.", 2)], [200, 200, 200]);
        assert_eq!(frame.color.iter().filter(|c| **c == [255, 0, 0]).count(), (9 + 1) * 4);
        // Writing off the edge is cut, not a panic.
        frame.write(36, 18, "WWW", [255, 0, 0], 3);
    }

    #[test]
    fn the_picture_is_copied_to_a_canvas_at_any_scale() {
        let mut frame = Frame::new(3, 2);
        frame.clear([1, 2, 3]);
        frame.fill(2, 1, 1, 1, [255, 128, 0]);
        // A canvas a little bigger than twice the picture: the edge repeats the last pixel.
        let mut canvas = vec![0u32; 7 * 4];
        frame.blit(&mut canvas, 7, 4, 2);
        assert_eq!(canvas[0], 0x010203);
        assert_eq!((canvas[2 * 7 + 4], canvas[3 * 7 + 5], canvas[3 * 7 + 6]), (0xff8000, 0xff8000, 0xff8000));
        assert_eq!(canvas[7 + 4], 0x010203);
    }

    #[test]
    fn a_point_projects_to_the_pixel_where_it_is_drawn() {
        let turn = Turn { yaw: 0.4, pitch: -0.2, roll: 0.3 };
        let view = View { eye: [5.0, 6.0, 7.0], turn, sun: [0.0, 1.0, 0.0], fog: CLEAR };
        let mut frame = Frame::new(80, 60);
        let place = add(view.eye, turn.apply([6.0, 3.0, 20.0]));
        let speck = [[-0.4, -0.4, 0.0], [0.4, -0.4, 0.0], [0.0, 0.5, 0.0]].map(|p| add(place, turn.apply(p)));
        view.triangle(&mut frame, speck, [255; 3]);
        let [x, y] = view.project(&frame, place).unwrap();
        assert!(x > 40.0 && y < 30.0, "right of and above the middle: {x} {y}");
        assert!(frame.depth[y as usize * frame.width + x as usize] > 0.0);
        assert!(view.project(&frame, sub(view.eye, turn.ahead())).is_none());
    }

    #[test]
    fn a_tint_reaches_every_pixel() {
        let mut frame = Frame::new(4, 4);
        frame.clear([0, 100, 200]);
        frame.tint([100, 100, 100], 0.5);
        assert!(frame.color.iter().all(|c| *c == [50, 100, 150]));
    }

    #[test]
    fn a_triangle_behind_the_eye_draws_nothing_and_a_crossing_one_is_cut() {
        let view = View { eye: [0.0; 3], turn: Turn::default(), sun: [0.0, 1.0, 0.0], fog: CLEAR };
        let mut frame = Frame::new(20, 20);
        view.triangle(&mut frame, [[-1.0, -1.0, -5.0], [1.0, -1.0, -5.0], [0.0, 1.0, -5.0]], [255; 3]);
        assert!(frame.depth.iter().all(|d| *d == 0.0));
        view.triangle(&mut frame, [[-5.0, -1.0, -5.0], [5.0, -1.0, -5.0], [0.0, -1.0, 30.0]], [255; 3]);
        assert!(frame.depth.iter().any(|d| *d > 0.0));
        assert!(frame.depth.iter().all(|d| d.is_finite() && *d <= 1.0 / NEAR + 0.01));
    }
}
