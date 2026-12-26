//! Polybash: a fist fight between two figures made of flat-shaded blocks.
//!
//! No blow is a canned animation: fists and feet are weights that get pushed (see fight.rs),
//! and the bodies drawn here are simply hung on wherever the physics has put them.
//! Plain Rust and the standard library, in a window of its own.

mod audio;
mod fight;
mod gamepad;
mod input;
// These two are the same files as Undermine's, which uses more of them.
#[allow(dead_code)]
mod palette;
#[allow(dead_code)]
mod raster;
mod window;

use audio::{Audio, Noise};
use fight::{Blow, Controls, Event, Fight, Fighter, How, STYLES, Stage, Style, length, scale};
use gamepad::{Pad, button};
use input::{Input, key};
use palette::Palette;
use raster::{Fog, Frame, Rgb, Turn, Vec3, View, add, cross, dot, mix, sub, unit};
use std::time::{Duration, Instant};
use window::Window;

type Model = Vec<([Vec3; 3], Rgb)>;

/// A rounded bar from `a` to `b` with `sides` flat faces: `across` says which way its width
/// runs, and its half width and half depth are given at each end. The ends are closed.
fn bar(a: Vec3, b: Vec3, across: Vec3, at_a: (f32, f32), at_b: (f32, f32), sides: usize, color: Rgb, out: &mut Model) {
    let along = unit(sub(b, a));
    let wide = sub(across, scale(along, dot(across, along)));
    let wide = if length(wide) < 1e-4 { unit(cross(along, [0.3, 1.0, 0.2])) } else { unit(wide) };
    let deep = cross(along, wide);
    let ring = |middle: Vec3, (w, d): (f32, f32)| -> Vec<Vec3> {
        (0..sides)
            .map(|k| {
                // Turned half a face, so a four-sided bar has flat sides and not edges facing out.
                let (sin, cos) = ((k as f32 + 0.5) / sides as f32 * std::f32::consts::TAU).sin_cos();
                add(middle, add(scale(wide, w * cos), scale(deep, d * sin)))
            })
            .collect()
    };
    let (low, high) = (ring(a, at_a), ring(b, at_b));
    for i in 0..sides {
        let k = (i + 1) % sides;
        out.push(([low[i], low[k], high[k]], color));
        out.push(([low[i], high[k], high[i]], color));
        out.push(([a, low[k], low[i]], color));
        out.push(([b, high[i], high[k]], color));
    }
}

/// A limb with some shape to it: from `a` to `b`, swelling to `thick` part of the way along.
fn muscle(a: Vec3, b: Vec3, across: Vec3, ends: (f32, f32), thick: f32, part: f32, color: Rgb, out: &mut Model) {
    let middle = add(a, scale(sub(b, a), part));
    bar(a, middle, across, (ends.0, ends.0), (thick, thick), 6, color, out);
    bar(middle, b, across, (thick, thick), (ends.1, ends.1), 6, color, out);
}

/// How a fighter looks: its colors, and how broad it is.
struct Look {
    /// What covers the chest, the legs, the hands and the feet, and the colors of skin and hair.
    top: Rgb,
    legs: Rgb,
    hands: Rgb,
    feet: Rgb,
    skin: Rgb,
    hair: Rgb,
    /// A stripe: the belt, the waistband, the strap.
    trim: Rgb,
    /// How broad the shoulders and how thick the limbs are, 1 for an ordinary build.
    build: f32,
    /// How big the gloves are.
    glove: f32,
}

fn look(palette: &Palette, style: Style, who: usize) -> Look {
    let named = &palette.named;
    // Each side has its own color, so two of a kind can be told apart.
    let (own, bright) = if who == 0 { (named[palette::BLUE], named[palette::BLUE + 8]) } else { (named[palette::RED], named[palette::RED + 8]) };
    let skin = mix(named[palette::YELLOW + 8], palette.foreground, 0.45);
    let dark = mix(palette.background, [0; 3], 0.35);
    match style {
        // A loose jacket and trousers in the side's color, a dark belt, bare hands and feet.
        Style::Kicker => Look { top: mix(palette.foreground, bright, 0.25), legs: mix(palette.foreground, bright, 0.25), hands: skin, feet: skin, skin, hair: dark, trim: bright, build: 1.0, glove: 0.065 },
        // Bare to the waist, shorts and big gloves in the side's color.
        Style::Boxer => Look { top: skin, legs: bright, hands: bright, feet: dark, skin, hair: mix(named[palette::YELLOW], dark, 0.6), trim: palette.foreground, build: 1.08, glove: 0.095 },
        // Broad, in dull plate with the side's color at the waist.
        Style::Hammer => Look { top: mix(named[palette::GREY], palette.foreground, 0.35), legs: mix(own, dark, 0.45), hands: dark, feet: dark, skin, hair: mix(named[palette::GREY], palette.foreground, 0.6), trim: bright, build: 1.22, glove: 0.07 },
    }
}

