//! The planet's surface: its shape, its colors, and what stands on it.
//! Everything comes from arithmetic on the position, so the land goes on for ever
//! and is the same every time.

use crate::palette::{self, Palette};
use crate::raster::{Frame, Rgb, Turn, Vec3, View, mix};

/// The size of one square of ground.
pub const SQUARE: f32 = 8.0;
/// How many squares away the ground is drawn. The fog ends there.
pub const REACH: i32 = 44;
pub const SEA: f32 = 4.0;
pub const CEILING: f32 = 125.0;

/// A fixed number in 0..1 for a pair of integers.
pub fn hash(a: i32, b: i32, salt: u32) -> f32 {
    let mut h = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA77) ^ salt.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h & 0xFF_FFFF) as f32 / 16_777_216.0
}

/// Smooth noise in 0..1.
fn noise(x: f32, z: f32) -> f32 {
    let (xi, zi) = (x.floor(), z.floor());
    let (fx, fz) = (x - xi, z - zi);
    let (sx, sz) = (fx * fx * (3.0 - 2.0 * fx), fz * fz * (3.0 - 2.0 * fz));
    let (i, j) = (xi as i32, zi as i32);
    let near = hash(i, j, 1) + (hash(i + 1, j, 1) - hash(i, j, 1)) * sx;
    let far = hash(i, j + 1, 1) + (hash(i + 1, j + 1, 1) - hash(i, j + 1, 1)) * sx;
    near + (far - near) * sz
}

/// The height of the land, before the sea fills the low places.
fn land(x: f32, z: f32) -> f32 {
    let rough = 0.60 * noise(x / 120.0, z / 120.0) + 0.29 * noise(x / 41.0 + 9.2, z / 41.0 - 4.1) + 0.11 * noise(x / 14.0, z / 14.0);
    // Below a floor it is sea. Raising the rest to a power flattens the valleys and sharpens the peaks.
    ((rough - 0.2).max(0.0) / 0.8).powf(1.7) * 100.0
}

/// The height of the surface: land or sea.
pub fn height(x: f32, z: f32) -> f32 {
    land(x, z).max(SEA)
}

/// The height of the surface as it is drawn: flat triangles between the corners of the squares.
pub fn drawn_height(x: f32, z: f32) -> f32 {
    let (i, j) = ((x / SQUARE).floor(), (z / SQUARE).floor());
    let (fx, fz) = (x / SQUARE - i, z / SQUARE - j);
    let corner = |di: f32, dj: f32| height((i + di) * SQUARE, (j + dj) * SQUARE);
    let (h00, h11) = (corner(0.0, 0.0), corner(1.0, 1.0));
    // The same split into two triangles as `draw` makes.
    if fx >= fz {
        let h10 = corner(1.0, 0.0);
        h00 + (h10 - h00) * fx + (h11 - h10) * fz
    } else {
        let h01 = corner(0.0, 1.0);
        h00 + (h11 - h01) * fx + (h01 - h00) * fz
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Tower,
    Pyramid,
}

/// Something that stands on the ground.
pub struct Thing {
    pub kind: Kind,
    pub x: f32,
    pub z: f32,
    pub ground: f32,
    pub tall: f32,
    /// Half its width.
    pub half: f32,
}

/// Things stand on a coarser grid of plots, at most one a plot.
pub const PLOT: f32 = 30.0;

pub fn thing(i: i32, j: i32) -> Option<Thing> {
    if hash(i, j, 7) > 0.16 {
        return None;
    }
    let x = (i as f32 + 0.2 + 0.6 * hash(i, j, 8)) * PLOT;
    let z = (j as f32 + 0.2 + 0.6 * hash(i, j, 9)) * PLOT;
    let ground = land(x, z);
    if ground < SEA + 0.5 || ground > 45.0 {
        return None;
    }
    Some(if hash(i, j, 10) < 0.55 {
        Thing { kind: Kind::Tower, x, z, ground, tall: 12.0 + 22.0 * hash(i, j, 11), half: 1.6 }
    } else {
        Thing { kind: Kind::Pyramid, x, z, ground, tall: 9.0 + 7.0 * hash(i, j, 11), half: 5.0 }
    })
}

/// Half the width of a turret's base.
pub const TURRET_HALF: f32 = 3.5;
/// Turrets have a coarser grid of their own, at most one a plot.
pub const TURRET_PLOT: f32 = 90.0;
/// The most the ground may differ in height under a turret.
const TURRET_SLOPE: f32 = 2.5;

/// Where the turret of a plot stands, on the ground, if the plot has one.
pub fn turret(i: i32, j: i32) -> Option<Vec3> {
    if hash(i, j, 20) > 0.9 {
        return None;
    }
    let x = (i as f32 + 0.1 + 0.8 * hash(i, j, 21)) * TURRET_PLOT;
    let z = (j as f32 + 0.1 + 0.8 * hash(i, j, 22)) * TURRET_PLOT;
    let ground = drawn_height(x, z);
    // Dry, fairly level ground under the whole base, and not up on a peak.
    let (mut low, mut high) = (ground, ground);
    for (dx, dz) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let corner = drawn_height(x + dx * TURRET_HALF, z + dz * TURRET_HALF);
        (low, high) = (low.min(corner), high.max(corner));
    }
    if low < SEA + 0.5 || high > 45.0 || high - low > TURRET_SLOPE {
        return None;
    }
    // Clear of towers and pyramids, with room for the barrel to turn.
    let (a, b) = ((x / PLOT).floor() as i32, (z / PLOT).floor() as i32);
    let crowded = (a - 1..=a + 1).flat_map(|a| (b - 1..=b + 1).filter_map(move |b| thing(a, b))).any(|t| {
        let room = t.half + TURRET_HALF + 4.0;
        (t.x - x).abs() < room && (t.z - z).abs() < room
    });
    if crowded { None } else { Some([x, ground, z]) }
}

