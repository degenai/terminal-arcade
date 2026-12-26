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
use fight::{Blow, Controls, Event, Fight, Fighter, How, Stage, length, scale};
use gamepad::{Pad, button};
use input::{Input, key};
use palette::Palette;
use raster::{Fog, Frame, Rgb, Turn, Vec3, View, add, cross, dot, mix, sub, unit};
use std::time::{Duration, Instant};
use window::Window;

type Model = Vec<([Vec3; 3], Rgb)>;

/// A block from `a` to `b`: `across` says which way its width runs, and its half width and
/// half depth are given at each end.
fn beam(a: Vec3, b: Vec3, across: Vec3, at_a: (f32, f32), at_b: (f32, f32), color: Rgb, out: &mut Model) {
    let along = unit(sub(b, a));
    let wide = sub(across, scale(along, dot(across, along)));
    let wide = if length(wide) < 1e-4 { unit(cross(along, [0.3, 1.0, 0.2])) } else { unit(wide) };
    let deep = cross(along, wide);
    let ring = |middle: Vec3, (w, d): (f32, f32)| {
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, z)| add(middle, add(scale(wide, w * x), scale(deep, d * z))))
    };
    let (low, high) = (ring(a, at_a), ring(b, at_b));
    for i in 0..4 {
        let k = (i + 1) % 4;
        out.push(([low[i], low[k], high[k]], color));
        out.push(([low[i], high[k], high[i]], color));
    }
    for end in [low, high] {
        out.push(([end[0], end[1], end[2]], color));
        out.push(([end[0], end[2], end[3]], color));
    }
}

/// The colors of one fighter: shirt, trousers, skin, gloves and shoes.
struct Kit {
    shirt: Rgb,
    trousers: Rgb,
    skin: Rgb,
    gloves: Rgb,
}

fn kit(palette: &Palette, who: usize) -> Kit {
    let named = &palette.named;
    let skin = mix(named[palette::YELLOW + 8], palette.foreground, 0.45);
    if who == 0 {
        Kit { shirt: named[palette::BLUE + 8], trousers: mix(named[palette::BLUE], palette.background, 0.45), skin, gloves: named[palette::CYAN + 8] }
    } else {
        Kit { shirt: named[palette::RED + 8], trousers: mix(named[palette::RED], palette.background, 0.45), skin, gloves: named[palette::YELLOW + 8] }
    }
}