/// The body of a fighter, hung on where the fight has put its parts.
fn body(fighter: &Fighter, look: &Look, palette: &Palette, out: &mut Model) {
    let joints = fighter.joints();
    let (elbows, knees) = fighter.bends(&joints);
    // A fighter who has just been hit flashes pale.
    let hurt = (fighter.stun * 3.0).min(0.35);
    let shade = |color: Rgb| mix(color, palette.foreground, hurt);
    let build = look.build;
    let across = unit(sub(joints.shoulders[1], joints.shoulders[0]));
    let up = |by: f32| add(joints.pelvis, scale(joints.spine, by));

    // The trunk: hips, a narrower waist, a broad chest, and the slope up to the neck. The
    // hips keep square to the feet while the chest turns with the shoulders.
    let (hip_w, waist_w, chest_w) = (0.155 * build, 0.125 * build, 0.21 * build);
    bar(up(-0.1), up(0.05), joints.right, (hip_w * 0.9, 0.1), (hip_w, 0.105), 8, shade(look.legs), out);
    bar(up(0.05), up(0.1), joints.right, (hip_w + 0.008, 0.11), (waist_w + 0.012, 0.1), 8, shade(look.trim), out);
    let half = unit(add(joints.right, across));
    bar(up(0.1), up(0.24), half, (waist_w + 0.004, 0.092), (waist_w + 0.03, 0.1), 8, shade(look.top), out);
    bar(up(0.24), up(0.42), across, (waist_w + 0.03, 0.1), (chest_w, 0.118 * build), 8, shade(look.top), out);
    bar(up(0.42), up(0.5), across, (chest_w, 0.118 * build), (0.1 * build, 0.08), 8, shade(look.top), out);
    // Neck, jaw, skull, and hair on top.
    bar(up(0.49), up(0.57), across, (0.05, 0.05), (0.048, 0.05), 6, shade(look.skin), out);
    bar(up(0.56), up(0.63), across, (0.062, 0.07), (0.088, 0.098), 8, shade(look.skin), out);
    bar(up(0.63), up(0.73), across, (0.088, 0.098), (0.092, 0.102), 8, shade(look.skin), out);
    bar(up(0.72), up(0.8), across, (0.096, 0.106), (0.06, 0.07), 8, shade(look.hair), out);
    // A dark band across the eyes says which way the head faces.
    let face = add(up(0.675), scale(joints.forward, 0.085));
    bar(sub(face, scale(across, 0.065)), add(face, scale(across, 0.065)), joints.spine, (0.014, 0.02), (0.014, 0.02), 4, shade(mix(look.hair, [0; 3], 0.4)), out);

    for side in 0..2 {
        let hand = fighter.grip(&joints, side);
        let shoulder = joints.shoulders[side];
        // A round shoulder, an upper arm and a forearm with some muscle, and a glove.
        bar(sub(shoulder, scale(joints.spine, 0.06)), add(shoulder, scale(joints.spine, 0.06)), across, (0.075 * build, 0.075 * build), (0.05 * build, 0.05 * build), 6, shade(look.top), out);
        muscle(shoulder, elbows[side], joints.forward, (0.06 * build, 0.046 * build), 0.068 * build, 0.4, shade(look.top), out);
        muscle(elbows[side], hand, joints.forward, (0.046 * build, 0.036 * build), 0.056 * build, 0.3, shade(look.skin), out);
        let reach = unit(sub(hand, elbows[side]));
        let glove = look.glove;
        bar(sub(hand, scale(reach, glove * 0.7)), add(hand, scale(reach, glove * 0.5)), joints.spine, (glove * 0.85, glove * 0.85), (glove, glove), 6, shade(look.hands), out);
        bar(add(hand, scale(reach, glove * 0.5)), add(hand, scale(reach, glove * 1.1)), joints.spine, (glove, glove), (glove * 0.6, glove * 0.6), 6, shade(look.hands), out);

        let foot = fighter.feet[side].at;
        let ankle = add(foot, [0.0, 0.06, 0.0]);
        let hip = joints.hips[side];
        // A thick thigh, a calf, and a shoe that points the way the shin leans.
        muscle(hip, knees[side], joints.right, (0.088 * build, 0.062 * build), 0.094 * build, 0.3, shade(look.legs), out);
        muscle(knees[side], ankle, joints.right, (0.058 * build, 0.04 * build), 0.068 * build, 0.3, shade(if fighter.style == Style::Boxer { look.skin } else { look.legs }), out);
        let shin = sub(ankle, knees[side]);
        let toes = unit(add(joints.forward, [shin[0] * 0.5, 0.0, shin[2] * 0.5]));
        bar(sub(ankle, scale(toes, 0.075)), add(ankle, scale(toes, 0.06)), joints.right, (0.05, 0.05), (0.056, 0.045), 6, shade(look.feet), out);
        bar(add(ankle, scale(toes, 0.06)), add(ankle, scale(toes, 0.18)), joints.right, (0.056, 0.045), (0.04, 0.025), 6, shade(look.feet), out);
    }

    if fighter.style == Style::Hammer {
        // The hammer: a shaft from below the hand to the head, and a heavy block across it.
        let (hand, head) = (fighter.grip(&joints, 1), fighter.hands[1].at);
        let along = unit(sub(head, hand));
        bar(sub(hand, scale(along, 0.12)), head, across, (0.02, 0.02), (0.02, 0.02), 6, shade(mix(palette.named[palette::YELLOW], palette.background, 0.4)), out);
        let cross_way = unit(cross(along, joints.right));
        let iron = shade(mix(palette.named[palette::GREY], palette.foreground, 0.55));
        bar(sub(head, scale(cross_way, 0.14)), add(head, scale(cross_way, 0.14)), along, (0.08, 0.08), (0.08, 0.08), 4, iron, out);
    }
}