/// Whether a point is inside the ground or inside something standing on it.
pub fn solid(p: Vec3) -> bool {
    if p[1] < drawn_height(p[0], p[2]) + 0.6 {
        return true;
    }
    let (i, j) = ((p[0] / PLOT).floor() as i32, (p[2] / PLOT).floor() as i32);
    (i - 1..=i + 1).flat_map(|a| (j - 1..=j + 1).filter_map(move |b| thing(a, b))).any(|t| {
        let up = (p[1] - t.ground) / t.tall;
        // A pyramid narrows to nothing at its top.
        let half = t.half * if t.kind == Kind::Pyramid { 1.0 - up } else { 1.0 } + 0.8;
        (0.0..1.0).contains(&up) && (p[0] - t.x).abs() < half && (p[2] - t.z).abs() < half
    })
}

fn ground_color(palette: &Palette, level: f32, light_square: bool) -> Rgb {
    let named = &palette.named;
    let color = if level <= SEA + 0.01 {
        named[palette::BLUE]
    } else if level < 12.0 {
        named[palette::GREEN]
    } else if level < 28.0 {
        mix(named[palette::YELLOW], named[palette::GREEN], 0.35)
    } else if level < 50.0 {
        mix(named[palette::GREY], named[palette::YELLOW], 0.3)
    } else {
        named[palette::WHITE]
    };
    // A faint checkerboard, so the ground is seen to move.
    if light_square { mix(color, palette.foreground, 0.10) } else { mix(color, palette.background, 0.10) }
}

/// The sides and top of a box whose top may be narrower than its base.
pub fn block(half: f32, top_half: f32, tall: f32, side: Rgb, roof: Rgb, out: &mut Vec<([Vec3; 3], Rgb)>) {
    let ring = |h: f32, y: f32| [[-h, y, -h], [h, y, -h], [h, y, h], [-h, y, h]];
    let (low, high) = (ring(half, 0.0), ring(top_half, tall));
    for i in 0..4 {
        let k = (i + 1) % 4;
        out.push(([low[i], low[k], high[k]], side));
        if top_half > 0.0 {
            out.push(([low[i], high[k], high[i]], side));
        }
    }
    if top_half > 0.0 {
        out.push(([high[0], high[1], high[2]], roof));
        out.push(([high[0], high[2], high[3]], roof));
    }
}

