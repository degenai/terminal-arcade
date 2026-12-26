//! Draws the world as lines of braille dots. Each terminal cell holds 2 by 4 dots.

use crate::game::{Game, Shape, angle_diff, wrap};
use std::f32::consts::TAU;
use std::fmt::Write;

// Colors, as SGR codes that follow the terminal's theme.
const PLAIN: u8 = 39;
const DIM: u8 = 90;
const WORLD: u8 = 36;
const ENEMY: u8 = 91;
const SHOT: u8 = 93;
const GOOD: u8 = 92;

pub struct Canvas {
    pub columns: usize,
    pub rows: usize,
    dots: Vec<u8>,
    color: Vec<u8>,
    text: Vec<char>,
}

impl Canvas {
    pub fn new(columns: usize, rows: usize) -> Canvas {
        let cells = columns * rows;
        Canvas { columns, rows, dots: vec![0; cells], color: vec![PLAIN; cells], text: vec!['\0'; cells] }
    }

    fn width(&self) -> f32 {
        (self.columns * 2) as f32
    }

    fn height(&self) -> f32 {
        (self.rows * 4) as f32
    }

    fn clear(&mut self) {
        self.dots.fill(0);
        self.color.fill(PLAIN);
        self.text.fill('\0');
    }

    fn dot(&mut self, x: i32, y: i32, color: u8) {
        if x < 0 || y < 0 || x >= self.columns as i32 * 2 || y >= self.rows as i32 * 4 {
            return;
        }
        const BITS: [[u8; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];
        let cell = (y / 4) as usize * self.columns + (x / 2) as usize;
        self.dots[cell] |= BITS[(y % 4) as usize][(x % 2) as usize];
        self.color[cell] = color;
    }

    /// A line between two points in dots, clipped to the canvas.
    fn line(&mut self, mut a: (f32, f32), mut b: (f32, f32), color: u8) {
        // Liang-Barsky clipping.
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let (mut t0, mut t1) = (0.0f32, 1.0f32);
        let edges = [(-dx, a.0), (dx, self.width() - 1.0 - a.0), (-dy, a.1), (dy, self.height() - 1.0 - a.1)];
        for (p, q) in edges {
            if p == 0.0 {
                if q < 0.0 {
                    return;
                }
            } else if p < 0.0 {
                t0 = t0.max(q / p);
            } else {
                t1 = t1.min(q / p);
            }
        }
        if !(t0 <= t1) {
            return;
        }
        (a, b) = ((a.0 + dx * t0, a.1 + dy * t0), (a.0 + dx * t1, a.1 + dy * t1));
        let steps = (b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil().max(1.0);
        for i in 0..=steps as i32 {
            let t = i as f32 / steps;
            self.dot((a.0 + (b.0 - a.0) * t).round() as i32, (a.1 + (b.1 - a.1) * t).round() as i32, color);
        }
    }

    fn print(&mut self, column: usize, row: usize, text: &str, color: u8) {
        if row >= self.rows {
            return;
        }
        for (i, c) in text.chars().enumerate() {
            if column + i < self.columns {
                self.text[row * self.columns + column + i] = c;
                self.color[row * self.columns + column + i] = color;
            }
        }
    }

    fn print_centered(&mut self, row: usize, text: &str, color: u8) {
        self.print(self.columns.saturating_sub(text.chars().count()) / 2, row, text, color);
    }

    /// Writes the whole frame as text with escape codes.
    pub fn emit(&self, out: &mut String) {
        out.clear();
        out.push_str("\x1b[H");
        for row in 0..self.rows {
            let mut current = 0;
            for column in 0..self.columns {
                let cell = row * self.columns + column;
                let c = match (self.text[cell], self.dots[cell]) {
                    ('\0', 0) => ' ',
                    ('\0', dots) => char::from_u32(0x2800 + dots as u32).unwrap(),
                    (c, _) => c,
                };
                if c != ' ' && self.color[cell] != current {
                    current = self.color[cell];
                    let _ = write!(out, "\x1b[{current}m");
                }
                out.push(c);
            }
            out.push_str("\x1b[0m\x1b[K");
            if row + 1 < self.rows {
                out.push_str("\r\n");
            }
        }
    }
}

type Segment = [[f32; 3]; 2];

/// The edges of a box whose top may be smaller than its base, or shifted.
fn frustum(base: [f32; 4], y0: f32, top: [f32; 4], y1: f32, out: &mut Vec<Segment>) {
    let corners = |[x0, x1, z0, z1]: [f32; 4], y: f32| [[x0, y, z0], [x1, y, z0], [x1, y, z1], [x0, y, z1]];
    let (low, high) = (corners(base, y0), corners(top, y1));
    for i in 0..4 {
        out.push([low[i], low[(i + 1) % 4]]);
        out.push([high[i], high[(i + 1) % 4]]);
        out.push([low[i], high[i]]);
    }
}

pub struct Models {
    tank: Vec<Segment>,
    cube: Vec<Segment>,
    pyramid: Vec<Segment>,
    pylon: Vec<Segment>,
    shell: Vec<Segment>,
}

impl Models {
    pub fn new() -> Models {
        // Models face +z and stand on y = 0.
        let mut tank = Vec::new();
        frustum([-1.7, 1.7, -2.8, 2.8], 0.0, [-1.7, 1.7, -3.0, 3.3], 0.9, &mut tank);
        frustum([-1.3, 1.3, -2.2, 1.6], 0.9, [-0.9, 0.9, -1.8, 0.6], 1.7, &mut tank);
        tank.push([[0.0, 1.35, 0.9], [0.0, 1.35, 4.2]]);
        tank.push([[-0.7, 1.7, -1.6], [-0.7, 3.0, -1.6]]);

        let mut cube = Vec::new();
        frustum([-2.4, 2.4, -2.4, 2.4], 0.0, [-2.4, 2.4, -2.4, 2.4], 4.8, &mut cube);

        let mut pyramid = Vec::new();
        frustum([-3.0, 3.0, -3.0, 3.0], 0.0, [0.0, 0.0, 0.0, 0.0], 5.5, &mut pyramid);

        let mut pylon = Vec::new();
        frustum([-1.2, 1.2, -1.2, 1.2], 0.0, [-0.6, 0.6, -0.6, 0.6], 10.0, &mut pylon);
        pylon.push([[-0.9, 5.0, -0.9], [0.9, 5.0, 0.9]]);
        pylon.push([[0.9, 5.0, -0.9], [-0.9, 5.0, 0.9]]);

        let shell = vec![
            [[-0.4, 1.35, 0.0], [0.4, 1.35, 0.0]],
            [[0.0, 0.95, 0.0], [0.0, 1.75, 0.0]],
            [[0.0, 1.35, -0.6], [0.0, 1.35, 0.6]],
        ];
        Models { tank, cube, pyramid, pylon, shell }
    }
}

/// The player's eye. Points are given relative to the player, before turning.
struct Camera {
    sin: f32,
    cos: f32,
    focal: f32,
    center: (f32, f32),
}

const EYE: f32 = 1.7;
const NEAR: f32 = 0.4;

impl Camera {
    /// Turns a point relative to the player into (right, up, ahead).
    fn view(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        [x * self.cos - z * self.sin, y - EYE, x * self.sin + z * self.cos]
    }

    fn screen(&self, [x, y, z]: [f32; 3]) -> (f32, f32) {
        (self.center.0 + x / z * self.focal, self.center.1 - y / z * self.focal)
    }

    fn line(&self, canvas: &mut Canvas, a: [f32; 3], b: [f32; 3], color: u8) {
        let (mut a, mut b) = (self.view(a), self.view(b));
        if a[2] < NEAR && b[2] < NEAR {
            return;
        }
        // Cut the line where it passes behind the eye.
        if a[2] < NEAR {
            std::mem::swap(&mut a, &mut b);
        }
        if b[2] < NEAR {
            let t = (a[2] - NEAR) / (a[2] - b[2]);
            b = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, NEAR];
        }
        canvas.line(self.screen(a), self.screen(b), color);
    }

    /// Draws a model at a place relative to the player, turned to `heading`.
    fn model(&self, canvas: &mut Canvas, model: &[Segment], x: f32, z: f32, heading: f32, color: u8) {
        if x.hypot(z) > 190.0 || self.view([x, 0.0, z])[2] < -12.0 {
            return;
        }
        let (sin, cos) = heading.sin_cos();
        let place = |[lx, y, lz]: [f32; 3]| [x + lx * cos + lz * sin, y, z - lx * sin + lz * cos];
        for [a, b] in model {
            self.line(canvas, place(*a), place(*b), color);
        }
    }
}

/// A fixed number in 0..1 for a pair of integers.
fn hash(a: i32, b: i32) -> f32 {
    let mut h = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    (h & 0xFFFF) as f32 / 65536.0
}

pub fn render(canvas: &mut Canvas, game: &Game, models: &Models, paused: bool) {
    canvas.clear();
    let (width, height) = (canvas.width(), canvas.height());
    let p = game.player;
    let (sin, cos) = p.heading.sin_cos();
    let camera = Camera { sin, cos, focal: width, center: (width / 2.0, height / 2.0) };
    let (cx, cy) = camera.center;

    // The sky: a far ridge and a few stars, placed by compass bearing.
    let bearing_x = |bearing: f32| {
        let off = angle_diff(bearing, p.heading);
        (off.abs() < 1.2).then(|| cx + off.tan() * camera.focal)
    };
    let ridge = |i: i32| height * 0.02 + hash(i.rem_euclid(72), 5).powi(2) * height * 0.12;
    for i in 0..72 {
        let (a, b) = (bearing_x(i as f32 * TAU / 72.0), bearing_x((i + 1) as f32 * TAU / 72.0));
        if let (Some(a), Some(b)) = (a, b) {
            canvas.line((a, cy - ridge(i)), (b, cy - ridge(i + 1)), DIM);
        }
    }
    for i in 0..60 {
        if let Some(x) = bearing_x(hash(i, 1) * TAU) {
            canvas.dot(x as i32, (cy * (0.05 + hash(i, 2) * 0.6)) as i32, DIM);
        }
    }
    canvas.line((0.0, cy), (width - 1.0, cy), DIM);

    // Specks on the ground, so that driving shows.
    const GRID: f32 = 16.0;
    let cells = (crate::game::WORLD / GRID) as i32;
    let (gx, gz) = ((p.x / GRID).floor() as i32, (p.z / GRID).floor() as i32);
    for i in gx - 7..=gx + 7 {
        for j in gz - 7..=gz + 7 {
            let (hi, hj) = (i.rem_euclid(cells), j.rem_euclid(cells));
            let x = (i as f32 + hash(hi, hj)) * GRID - p.x;
            let z = (j as f32 + hash(hj, hi + 99)) * GRID - p.z;
            let v = camera.view([x, 0.0, z]);
            if v[2] > 1.0 {
                let (sx, sy) = camera.screen(v);
                canvas.dot(sx as i32, sy as i32, DIM);
            }
        }
    }

    for o in &game.obstacles {
        let model = match o.shape {
            Shape::Cube => &models.cube,
            Shape::Pyramid => &models.pyramid,
            Shape::Pylon => &models.pylon,
        };
        camera.model(canvas, model, wrap(o.x - p.x), wrap(o.z - p.z), 0.0, WORLD);
    }
    for d in &game.debris {
        let (x, z) = (wrap(d.pos[0] - p.x), wrap(d.pos[2] - p.z));
        let a = [x - d.half[0], (d.pos[1] - d.half[1]).max(0.0), z - d.half[2]];
        let b = [x + d.half[0], (d.pos[1] + d.half[1]).max(0.0), z + d.half[2]];
        camera.line(canvas, a, b, if d.ttl > 0.8 { SHOT } else { ENEMY });
    }
    for s in &game.shells {
        camera.model(canvas, &models.shell, wrap(s.x - p.x), wrap(s.z - p.z), 0.0, if s.mine { SHOT } else { ENEMY });
    }

    // The enemy, and where it is.
    let mut aimed = false;
    let mut callout = String::new();
    if let Some(e) = &game.enemy {
        let (x, z) = (wrap(e.tank.x - p.x), wrap(e.tank.z - p.z));
        camera.model(canvas, &models.tank, x, z, e.tank.heading, ENEMY);
        let distance = x.hypot(z);
        let off = angle_diff(x.atan2(z), p.heading);
        aimed = off.abs() < (3.0 / distance).min(0.3);
        let side = match off {
            o if o.abs() < 0.45 => "AHEAD",
            o if o.abs() > 2.3 => "BEHIND",
            o if o < 0.0 => "◀ LEFT",
            _ => "RIGHT ▶",
        };
        let _ = write!(callout, "ENEMY {side}  {distance:.0}m");

        // The scope, top right: the player is the middle and up is ahead.
        let (rx, ry, radius) = (width - 22.0, 24.0, 16.0);
        for i in 0..40 {
            let a = i as f32 * TAU / 40.0;
            canvas.dot((rx + a.sin() * radius) as i32, (ry - a.cos() * radius) as i32, DIM);
        }
        canvas.line((rx, ry - radius), (rx, ry - radius + 4.0), DIM);
        let r = (distance / 180.0).min(1.0) * (radius - 2.0);
        let (ex, ey) = ((rx + off.sin() * r) as i32, (ry - off.cos() * r) as i32);
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            canvas.dot(ex + dx, ey + dy, ENEMY);
        }
    }