fn sky(palette: &Palette) -> Rgb {
    mix(palette.background, palette.named[palette::MAGENTA], 0.14)
}

/// The ring: a raised square of tiles with a post at each corner, on a dark floor, with
/// tall blocks standing around it in the distance.
fn arena(palette: &Palette) -> Model {
    let named = &palette.named;
    let mut out = Model::new();
    let ring = fight::RING;
    let (light, dark) = (mix(named[palette::GREEN], palette.foreground, 0.25), mix(named[palette::GREEN], palette.background, 0.45));
    let tiles = 8;
    let tile = ring * 2.0 / tiles as f32;
    for i in 0..tiles {
        for j in 0..tiles {
            let (x, z) = (-ring + i as f32 * tile, -ring + j as f32 * tile);
            let color = if (i + j) % 2 == 0 { light } else { dark };
            out.push(([[x, 0.0, z], [x + tile, 0.0, z], [x + tile, 0.0, z + tile]], color));
            out.push(([[x, 0.0, z], [x + tile, 0.0, z + tile], [x, 0.0, z + tile]], color));
        }
    }
    // The platform under the tiles, and the floor far below and around.
    let edge = mix(named[palette::YELLOW], palette.background, 0.3);
    bar([0.0, -0.5, 0.0], [0.0, -0.004, 0.0], [1.0, 0.0, 0.0], (ring + 0.25, ring + 0.25), (ring + 0.02, ring + 0.02), 4, edge, &mut out);
    let floor = mix(palette.background, named[palette::BLUE], 0.18);
    for (i, j) in (0..64).map(|n| (n / 8, n % 8)) {
        let (x, z) = (-40.0 + i as f32 * 10.0, -40.0 + j as f32 * 10.0);
        let color = if (i + j) % 2 == 0 { floor } else { mix(floor, palette.background, 0.4) };
        out.push(([[x, -0.5, z], [x + 10.0, -0.5, z], [x + 10.0, -0.5, z + 10.0]], color));
        out.push(([[x, -0.5, z], [x + 10.0, -0.5, z + 10.0], [x, -0.5, z + 10.0]], color));
    }
    for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let foot = [x * (ring + 0.1), -0.5, z * (ring + 0.1)];
        bar(foot, add(foot, [0.0, 1.5, 0.0]), [1.0, 0.0, 0.0], (0.09, 0.09), (0.07, 0.07), 4, named[palette::RED + 8], &mut out);
    }
    for n in 0..14 {
        let angle = n as f32 / 14.0 * std::f32::consts::TAU + 0.2;
        let (far, tall) = (17.0 + (n * 7 % 5) as f32 * 2.5, 5.0 + (n * 5 % 7) as f32 * 1.6);
        let foot = [angle.sin() * far, -0.5, angle.cos() * far];
        let color = mix([named[palette::MAGENTA], named[palette::BLUE], named[palette::CYAN]][n % 3], palette.background, 0.5);
        bar(foot, add(foot, [0.0, tall, 0.0]), [angle.cos(), 0.0, -angle.sin()], (1.3, 1.3), (1.0, 1.0), 4, color, &mut out);
    }
    out
}

/// Where the camera stands: side on to the two fighters, turning with them.
struct Camera {
    /// The way it looks, as an angle around the ring.
    angle: f32,
    middle: Vec3,
    back: f32,
}

impl Camera {
    fn new(fight: &Fight) -> Camera {
        let mut camera = Camera { angle: 0.0, middle: [0.0; 3], back: 4.5 };
        camera.follow(fight, 10.0);
        camera
    }

    fn follow(&mut self, fight: &Fight, dt: f32) {
        let (a, b) = (fight.fighters[0].at, fight.fighters[1].at);
        let gap = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
        // Look across the line between them, from whichever side is nearer to where it stands.
        let line = (b[0] - a[0]).atan2(b[1] - a[1]);
        let turn = |to: f32| (to - self.angle + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        let (one, other) = (turn(line + std::f32::consts::FRAC_PI_2), turn(line - std::f32::consts::FRAC_PI_2));
        let ease = (dt * 4.0).min(1.0);
        self.angle += if one.abs() <= other.abs() { one } else { other } * ease;
        let middle = [(a[0] + b[0]) / 2.0, 0.95, (a[1] + b[1]) / 2.0];
        for axis in 0..3 {
            self.middle[axis] += (middle[axis] - self.middle[axis]) * ease;
        }
        self.back += (3.0 + gap * 1.15 - self.back) * ease;
    }

    /// The way the camera looks, flat along the floor, and the way to its right.
    fn ways(&self) -> (Vec3, Vec3) {
        let (sin, cos) = self.angle.sin_cos();
        ([sin, 0.0, cos], [cos, 0.0, -sin])
    }

    fn view(&self, palette: &Palette) -> View {
        let (ahead, _) = self.ways();
        let eye = add(sub(self.middle, scale(ahead, self.back)), [0.0, 0.45, 0.0]);
        let look = unit(sub(self.middle, eye));
        let turn = Turn { yaw: look[0].atan2(look[2]), pitch: look[1].asin(), roll: 0.0 };
        View { eye, turn, sun: unit([0.35, 0.85, -0.4]), fog: Fog { color: sky(palette), start: 22.0, end: 60.0 } }
    }
}

/// How big the dots of the letters are, for a picture of this height.
fn letters(frame: &Frame) -> usize {
    (frame.height / 170).max(1)
}

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    /// Choosing one player or two, while two computers fight behind the words.
    Title,
    /// Choosing who fights: whether there are two players, and each side's pick.
    Choose { two: bool, picks: [usize; 2] },
    /// A match: whether the second fighter is a person, and whether it is paused.
    Match { two: bool, paused: bool },
}

