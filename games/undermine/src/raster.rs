//! A small software rasterizer for the terminal.
//!
//! The picture is a grid of pixels, two per character cell (the top and bottom halves of
//! a "▀"), each with its own color. Triangles are filled with one flat color, and a depth
//! buffer keeps whatever is nearest at each pixel, so near things hide far things.

use std::fmt::Write;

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
#[derive(Clone, Copy, PartialEq)]
struct Cell {
    glyph: char,
    ink: Rgb,
    paper: Rgb,
}

pub struct Frame {
    pub columns: usize,
    pub rows: usize,
    /// In pixels: `columns` wide and twice `rows` high.
    pub width: usize,
    pub height: usize,
    color: Vec<Rgb>,
    /// One over the distance, so bigger is nearer and 0 is empty.
    depth: Vec<f32>,
    text: Vec<Option<(char, Rgb)>>,
    /// What the terminal is showing, to send only what changed.
    shown: Vec<Option<Cell>>,
}

impl Frame {
    pub fn new(columns: usize, rows: usize) -> Frame {
        let (width, height) = (columns, rows * 2);
        Frame {
            columns,
            rows,
            width,
            height,
            color: vec![[0; 3]; width * height],
            depth: vec![0.0; width * height],
            text: vec![None; columns * rows],
            shown: vec![None; columns * rows],
        }
    }

    pub fn clear(&mut self, sky: Rgb) {
        self.color.fill(sky);
        self.depth.fill(0.0);
        self.text.fill(None);
    }

    /// Makes the next `emit` send every cell.
    pub fn forget(&mut self) {
        self.shown.fill(None);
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

    pub fn print(&mut self, column: usize, row: usize, text: &str, ink: Rgb) {
        if row >= self.rows {
            return;
        }
        for (i, glyph) in text.chars().enumerate() {
            if column + i < self.columns {
                self.text[row * self.columns + column + i] = Some((glyph, ink));
            }
        }
    }

    pub fn print_centered(&mut self, row: usize, text: &str, ink: Rgb) {
        self.print(self.columns.saturating_sub(text.chars().count()) / 2, row, text, ink);
    }

    fn cell(&self, column: usize, row: usize) -> Cell {
        let top = self.color[row * 2 * self.width + column];
        let bottom = self.color[(row * 2 + 1) * self.width + column];
        match self.text[row * self.columns + column] {
            // Text sits on a darkened patch of the picture, so it reads on any ground.
            Some((glyph, ink)) => Cell { glyph, ink, paper: mix(top, [0; 3], 0.45) },
            None if top == bottom => Cell { glyph: ' ', ink: top, paper: top },
            None => Cell { glyph: '▀', ink: top, paper: bottom },
        }
    }

    /// Writes the escape codes that bring the terminal up to date. Only changed cells are sent.
    pub fn emit(&mut self, out: &mut String) {
        out.clear();
        let (mut ink, mut paper) = (None, None);
        for row in 0..self.rows {
            let mut cursor_here = false;
            for column in 0..self.columns {
                let cell = self.cell(column, row);
                let at = row * self.columns + column;
                if self.shown[at] == Some(cell) {
                    cursor_here = false;
                    continue;
                }
                self.shown[at] = Some(cell);
                if !cursor_here {
                    let _ = write!(out, "\x1b[{};{}H", row + 1, column + 1);
                    cursor_here = true;
                }
                if paper != Some(cell.paper) {
                    paper = Some(cell.paper);
                    let _ = write!(out, "\x1b[48;2;{};{};{}m", cell.paper[0], cell.paper[1], cell.paper[2]);
                }
                if cell.glyph != ' ' && ink != Some(cell.ink) {
                    ink = Some(cell.ink);
                    let _ = write!(out, "\x1b[38;2;{};{};{}m", cell.ink[0], cell.ink[1], cell.ink[2]);
                }
                out.push(cell.glyph);
            }
        }
    }

    /// The picture as a PPM image file, for looking at a frame outside a terminal.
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

impl View {
    /// Draws one flat triangle of the world, lit by the sun.
    pub fn triangle(&self, frame: &mut Frame, corners: [Vec3; 3], color: Rgb) {
        let [a, b, c] = corners.map(|p| self.turn.undo(sub(p, self.eye)));
        if a[2] < NEAR && b[2] < NEAR && c[2] < NEAR {
            return;
        }
        // A face is lit on the side that faces the eye.
        let mut normal = unit(cross(sub(corners[1], corners[0]), sub(corners[2], corners[0])));
        if dot(normal, sub(self.eye, corners[0])) < 0.0 {
            normal = [-normal[0], -normal[1], -normal[2]];
        }
        let lit = 0.38 + 0.62 * dot(normal, self.sun).max(0.0);
        let color = color.map(|v| (v as f32 * lit) as u8);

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
        let focal = frame.width as f32 * 0.85;
        let (cx, cy) = (frame.width as f32 / 2.0, frame.height as f32 / 2.0);
        let screen = |[x, y, z]: Vec3| [cx + x / z * focal, cy - y / z * focal, 1.0 / z];
        for i in 1..count.saturating_sub(1) {
            frame.triangle([screen(kept[0]), screen(kept[i]), screen(kept[i + 1])], color, &self.fog);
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
            let mut frame = Frame::new(10, 5);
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
        let mut frame = Frame::new(10, 5);
        frame.triangle([[1.0, 1.0, 1.0], [8.0, 1.0, 1.0], [1.0, 8.0, 1.0]], [9; 3], &CLEAR);
        frame.triangle([[9.0, 9.0, 1.0], [2.0, 9.0, 1.0], [9.0, 2.0, 1.0]], [7; 3], &CLEAR);
        assert_eq!(frame.color[2 * 10 + 2], [9; 3]);
        assert_eq!(frame.color[8 * 10 + 8], [7; 3]);
        assert_eq!(frame.color[0], [0; 3]);
    }

    #[test]
    fn distance_fades_to_the_fog() {
        let fog = Fog { color: [100; 3], start: 10.0, end: 20.0 };
        let mut frame = Frame::new(10, 5);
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
    fn only_changed_cells_are_sent() {
        let mut frame = Frame::new(10, 5);
        let mut out = String::new();
        frame.clear([1, 2, 3]);
        frame.emit(&mut out);
        assert_eq!(out.matches(' ').count(), 50);
        frame.clear([1, 2, 3]);
        frame.emit(&mut out);
        assert!(out.is_empty());
        frame.clear([1, 2, 3]);
        frame.print(2, 1, "hi", [9; 3]);
        frame.emit(&mut out);
        assert!(out.contains("\x1b[2;3H") && out.contains('h') && out.matches("\x1b[").count() == 3);
    }

    #[test]
    fn a_triangle_behind_the_eye_draws_nothing_and_a_crossing_one_is_cut() {
        let view = View { eye: [0.0; 3], turn: Turn::default(), sun: [0.0, 1.0, 0.0], fog: CLEAR };
        let mut frame = Frame::new(20, 10);
        view.triangle(&mut frame, [[-1.0, -1.0, -5.0], [1.0, -1.0, -5.0], [0.0, 1.0, -5.0]], [255; 3]);
        assert!(frame.depth.iter().all(|d| *d == 0.0));
        view.triangle(&mut frame, [[-5.0, -1.0, -5.0], [5.0, -1.0, -5.0], [0.0, -1.0, 30.0]], [255; 3]);
        assert!(frame.depth.iter().any(|d| *d > 0.0));
        assert!(frame.depth.iter().all(|d| d.is_finite() && *d <= 1.0 / NEAR + 0.01));
    }
}