    // The sight.
    let sight = if aimed { ENEMY } else { PLAIN };
    for (from, to) in [(-9.0, -3.0), (3.0, 9.0)] {
        canvas.line((cx + from, cy), (cx + to, cy), sight);
        canvas.line((cx, cy + from * 0.7), (cx, cy + to * 0.7), sight);
    }

    // Cracks across the view after a hit.
    if game.flash > 0.0 {
        for i in 0..5 {
            let mut at = (cx + (hash(i, 40) - 0.5) * 20.0, cy + (hash(i, 41) - 0.5) * 10.0);
            let angle = hash(i, 42) * TAU;
            for k in 0..6 {
                let bend = angle + (hash(i, 50 + k) - 0.5) * 1.4;
                let next = (at.0 + bend.cos() * width * 0.09, at.1 + bend.sin() * width * 0.09);
                canvas.line(at, next, ENEMY);
                at = next;
            }
        }
    }

    let lives = "▲ ".repeat(game.lives as usize);
    canvas.print(1, 0, &format!("WIRETANK   score {}   {}", game.score, lives), GOOD);
    let column = canvas.columns.saturating_sub(callout.chars().count() + 24);
    canvas.print(column, 0, &callout, ENEMY);
    let last = canvas.rows.saturating_sub(1);
    canvas.print(1, last, "W/S drive   A/D turn   SPACE fire   P pause   Q quit", DIM);
    if game.reload > 0.0 && !game.over {
        canvas.print_centered(last.saturating_sub(2), "LOADING", SHOT);
    }
    if game.over {
        canvas.print_centered(canvas.rows / 2 - 2, "  TANK DESTROYED  ", ENEMY);
        canvas.print_centered(canvas.rows / 2 + 2, &format!("  score {}   R restart   Q quit  ", game.score), PLAIN);
    } else if paused {
        canvas.print_centered(canvas.rows / 2 - 2, "  PAUSED  ", SHOT);
    } else if game.shielded > 0.0 {
        canvas.print_centered(canvas.rows / 2 + 3, "HIT! shields up", ENEMY);
    }
}