/// The keys of one person at the keyboard: up, down, left, right, then punch, kick, strong
/// punch and strong kick.
type Keys = [u32; 8];
/// Alone: the left hand moves, the right hand fights.
const ALONE: Keys = [key::W, key::S, key::A, key::D, key::J, key::K, key::U, key::I];
/// Two at one keyboard, as far apart as it allows. Each moves with the outer hand and
/// fights with the inner one.
const FIRST: Keys = [key::W, key::S, key::A, key::D, key::G, key::H, key::T, key::Y];
const SECOND: Keys = [key::UP, key::DOWN, key::LEFT, key::RIGHT, key::SEMICOLON, key::APOSTROPHE, key::LEFT_BRACKET, key::RIGHT_BRACKET];

fn draw(frame: &mut Frame, fight: &Fight, camera: &Camera, screen: Screen, pad: bool, palette: &Palette, fps: f32) {
    let named = &palette.named;
    frame.clear(sky(palette));
    let view = camera.view(palette);
    let mut model = arena(palette);
    for (who, fighter) in fight.fighters.iter().enumerate() {
        // A flat dark patch on the floor under each, so they stand on it.
        if !fighter.out {
            let under = [fighter.at[0], 0.012, fighter.at[1]];
            let shadow = mix(named[palette::GREEN], [0; 3], 0.75);
            for k in 0..8 {
                let corner = |k: usize| add(under, [(k as f32 * 0.785).sin() * 0.34, 0.0, (k as f32 * 0.785).cos() * 0.34]);
                model.push(([under, corner(k), corner(k + 1)], shadow));
            }
        }
        body(fighter, &look(palette, fighter.style, who), palette, &mut model);
    }
    for (corners, color) in &model {
        view.triangle(frame, *corners, *color);
    }

    let (size, ink, grey) = (letters(frame), palette.foreground, named[palette::GREY]);
    let line = 7 * size;
    let big = size * 2;
    let middle = frame.height / 2;
    // For small print: quieter than the main ink, but still easy to read.
    let soft = mix(ink, grey, 0.35);
    let foot = |frame: &mut Frame, lines: &[&str]| {
        for (i, text) in lines.iter().enumerate() {
            if Frame::text_width(text, size) <= frame.width {
                frame.write_centered(frame.height.saturating_sub((lines.len() - i) * (line + size) + size), text, soft, size);
            }
        }
    };
    let names = |two: bool, who: usize| format!("{} {}", if who == 0 { "P1" } else if two { "P2" } else { "CPU" }, fight.fighters[who].style.name());
    match screen {
        Screen::Title => {
            frame.write_centered(middle.saturating_sub(16 * big), "POLYBASH", named[palette::YELLOW + 8], big * 2);
            frame.write_centered(middle.saturating_sub(4 * big), "EVERY BLOW IS THROWN BY PHYSICS", ink, size);
            frame.write_centered(middle + 2 * line, "1  ONE PLAYER      2  TWO PLAYERS", named[palette::GREEN + 8], big);
            let found = if pad { "CONTROLLER FOUND: IT PLAYS AS PLAYER 2 IN A TWO PLAYER FIGHT, AND AS PLAYER 1 OTHERWISE" } else { "NO CONTROLLER FOUND. PLUG ONE IN AT ANY TIME" };
            frame.write_centered(middle + 5 * line, found, soft, size);
            foot(frame, &["TAB PAUSE   - / = PIXEL SIZE   F11 FULL SCREEN   ESC QUIT"]);
        }
        Screen::Choose { two, .. } => {
            frame.write_centered(size * 3, "CHOOSE YOUR FIGHTERS", named[palette::YELLOW + 8], big);
            // Each side's name, and what its four buttons do.
            for who in 0..2 {
                let style = fight.fighters[who].style;
                let mut lines = vec![format!("< {} >", names(two, who))];
                lines.extend(["PUNCH", "STRONG PUNCH", "KICK", "STRONG KICK"].iter().zip(style.blows()).map(|(button, does)| format!("{button}: {does}")));
                for (i, text) in lines.iter().enumerate() {
                    let wide = Frame::text_width(text, size);
                    let x = if who == 0 { frame.width / 4 } else { frame.width * 3 / 4 }.saturating_sub(wide / 2);
                    frame.write(x, frame.height * 5 / 8 + i * (line + size), text, if i == 0 { look(palette, style, who).trim } else { ink }, size);
                }
            }
            let picking = if two { "A / D  PLAYER 1'S FIGHTER      LEFT / RIGHT  PLAYER 2'S FIGHTER" } else { "A / D  YOUR FIGHTER      W / S  THE COMPUTER'S FIGHTER" };
            foot(frame, &[picking, "ENTER TO FIGHT   ESC BACK"]);
        }
        Screen::Match { two, paused } => {
            // Health across the top, emptying toward the middle, with balance under it;
            // names, rounds won, and the clock.
            let bar = frame.width * 2 / 5;
            for who in 0..2 {
                let fighter = &fight.fighters[who];
                let full = fighter.health / fight::FULL_HEALTH;
                let filled = (bar as f32 * full) as usize;
                let color = if full > 0.35 { look(palette, fighter.style, who).trim } else { named[palette::RED + 8] };
                let left = if who == 0 { size * 2 } else { frame.width - size * 2 - bar };
                frame.fill(left, size * 2, bar, 4 * size, mix(palette.background, [0; 3], 0.5));
                frame.fill(if who == 0 { left + bar - filled } else { left }, size * 2, filled, 4 * size, color);
                let steady = (bar as f32 * 0.5 * fighter.poise) as usize;
                let wobbly = if fighter.poise < 0.3 { named[palette::RED + 8] } else { named[palette::YELLOW + 8] };
                frame.fill(if who == 0 { left + bar - steady } else { left }, size * 7, steady, size, wobbly);
                let wins = "+".repeat(fight.wins[who] as usize);
                let label = if who == 0 { format!("{} {wins}", names(two, who)) } else { format!("{wins} {}", names(two, who)) };
                let x = if who == 0 { left } else { frame.width - size * 2 - Frame::text_width(&label, size) };
                frame.write(x, size * 9, &label, ink, size);
            }
            frame.write_centered(size, &format!("{:02.0}", fight.seconds_left.max(0.0).ceil()), named[palette::YELLOW + 8], big);
            let rate = format!("{fps:.0} FPS");
            frame.write(frame.width.saturating_sub(Frame::text_width(&rate, size) + size), frame.height.saturating_sub(line + size), &rate, grey, size);

            let high = middle.saturating_sub(14 * big);
            let alone = "W A S D MOVE AND CIRCLE   J PUNCH   K KICK   U STRONG PUNCH   I STRONG KICK";
            let pair = ["P1  W A S D MOVE   G PUNCH   H KICK   T STRONG PUNCH   Y STRONG KICK", "P2  ARROWS MOVE   ; PUNCH   ' KICK   [ STRONG PUNCH   ] STRONG KICK"];
            let guard = "BACK AWAY TO GUARD.  BACK AND DOWN TO GUARD LOW.";
            match fight.stage {
                _ if paused => {
                    frame.write_centered(high, "PAUSED", named[palette::YELLOW + 8], big);
                    frame.write_centered(high + 9 * big, "TAB TO GO ON   ESC FOR THE TITLE", ink, size);
                    let pad_keys = "CONTROLLER  STICK MOVE   SQUARE PUNCH   CROSS KICK   TRIANGLE STRONG PUNCH   CIRCLE STRONG KICK";
                    if two { foot(frame, &[pair[0], pair[1], pad_keys, guard]) } else { foot(frame, &[alone, pad_keys, guard]) }
                }
                Stage::Ready(left) => {
                    let words = if left > 0.5 { format!("ROUND {}", fight.round) } else { "FIGHT".to_owned() };
                    frame.write_centered(high, &words, named[palette::YELLOW + 8], big);
                    if two { foot(frame, &[pair[0], pair[1], guard]) } else { foot(frame, &[alone, guard]) }
                }
                Stage::Over { winner, how, .. } => {
                    let words = match how {
                        How::Knockout => "KNOCKOUT",
                        How::RingOut => "RING OUT",
                        How::Time => "TIME",
                    };
                    frame.write_centered(high, words, named[palette::RED + 8], big);
                    let result = match (fight.champion(), winner) {
                        (Some(who), _) => format!("{} WINS THE MATCH", names(two, who)),
                        (None, Some(who)) => format!("{} TAKES THE ROUND", names(two, who)),
                        (None, None) => "A DRAW".to_owned(),
                    };
                    frame.write_centered(high + 9 * big, &result, ink, size);
                    if fight.champion().is_some() {
                        frame.write_centered(high + 9 * big + 2 * line, "ENTER FOR A REMATCH   ESC FOR THE TITLE", soft, size);
                    }
                }
                Stage::Fighting => {
                    // Someone on the floor has to ask to get up.
                    let floored = |who: usize| fight.fighters[who].down.is_some_and(|since| since > fight::GET_UP) && fight.fighters[who].health > 0.0;
                    if floored(0) || (two && floored(1)) {
                        frame.write_centered(high + 9 * big, "PRESS ANY OF YOUR KEYS TO GET UP", named[palette::YELLOW + 8], size);
                    }
                }
            }
        }
    }
}