/// The blocks of a fighter's body, hung on where the fight has put its parts.
fn body(fighter: &Fighter, kit: &Kit, palette: &Palette, out: &mut Model) {
    let joints = fighter.joints();
    let (elbows, knees) = fighter.bends(&joints);
    // A fighter who has just been hit flashes pale.
    let hurt = (fighter.stun * 4.0).min(0.6);
    let shade = |color: Rgb| mix(color, palette.foreground, hurt);
    let across = unit(sub(joints.shoulders[1], joints.shoulders[0]));
    beam(joints.pelvis, joints.neck, across, (0.15, 0.1), (0.21, 0.11), shade(kit.shirt), out);
    beam(sub(joints.pelvis, scale(joints.spine, 0.1)), add(joints.pelvis, scale(joints.spine, 0.06)), joints.right, (0.16, 0.11), (0.16, 0.11), shade(kit.trousers), out);
    beam(joints.neck, add(joints.head, scale(joints.spine, 0.13)), across, (0.09, 0.1), (0.1, 0.11), shade(kit.skin), out);
    for side in 0..2 {
        let hand = fighter.hands[side].at;
        beam(joints.shoulders[side], elbows[side], joints.forward, (0.06, 0.06), (0.05, 0.05), shade(kit.shirt), out);
        beam(elbows[side], hand, joints.forward, (0.05, 0.05), (0.045, 0.045), shade(kit.skin), out);
        let reach = unit(sub(hand, elbows[side]));
        beam(sub(hand, scale(reach, 0.06)), add(hand, scale(reach, 0.08)), joints.spine, (0.075, 0.075), (0.075, 0.075), shade(kit.gloves), out);
        let foot = fighter.feet[side].at;
        let ankle = add(foot, [0.0, 0.06, 0.0]);
        beam(joints.hips[side], knees[side], joints.right, (0.085, 0.085), (0.065, 0.065), shade(kit.trousers), out);
        beam(knees[side], ankle, joints.right, (0.065, 0.065), (0.05, 0.05), shade(kit.trousers), out);
        // The foot points the way the shin is leaning, flattened to the floor.
        let shin = sub(ankle, knees[side]);
        let toes = unit(add(joints.forward, [shin[0] * 0.5, 0.0, shin[2] * 0.5]));
        beam(sub(ankle, scale(toes, 0.07)), add(ankle, scale(toes, 0.17)), joints.right, (0.055, 0.045), (0.05, 0.035), shade(kit.gloves), out);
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
    beam([0.0, -0.5, 0.0], [0.0, -0.004, 0.0], [1.0, 0.0, 0.0], (ring + 0.25, ring + 0.25), (ring + 0.02, ring + 0.02), edge, &mut out);
    let floor = mix(palette.background, named[palette::BLUE], 0.18);
    for (i, j) in (0..64).map(|n| (n / 8, n % 8)) {
        let (x, z) = (-40.0 + i as f32 * 10.0, -40.0 + j as f32 * 10.0);
        let color = if (i + j) % 2 == 0 { floor } else { mix(floor, palette.background, 0.4) };
        out.push(([[x, -0.5, z], [x + 10.0, -0.5, z], [x + 10.0, -0.5, z + 10.0]], color));
        out.push(([[x, -0.5, z], [x + 10.0, -0.5, z + 10.0], [x, -0.5, z + 10.0]], color));
    }
    for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let foot = [x * (ring + 0.1), -0.5, z * (ring + 0.1)];
        beam(foot, add(foot, [0.0, 1.5, 0.0]), [1.0, 0.0, 0.0], (0.09, 0.09), (0.07, 0.07), named[palette::RED + 8], &mut out);
    }
    for n in 0..14 {
        let angle = n as f32 / 14.0 * std::f32::consts::TAU + 0.2;
        let (far, tall) = (17.0 + (n * 7 % 5) as f32 * 2.5, 5.0 + (n * 5 % 7) as f32 * 1.6);
        let foot = [angle.sin() * far, -0.5, angle.cos() * far];
        let color = mix([named[palette::MAGENTA], named[palette::BLUE], named[palette::CYAN]][n % 3], palette.background, 0.5);
        beam(foot, add(foot, [0.0, tall, 0.0]), [angle.cos(), 0.0, -angle.sin()], (1.3, 1.3), (1.0, 1.0), color, &mut out);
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
    /// A match: whether the second fighter is a person, and whether it is paused.
    Match { two: bool, paused: bool },
}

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
        body(fighter, &kit(palette, who), palette, &mut model);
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
    if screen == Screen::Title {
        frame.write_centered(middle.saturating_sub(16 * big), "POLYBASH", named[palette::YELLOW + 8], big * 2);
        frame.write_centered(middle.saturating_sub(4 * big), "EVERY BLOW IS THROWN BY PHYSICS", ink, size);
        frame.write_centered(middle + 2 * line, "1  ONE PLAYER      2  TWO PLAYERS", named[palette::GREEN + 8], big);
        let found = if pad { "CONTROLLER FOUND: IT PLAYS AS PLAYER 2 IN A TWO PLAYER FIGHT, AND AS PLAYER 1 OTHERWISE" } else { "NO CONTROLLER FOUND. PLUG ONE IN AT ANY TIME" };
        frame.write_centered(middle + 5 * line, found, soft, size);
        let keys = [
            "PLAYER 1   W A S D MOVE AND CIRCLE   F PUNCH   G KICK   R STRONG PUNCH   T STRONG KICK   LEFT SHIFT GUARD",
            "PLAYER 2   ARROWS MOVE AND CIRCLE   K PUNCH   L KICK   O STRONG PUNCH   P STRONG KICK   RIGHT SHIFT GUARD",
            "CONTROLLER   STICK MOVE   SQUARE PUNCH   CROSS KICK   TRIANGLE STRONG PUNCH   CIRCLE STRONG KICK   R1 GUARD",
            "TAB PAUSE   - / = PIXEL SIZE   F11 FULL SCREEN   ESC QUIT",
        ];
        for (i, text) in keys.iter().enumerate() {
            if Frame::text_width(text, size) <= frame.width {
                frame.write_centered(frame.height.saturating_sub((keys.len() - i) * (line + size) + size), text, soft, size);
            }
        }
        return;
    }
    let Screen::Match { two, paused } = screen else { return };

    // Health across the top, emptying toward the middle; names, rounds won, and the clock.
    let bar = frame.width * 2 / 5;
    let names = ["P1", if two { "P2" } else { "CPU" }];
    for who in 0..2 {
        let full = fight.fighters[who].health / fight::FULL_HEALTH;
        let filled = (bar as f32 * full) as usize;
        let color = if full > 0.35 { kit(palette, who).shirt } else { named[palette::RED + 8] };
        let left = if who == 0 { size * 2 } else { frame.width - size * 2 - bar };
        frame.fill(left, size * 2, bar, 4 * size, mix(palette.background, [0; 3], 0.5));
        frame.fill(if who == 0 { left + bar - filled } else { left }, size * 2, filled, 4 * size, color);
        let label = format!("{} {}", names[who], "+".repeat(fight.wins[who] as usize));
        let label = if who == 0 { label } else { format!("{} {}", "+".repeat(fight.wins[who] as usize), names[who]) };
        let x = if who == 0 { left } else { frame.width - size * 2 - Frame::text_width(&label, size) };
        frame.write(x, size * 7, &label, ink, size);
    }
    frame.write_centered(size, &format!("{:02.0}", fight.seconds_left.max(0.0).ceil()), named[palette::YELLOW + 8], big);
    let rate = format!("{fps:.0} FPS");
    frame.write(frame.width.saturating_sub(Frame::text_width(&rate, size) + size), frame.height.saturating_sub(line + size), &rate, grey, size);

    let high = middle.saturating_sub(14 * big);
    match fight.stage {
        _ if paused => {
            frame.write_centered(high, "PAUSED", named[palette::YELLOW + 8], big);
            frame.write_centered(high + 9 * big, "TAB TO GO ON   ESC FOR THE TITLE", ink, size);
        }
        Stage::Ready(left) => {
            let words = if left > 0.5 { format!("ROUND {}", fight.round) } else { "FIGHT".to_owned() };
            frame.write_centered(high, &words, named[palette::YELLOW + 8], big);
        }
        Stage::Over { winner, how, .. } => {
            let words = match how {
                How::Knockout => "KNOCKOUT",
                How::RingOut => "RING OUT",
                How::Time => "TIME",
            };
            frame.write_centered(high, words, named[palette::RED + 8], big);
            let result = match (fight.champion(), winner) {
                (Some(who), _) => format!("{} WINS THE MATCH", names[who]),
                (None, Some(who)) => format!("{} TAKES THE ROUND", names[who]),
                (None, None) => "A DRAW".to_owned(),
            };
            frame.write_centered(high + 9 * big, &result, ink, size);
            if fight.champion().is_some() {
                frame.write_centered(high + 9 * big + 2 * line, "ENTER FOR A REMATCH   ESC FOR THE TITLE", grey, size);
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

/// What a keyboard player asks for: `keys` are up, down, left, right, punch, kick, strong
/// punch, strong kick and guard.
fn asked_by_keys(input: &Input, pressed: &[u32], keys: [u32; 9]) -> (f32, f32, Option<Blow>, bool) {
    let blows = [(keys[6], Blow::StrongPunch), (keys[7], Blow::StrongKick), (keys[4], Blow::FastPunch), (keys[5], Blow::FastKick)];
    let blow = blows.iter().find(|(code, _)| pressed.contains(code)).map(|(_, blow)| *blow);
    (input.axis(keys[3], keys[2]), input.axis(keys[0], keys[1]), blow, input.held(keys[8]))
}

fn asked_by_pad(pad: &Pad, pressed: &[u16]) -> (f32, f32, Option<Blow>, bool) {
    let blows = [(button::NORTH, Blow::StrongPunch), (button::EAST, Blow::StrongKick), (button::WEST, Blow::FastPunch), (button::SOUTH, Blow::FastKick)];
    let blow = blows.iter().find(|(code, _)| pressed.contains(code)).map(|(_, blow)| *blow);
    let guard = pad.held.contains(&button::RIGHT_SHOULDER) || pad.held.contains(&button::LEFT_SHOULDER);
    (pad.x.round(), -pad.y.round(), blow, guard)
}

/// Turns what a player pushes on the screen (right, up) into what the fighter does: toward
/// or away from the other, and around it. Right on the screen is toward the other fighter
/// for whoever stands on the left, and up circles away from the camera.
fn controls(fight: &Fight, camera: &Camera, who: usize, (right, up, blow, guard): (f32, f32, Option<Blow>, bool)) -> Controls {
    let (me, them) = (&fight.fighters[who], &fight.fighters[1 - who]);
    let (ahead, across) = camera.ways();
    let toward = [them.at[0] - me.at[0], 0.0, them.at[1] - me.at[1]];
    let side = if dot(toward, across) >= 0.0 { 1.0 } else { -1.0 };
    let joints = me.joints();
    let deep = if dot(joints.right, ahead) >= 0.0 { 1.0 } else { -1.0 };
    Controls { forward: right * side, strafe: up * deep, guard, blow }
}

/// Runs two computers against each other with no window, reports the time a frame takes,
/// and writes pictures.
fn bench(width: usize, height: usize, shot: Option<&str>) {
    let palette = Palette::of_the_theme().unwrap_or_default();
    let mut frame = Frame::new(width, height);
    let mut fight = Fight::new();
    let mut camera = Camera::new(&fight);
    let (mut think, mut drawing) = (Duration::ZERO, Duration::ZERO);
    let frames = 600;
    let screen = Screen::Match { two: false, paused: false };
    let mut best = (0.0, None);
    for n in 0..frames {
        let start = Instant::now();
        fight.update(1.0 / 60.0, [None, None]);
        camera.follow(&fight, 1.0 / 60.0);
        think += start.elapsed();
        let start = Instant::now();
        draw(&mut frame, &fight, &camera, screen, false, &palette, 60.0);
        drawing += start.elapsed();
        // Keep the picture of the hardest blow, and a few along the way.
        for event in fight.events.drain(..) {
            if let Event::Hit { power, blocked: false } = event && power > best.0 {
                best = (power, Some(frame.ppm()));
            }
        }
        if let Some(path) = shot && n % 150 == 60 {
            std::fs::write(format!("{path}.{n}.ppm"), frame.ppm()).unwrap();
        }
    }
    let each = |time: Duration| time.as_secs_f64() * 1000.0 / frames as f64;
    println!("{width}x{height} pixels, {frames} frames: fight {:.2} ms/frame, draw {:.2} ms/frame", each(think), each(drawing));
    if let Some(path) = shot {
        if let (power, Some(picture)) = best {
            println!("the hardest blow landed with {power:.1}");
            std::fs::write(format!("{path}.hit.ppm"), picture).unwrap();
        }
        draw(&mut frame, &Fight::new(), &Camera::new(&Fight::new()), Screen::Title, false, &palette, 60.0);
        std::fs::write(format!("{path}.title.ppm"), frame.ppm()).unwrap();
        draw(&mut frame, &Fight::new(), &Camera::new(&Fight::new()), screen, false, &palette, 60.0);
        std::fs::write(path, frame.ppm()).unwrap();
    }
}

const HELP: &str = "polybash                  fight, full screen
polybash --window         fight in a window
polybash --bench [WIDTH HEIGHT [PICTURE.ppm]]   two computers fight with no window; time it and write pictures
polybash --frames N       quit after N frames, for testing

Player 1: W A S D move and circle, F punch, G kick, R strong punch, T strong kick, Left Shift guard.
Player 2: arrows move and circle, K punch, L kick, O strong punch, P strong kick, Right Shift guard.
Controller: stick or direction buttons move, Square punch, Cross kick, Triangle strong punch, Circle strong kick, R1 guard.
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
    let mut fight = Fight::new();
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
        let start_pressed = pressed.contains(&key::ENTER) || pad_pressed.contains(&button::START);
        for code in &pressed {
            match (*code, screen) {
                (key::ESCAPE, Screen::Title) => break 'game,
                (key::ESCAPE, _) => (screen, fight) = (Screen::Title, Fight::new()),
                (key::ONE, Screen::Title) => (screen, fight) = (Screen::Match { two: false, paused: false }, Fight::new()),
                (key::TWO, Screen::Title) => (screen, fight) = (Screen::Match { two: true, paused: false }, Fight::new()),
                (key::TAB, Screen::Match { two, paused }) => screen = Screen::Match { two, paused: !paused },
                (key::F11, _) => window.set_fullscreen(!window.is_fullscreen()),
                // Finer pixels, as shrinking the text did in a terminal, or bigger ones.
                (key::MINUS, _) => scale = scale.saturating_sub(1).max(1),
                (key::EQUAL, _) => scale = (scale + 1).min(12),
                _ => {}
            }
        }
        if start_pressed {
            match screen {
                Screen::Title => (screen, fight) = (Screen::Match { two: false, paused: false }, Fight::new()),
                Screen::Match { two, .. } if fight.champion().is_some() => (screen, fight) = (Screen::Match { two, paused: false }, Fight::new()),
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

        // Who plays whom: on the title two computers fight; in a match the keyboard's left
        // hand is player 1, and a controller is player 2 if there are two players, or else
        // another way to play player 1.
        let first_keys = [key::W, key::S, key::A, key::D, key::F, key::G, key::R, key::T, key::LEFT_SHIFT];
        let second_keys = [key::UP, key::DOWN, key::LEFT, key::RIGHT, key::K, key::L, key::O, key::P, key::RIGHT_SHIFT];
        let merge = |a: (f32, f32, Option<Blow>, bool), b: (f32, f32, Option<Blow>, bool)| {
            (if a.0 != 0.0 { a.0 } else { b.0 }, if a.1 != 0.0 { a.1 } else { b.1 }, a.2.or(b.2), a.3 || b.3)
        };
        let from_pad = if pad_now.connected { asked_by_pad(&pad_now, &pad_pressed) } else { (0.0, 0.0, None, false) };
        match screen {
            Screen::Title => fight.update(dt, [None, None]),
            Screen::Match { paused: true, .. } => {}
            Screen::Match { two, .. } => {
                let mut first = asked_by_keys(&input, &pressed, first_keys);
                let mut second = asked_by_keys(&input, &pressed, second_keys);
                if two {
                    second = merge(second, from_pad);
                } else {
                    // Alone, either hand of the keyboard or the controller will do.
                    first = merge(merge(first, second), from_pad);
                }
                let one = controls(&fight, &camera, 0, first);
                let other = two.then(|| controls(&fight, &camera, 1, second));
                fight.update(dt, [Some(one), other]);
            }
        }
        // On the title the fight goes on for ever.
        if screen == Screen::Title && fight.champion().is_some() && matches!(fight.stage, Stage::Over { since, .. } if since > 4.0) {
            fight = Fight::new();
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
        let fight = Fight::new();
        let camera = Camera::new(&fight);
        let (_, across) = camera.ways();
        // Whichever fighter the camera sees on the left walks forward when right is pushed.
        let first_is_left = dot([fight.fighters[1].at[0] - fight.fighters[0].at[0], 0.0, 0.0], across) > 0.0;
        let (left, right) = if first_is_left { (0, 1) } else { (1, 0) };
        assert_eq!(controls(&fight, &camera, left, (1.0, 0.0, None, false)).forward, 1.0);
        assert_eq!(controls(&fight, &camera, right, (1.0, 0.0, None, false)).forward, -1.0);
        // Up moves both away from the camera, though they face opposite ways.
        let (ahead, _) = camera.ways();
        for who in 0..2 {
            let asked = controls(&fight, &camera, who, (0.0, 1.0, None, false));
            let joints = fight.fighters[who].joints();
            assert!(dot(scale(joints.right, asked.strafe), ahead) > 0.9);
        }
    }

    #[test]
    fn a_body_is_drawn_inside_its_own_reach() {
        let fight = Fight::new();
        let mut model = Model::new();
        let palette = Palette::default();
        body(&fight.fighters[0], &kit(&palette, 0), &palette, &mut model);
        assert!(model.len() > 100);
        let at = fight.fighters[0].at;
        for (corners, _) in &model {
            for corner in corners {
                assert!(corner.iter().all(|v| v.is_finite()));
                assert!((-0.05..2.0).contains(&corner[1]) && (corner[0] - at[0]).abs() < 0.9 && (corner[2] - at[1]).abs() < 0.9, "{corner:?}");
            }
        }
    }
}