/// Draws the ground and what stands on it, around the eye.
pub fn draw(frame: &mut Frame, view: &View, palette: &Palette) {
    let (ci, cj) = ((view.eye[0] / SQUARE).floor() as i32, (view.eye[2] / SQUARE).floor() as i32);
    let side = (REACH * 2 + 2) as usize;
    let mut heights = vec![0.0f32; side * side];
    for a in 0..side {
        for b in 0..side {
            heights[a * side + b] = height((ci - REACH + a as i32) as f32 * SQUARE, (cj - REACH + b as i32) as f32 * SQUARE);
        }
    }
    let ahead = view.turn.ahead();
    let reach = REACH as f32 * SQUARE;
    for a in 0..side - 1 {
        for b in 0..side - 1 {
            let (i, j) = (ci - REACH + a as i32, cj - REACH + b as i32);
            let (x, z) = (i as f32 * SQUARE, j as f32 * SQUARE);
            let (dx, dz) = (x + SQUARE / 2.0 - view.eye[0], z + SQUARE / 2.0 - view.eye[2]);
            // Skip what is too far, or well behind the eye.
            if dx * dx + dz * dz > reach * reach || dx * ahead[0] + dz * ahead[2] < -SQUARE * 3.0 - view.eye[1] {
                continue;
            }
            let h = |da: usize, db: usize| heights[(a + da) * side + b + db];
            let (p00, p10) = ([x, h(0, 0), z], [x + SQUARE, h(1, 0), z]);
            let (p01, p11) = ([x, h(0, 1), z + SQUARE], [x + SQUARE, h(1, 1), z + SQUARE]);
            let level = (h(0, 0) + h(1, 0) + h(0, 1) + h(1, 1)) / 4.0;
            let color = ground_color(palette, level, (i + j) & 1 == 0);
            view.triangle(frame, [p00, p10, p11], color);
            view.triangle(frame, [p00, p11, p01], color);
        }
    }

    let named = &palette.named;
    let (pi, pj) = ((view.eye[0] / PLOT).floor() as i32, (view.eye[2] / PLOT).floor() as i32);
    let plots = (reach / PLOT).ceil() as i32;
    let mut model = Vec::new();
    for i in pi - plots..=pi + plots {
        for j in pj - plots..=pj + plots {
            let Some(t) = thing(i, j) else { continue };
            let (dx, dz) = (t.x - view.eye[0], t.z - view.eye[2]);
            if dx * dx + dz * dz > reach * reach {
                continue;
            }
            model.clear();
            match t.kind {
                Kind::Tower => block(t.half, t.half * 0.7, t.tall, named[palette::MAGENTA], named[palette::RED], &mut model),
                Kind::Pyramid => block(t.half, 0.0, t.tall, named[palette::RED], named[palette::RED], &mut model),
            }
            // Sink the base a little, so it meets sloping ground.
            view.model(frame, &model, [t.x, t.ground - 2.0, t.z], Turn::default());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_land_has_sea_plains_and_peaks() {
        let mut levels = Vec::new();
        for i in 0..80 {
            for j in 0..80 {
                levels.push(height(i as f32 * 23.0, j as f32 * 23.0));
            }
        }
        let share = |low: f32, high: f32| levels.iter().filter(|h| (low..high).contains(*h)).count() as f32 / levels.len() as f32;
        assert!(share(0.0, SEA + 0.01) > 0.03, "sea {}", share(0.0, SEA + 0.01));
        assert!(share(SEA + 0.01, 28.0) > 0.35);
        assert!(share(28.0, 200.0) > 0.08, "high {}", share(28.0, 200.0));
        assert!(levels.iter().all(|h| *h < CEILING - 20.0), "max {:?}", levels.iter().cloned().fold(0.0, f32::max));
    }

    #[test]
    fn the_drawn_ground_meets_the_corners_and_is_solid_below() {
        for (i, j) in [(0, 0), (5, -3), (-40, 17)] {
            let (x, z) = (i as f32 * SQUARE, j as f32 * SQUARE);
            assert!((drawn_height(x, z) - height(x, z)).abs() < 1e-3);
            assert!(solid([x + 1.0, drawn_height(x + 1.0, z + 2.0) - 1.0, z + 2.0]));
            assert!(!solid([x + 1.0, CEILING, z + 2.0]));
        }
    }

    #[test]
    fn turrets_are_always_in_the_same_dry_level_and_open_places() {
        let mut found = 0;
        for i in -40..40 {
            for j in -40..40 {
                let place = turret(i, j);
                assert_eq!(place, turret(i, j));
                let Some([x, ground, z]) = place else { continue };
                found += 1;
                assert_eq!(((x / TURRET_PLOT).floor() as i32, (z / TURRET_PLOT).floor() as i32), (i, j));
                // Look over the whole base, and a little up from the ground.
                for k in 0..64 {
                    let (px, pz) = (x + (k % 8) as f32 - 3.5, z + (k / 8) as f32 - 3.5);
                    let here = drawn_height(px, pz);
                    assert!(here > SEA + 0.1 && here < 47.0, "at {px} {pz}: {here}");
                    assert!((here - ground).abs() < 4.0, "steep at {px} {pz}");
                    assert!(!solid([px, here.max(ground) + 1.5, pz]), "inside something at {px} {pz}");
                }
            }
        }
        assert!((700..2000).contains(&found), "{found} turrets in 6400 plots");
        // Worked out by an earlier run: a change here moves every turret in the game.
        let first = (0..).find_map(|i| turret(i, 0)).unwrap();
        assert!((first[0] - 567.355).abs() < 0.01 && (first[2] - 15.018).abs() < 0.01, "{first:?}");
    }

    #[test]
    fn things_are_common_enough_and_solid() {
        let mut found = 0;
        for i in -30..30 {
            for j in -30..30 {
                if let Some(t) = thing(i, j) {
                    found += 1;
                    assert!(solid([t.x, t.ground + t.tall * 0.3, t.z]));
                    assert!(!solid([t.x, t.ground + t.tall + 20.0, t.z]) || height(t.x, t.z) > t.ground + t.tall);
                }
            }
        }
        assert!((60..500).contains(&found), "{found} things in 3600 plots");
    }
}