/// What someone pushes: right and up on the screen, and a blow.
type Asked = (f32, f32, Option<Blow>);

fn asked_by_keys(input: &Input, pressed: &[u32], keys: Keys) -> Asked {
    let blows = [(keys[6], Blow::StrongPunch), (keys[7], Blow::StrongKick), (keys[4], Blow::FastPunch), (keys[5], Blow::FastKick)];
    let blow = blows.iter().find(|(code, _)| pressed.contains(code)).map(|(_, blow)| *blow);
    (input.axis(keys[3], keys[2]), input.axis(keys[0], keys[1]), blow)
}

fn asked_by_pad(pad: &Pad, pressed: &[u16]) -> Asked {
    let blows = [(button::NORTH, Blow::StrongPunch), (button::EAST, Blow::StrongKick), (button::WEST, Blow::FastPunch), (button::SOUTH, Blow::FastKick)];
    let blow = blows.iter().find(|(code, _)| pressed.contains(code)).map(|(_, blow)| *blow);
    (pad.x.round(), -pad.y.round(), blow)
}

/// Turns what a player pushes on the screen into what the fighter does. Right on the
/// screen is toward the other fighter for whoever stands on the left. Up and down circle
/// away from and toward the camera, except that down while backing away is the low guard.
fn controls(fight: &Fight, camera: &Camera, who: usize, (right, up, blow): Asked) -> Controls {
    let (me, them) = (&fight.fighters[who], &fight.fighters[1 - who]);
    let (ahead, across) = camera.ways();
    let toward = [them.at[0] - me.at[0], 0.0, them.at[1] - me.at[1]];
    let side = if dot(toward, across) >= 0.0 { 1.0 } else { -1.0 };
    let joints = me.joints();
    let deep = if dot(joints.right, ahead) >= 0.0 { 1.0 } else { -1.0 };
    let forward = right * side;
    let low = forward < 0.0 && up < 0.0;
    Controls { forward, strafe: if low { 0.0 } else { up * deep }, low, blow }
}

/// Runs two computers against each other with no window, reports the time a frame takes,
/// and writes pictures.
fn bench(width: usize, height: usize, shot: Option<&str>) {
    let palette = Palette::of_the_theme().unwrap_or_default();
    let mut frame = Frame::new(width, height);
    let (mut think, mut drawing, mut frames) = (Duration::ZERO, Duration::ZERO, 0);
    let screen = Screen::Match { two: false, paused: false };
    for (round, styles) in [[Style::Kicker, Style::Boxer], [Style::Hammer, Style::Kicker], [Style::Boxer, Style::Hammer]].into_iter().enumerate() {
        let mut fight = Fight::new(styles, round as u32 + 3);
        let mut camera = Camera::new(&fight);
        let mut best = (0.0, None);
        for n in 0..400 {
            let start = Instant::now();
            fight.update(1.0 / 60.0, [None, None]);
            camera.follow(&fight, 1.0 / 60.0);
            think += start.elapsed();
            let start = Instant::now();
            draw(&mut frame, &fight, &camera, screen, false, &palette, 60.0);
            drawing += start.elapsed();
            frames += 1;
            // Keep the picture of the hardest blow, and of the two standing ready.
            for event in fight.events.drain(..) {
                if let Event::Hit { power, blocked: false } = event && power > best.0 {
                    best = (power, Some(frame.ppm()));
                }
            }
            if let Some(path) = shot && n == 100 {
                std::fs::write(format!("{path}.{round}.ready.ppm"), frame.ppm()).unwrap();
            }
        }
        if let (Some(path), (_, Some(picture))) = (shot, best) {
            std::fs::write(format!("{path}.{round}.hit.ppm"), picture).unwrap();
        }
    }
    let each = |time: Duration| time.as_secs_f64() * 1000.0 / frames as f64;
    println!("{width}x{height} pixels, {frames} frames: fight {:.2} ms/frame, draw {:.2} ms/frame", each(think), each(drawing));
    if let Some(path) = shot {
        let fight = Fight::new([Style::Boxer, Style::Hammer], 1);
        draw(&mut frame, &fight, &Camera::new(&fight), Screen::Choose { two: false, picks: [1, 2] }, false, &palette, 60.0);
        std::fs::write(format!("{path}.choose.ppm"), frame.ppm()).unwrap();
        draw(&mut frame, &fight, &Camera::new(&fight), Screen::Title, false, &palette, 60.0);
        std::fs::write(path, frame.ppm()).unwrap();
    }
}

/// Lets the computer fight itself with every pair of fighters and prints how it went.
fn trials(matches: u32) {
    println!("{matches} matches a pair. Wins are for the first named and the second.");
    println!("{:<18} {:>7} {:>8} {:>4} {:>5} {:>5} {:>7} {:>7} {:>8} {:>6} {:>8} {:>8}", "pair", "wins", "seconds", "KO", "ring", "time", "swings", "landed", "blocked", "falls", "closest", "crowded");
    for (i, first) in STYLES.into_iter().enumerate() {
        for second in STYLES.into_iter().skip(i) {
            let t = fight::trial([first, second], matches);
            println!(
                "{:<18} {:>7} {:>8.0} {:>4} {:>5} {:>5} {:>7} {:>7} {:>8} {:>6} {:>8.2} {:>7.0}%",
                format!("{} v {}", first.name(), second.name()),
                format!("{}-{}", t.wins[0], t.wins[1]),
                t.seconds / t.matches as f32,
                t.knockouts,
                t.ring_outs,
                t.time_outs,
                t.swings / t.matches,
                t.landed / t.matches,
                t.blocked / t.matches,
                t.falls / t.matches,
                t.closest,
                t.crowded * 100.0
            );
        }
    }
}

const HELP: &str = "polybash                  fight, full screen
polybash --window         fight in a window
polybash --trials [N]     the computer fights itself N matches with every pair of fighters, and says how it went
polybash --bench [WIDTH HEIGHT [PICTURE.ppm]]   two computers fight with no window; time it and write pictures
polybash --frames N       quit after N frames, for testing

One player: W A S D move and circle, J punch, K kick, U strong punch, I strong kick.
Two players: W A S D with G H T Y, and the arrows with ; ' [ ].
Controller: stick or direction buttons move, Square punch, Cross kick, Triangle strong punch, Circle strong kick.
Back away to guard; back and down to guard low. Any key gets a fallen fighter up.
Tab pause, - and = pixel size, F11 full screen, Esc back or quit.";

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| arguments.iter().any(|a| a == name);
    let after = |name: &str| arguments.iter().position(|a| a == name).map(|at| &arguments[at + 1..]);
    if flag("--help") {
        return println!("{HELP}");
    }
    if let Some(rest) = after("--bench") {
        let number = |at: usize, or: usize| rest.get(at).and_then(|n| n.parse().ok()).unwrap_or(or);
        return bench(number(0, 640), number(1, 360), rest.get(2).map(String::as_str));
    }
    if let Some(rest) = after("--trials") {
        return trials(rest.first().and_then(|n| n.parse().ok()).unwrap_or(20));
    }
    let frames_wanted: Option<usize> = after("--frames").and_then(|rest| rest.first()?.parse().ok());

    let mut window = match Window::open("Polybash", "terminal-arcade.polybash", !flag("--window")) {
        Ok(window) => window,
        Err(trouble) => {
            eprintln!("polybash: {trouble}");
            std::process::exit(1);
        }
    };
    let audio = Audio::new();
    let pad = gamepad::watch();
    let mut palette = Palette::of_the_theme().unwrap_or_default();
    let mut input = Input::default();
    // Matches begun, to give each a different run of luck.
    let mut begun = 0u32;
    let mut begin = |styles: [Style; 2]| {
        begun += 1;
        (Fight::new(styles, begun), begun as usize)
    };
    let (mut fight, mut count) = begin([Style::Kicker, Style::Boxer]);
    let mut camera = Camera::new(&fight);
    let mut screen = Screen::Title;
    let mut scale = 0usize;
    let mut frame = Frame::new(1, 1);
    let start = Instant::now();
    let (mut last, mut themed, mut fps, mut frames) = (0.0f32, 0.0f32, 60.0f32, 0usize);

    'game: loop {
        let now = start.elapsed().as_secs_f32();
        let passed = now - last;
        let dt = passed.min(0.05);
        last = now;
        fps += (1.0 / passed.max(0.001) - fps) * 0.05;

        for event in std::mem::take(&mut window.events) {
            match event {
                window::Event::Key { code, down } => input.key(code, down),
                window::Event::Unfocused => input.release_all(),
                window::Event::Closed => break 'game,
            }
        }
        let pressed = std::mem::take(&mut input.pressed);
        let (pad_now, pad_pressed) = {
            let mut pad = pad.lock().unwrap();
            let pressed = std::mem::take(&mut pad.pressed);
            (pad.clone(), pressed)
        };
        let go = pressed.contains(&key::ENTER) || pad_pressed.contains(&button::START);
        for code in &pressed {
            match (*code, screen) {
                (key::ESCAPE, Screen::Title) => break 'game,
                (key::ESCAPE, _) => {
                    screen = Screen::Title;
                    (fight, count) = begin([Style::Kicker, Style::Boxer]);
                }
                (key::ONE, Screen::Title) => screen = Screen::Choose { two: false, picks: [0, 1] },
                (key::TWO, Screen::Title) => screen = Screen::Choose { two: true, picks: [0, 1] },
                (key::TAB, Screen::Match { two, paused }) => screen = Screen::Match { two, paused: !paused },
                (key::F11, _) => window.set_fullscreen(!window.is_fullscreen()),
                // Finer pixels, as shrinking the text did in a terminal, or bigger ones.
                (key::MINUS, _) => scale = scale.saturating_sub(1).max(1),
                (key::EQUAL, _) => scale = (scale + 1).min(12),
                _ => {}
            }
        }
        if let Screen::Choose { two, mut picks } = screen {
            // Each side's pick moves with its own keys; alone, up and down pick the computer's.
            let turn = |pick: &mut usize, back: u32, on: u32| {
                let n = STYLES.len();
                *pick = (*pick + n + pressed.contains(&on) as usize - pressed.contains(&back) as usize) % n;
            };
            let before = picks;
            turn(&mut picks[0], key::A, key::D);
            if two {
                turn(&mut picks[1], key::LEFT, key::RIGHT);
            } else {
                turn(&mut picks[1], key::S, key::W);
                turn(&mut picks[1], key::LEFT, key::RIGHT);
            }
            screen = Screen::Choose { two, picks };
            let styles = [STYLES[picks[0]], STYLES[picks[1]]];
            if picks != before || fight.fighters[0].style != styles[0] || fight.fighters[1].style != styles[1] || fight.stage != Stage::Ready(1.6) {
                (fight, count) = begin(styles);
                camera = Camera::new(&fight);
            }
            if go {
                screen = Screen::Match { two, paused: false };
                (fight, count) = begin(styles);
            }
        } else if go {
            match screen {
                Screen::Title => screen = Screen::Choose { two: false, picks: [0, 1] },
                Screen::Match { two, .. } if fight.champion().is_some() => {
                    let styles = [fight.fighters[0].style, fight.fighters[1].style];
                    screen = Screen::Match { two, paused: false };
                    (fight, count) = begin(styles);
                }
                _ => {}
            }
        }
        if now - themed > 1.5 {
            themed = now;
            palette = Palette::of_the_theme().unwrap_or(palette);
        }
        if scale == 0 {
            scale = ((window.height + 200) / 400).max(1);
        }
        let (width, height) = (window.width.div_ceil(scale), window.height.div_ceil(scale));
        if (width, height) != (frame.width, frame.height) {
            frame = Frame::new(width, height);
        }

        // Who plays whom: on the title two computers fight; alone, the whole keyboard or a
        // controller is player 1; with two, each has half the keyboard and a controller is
        // player 2's.
        let merge = |a: Asked, b: Asked| (if a.0 != 0.0 { a.0 } else { b.0 }, if a.1 != 0.0 { a.1 } else { b.1 }, a.2.or(b.2));
        let from_pad = if pad_now.connected { asked_by_pad(&pad_now, &pad_pressed) } else { (0.0, 0.0, None) };
        match screen {
            Screen::Title => fight.update(dt, [None, None]),
            Screen::Choose { .. } | Screen::Match { paused: true, .. } => {}
            Screen::Match { two: true, .. } => {
                let first = controls(&fight, &camera, 0, asked_by_keys(&input, &pressed, FIRST));
                let second = controls(&fight, &camera, 1, merge(asked_by_keys(&input, &pressed, SECOND), from_pad));
                fight.update(dt, [Some(first), Some(second)]);
            }
            Screen::Match { two: false, .. } => {
                let one = controls(&fight, &camera, 0, merge(asked_by_keys(&input, &pressed, ALONE), from_pad));
                fight.update(dt, [Some(one), None]);
            }
        }
        // On the title the fight goes on for ever, with new fighters each time.
        if screen == Screen::Title && fight.champion().is_some() && matches!(fight.stage, Stage::Over { since, .. } if since > 4.0) {
            (fight, count) = begin([STYLES[count % 3], STYLES[(count / 3 + count + 1) % 3]]);
        }
        for event in fight.events.drain(..) {
            // The title's fight is quiet.
            if screen == Screen::Title {
                continue;
            }
            audio.play(match event {
                Event::Swing { strong } => Noise::Swing(if strong { 1.0 } else { 0.4 }),
                Event::Hit { power, blocked: false } => Noise::Hit((power / 25.0).min(1.0)),
                Event::Hit { power, blocked: true } => Noise::Block((power / 25.0).min(1.0)),
                Event::Down => Noise::Fall,
                Event::Bell => Noise::Bell,
            });
        }
        if !matches!(screen, Screen::Match { paused: true, .. }) {
            camera.follow(&fight, dt);
        }
        draw(&mut frame, &fight, &camera, screen, pad_now.connected, &palette, fps);

        let (wide, high) = (window.width, window.height);
        match window.canvas() {
            Some(canvas) => {
                frame.blit(canvas, wide, high, scale);
                window.present();
            }
            None => window.wait(Duration::from_millis(4)),
        }
        frames += 1;
        if frames_wanted.is_some_and(|wanted| frames >= wanted) {
            break;
        }
    }
    if let Some(trouble) = &window.trouble {
        eprintln!("polybash: {trouble}");
        std::process::exit(1);
    }
    if frames_wanted.is_some() {
        println!("{frames} frames in {:.2} seconds, {}x{} window, pixels {scale} big", start.elapsed().as_secs_f32(), window.width, window.height);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_on_the_screen_is_toward_the_other_for_whoever_stands_on_the_left() {
        let fight = Fight::new([Style::Kicker; 2], 1);
        let camera = Camera::new(&fight);
        let (_, across) = camera.ways();
        // Whichever fighter the camera sees on the left walks forward when right is pushed.
        let first_is_left = dot([fight.fighters[1].at[0] - fight.fighters[0].at[0], 0.0, 0.0], across) > 0.0;
        let (left, right) = if first_is_left { (0, 1) } else { (1, 0) };
        assert_eq!(controls(&fight, &camera, left, (1.0, 0.0, None)).forward, 1.0);
        assert_eq!(controls(&fight, &camera, right, (1.0, 0.0, None)).forward, -1.0);
        // Up moves both away from the camera, though they face opposite ways.
        let (ahead, _) = camera.ways();
        for who in 0..2 {
            let asked = controls(&fight, &camera, who, (0.0, 1.0, None));
            let joints = fight.fighters[who].joints();
            assert!(dot(scale(joints.right, asked.strafe), ahead) > 0.9);
        }
        // Back and down is the low guard, and does not circle.
        let low = controls(&fight, &camera, left, (-1.0, -1.0, None));
        assert!(low.low && low.forward < 0.0 && low.strafe == 0.0);
        assert!(!controls(&fight, &camera, left, (1.0, -1.0, None)).low);
    }

    #[test]
    fn no_two_keys_of_a_layout_are_the_same() {
        let mut pair: Vec<u32> = FIRST.iter().chain(&SECOND).copied().collect();
        pair.sort();
        pair.dedup();
        assert_eq!(pair.len(), 16);
        let mut alone = ALONE.to_vec();
        alone.sort();
        alone.dedup();
        assert_eq!(alone.len(), 8);
    }

    #[test]
    fn every_body_is_drawn_inside_its_own_reach() {
        let palette = Palette::default();
        for style in STYLES {
            let fight = Fight::new([style, style], 1);
            let mut model = Model::new();
            body(&fight.fighters[0], &look(&palette, style, 0), &palette, &mut model);
            assert!(model.len() > 400);
            let at = fight.fighters[0].at;
            for (corners, _) in &model {
                for corner in corners {
                    assert!(corner.iter().all(|v| v.is_finite()));
                    assert!((-0.05..2.4).contains(&corner[1]) && (corner[0] - at[0]).abs() < 1.0 && (corner[2] - at[1]).abs() < 1.0, "{style:?} {corner:?}");
                }
            }
        }
    }
}
