//! Undermine: fly a small ship low over a solid, flat-shaded planet and fight its turrets.
//!
//! Plain Rust and the standard library, in a window of its own. The picture is drawn by the
//! program itself, small, and shown with big pixels.

mod audio;
mod game;
mod input;
mod palette;
mod raster;
mod window;
mod world;

use audio::{Audio, Noise};
use game::{Controls, Event, Game, Ship};
use input::{Input, key};
use palette::Palette;
use raster::{Fog, Frame, Rgb, Turn, Vec3, View, add, dot, mix, sub, unit};
use std::time::{Duration, Instant};
use window::Window;

type Model = Vec<([Vec3; 3], Rgb)>;

fn ship_model(palette: &Palette) -> Model {
    let named = &palette.named;
    // A dart with a raised back, so that its top shows from behind and above.
    let (nose, back, tail) = ([0.0, 0.0, 2.6], [0.0, 0.75, -0.1], [0.0, 0.2, -1.5]);
    let (left, right) = ([-2.0, 0.0, -1.5], [2.0, 0.0, -1.5]);
    vec![
        ([nose, back, left], named[palette::CYAN]),
        ([nose, right, back], named[palette::CYAN + 8]),
        ([left, back, tail], palette.foreground),
        ([back, right, tail], named[palette::WHITE]),
        ([nose, left, right], named[palette::GREY]),
        ([left, tail, right], named[palette::RED + 8]),
    ]
}

/// A turret's base, standing on the origin, and its barrel, pointing ahead from the origin.
fn turret_models(palette: &Palette) -> (Model, Model) {
    let named = &palette.named;
    let (mut base, mut barrel) = (Vec::new(), Vec::new());
    // Sunk a little, so it meets sloping ground.
    world::block(world::TURRET_HALF, world::TURRET_HALF * 0.6, game::PIVOT + 3.0, palette.foreground, named[palette::GREY], &mut base);
    for (corners, _) in &mut base {
        *corners = corners.map(|p| add(p, [0.0, -3.0, 0.0]));
    }
    world::block(1.2, 0.8, game::BARREL, named[palette::RED + 8], named[palette::YELLOW + 8], &mut barrel);
    // Blocks stand up; lay this one down.
    for (corners, _) in &mut barrel {
        *corners = corners.map(|[x, y, z]| [x, z, y]);
    }
    (base, barrel)
}

/// Something fired: a long diamond, pointing ahead.
fn shot_model(half: f32, long: f32, color: Rgb) -> Model {
    let ring = [[half, 0.0, 0.0], [0.0, half, 0.0], [-half, 0.0, 0.0], [0.0, -half, 0.0]];
    let mut model = Vec::new();
    for i in 0..4 {
        for tip in [[0.0, 0.0, long], [0.0, 0.0, -long]] {
            model.push(([ring[i], ring[(i + 1) % 4], tip], color));
        }
    }
    model
}

/// Draws the turrets, everything fired, and the wreckage.
fn draw_fight(frame: &mut Frame, view: &View, game: &Game, palette: &Palette) {
    let named = &palette.named;
    let distance = |place: Vec3| dot(sub(place, view.eye), sub(place, view.eye)).sqrt();
    let (base, barrel) = turret_models(palette);
    for turret in game.turrets.iter().filter(|t| distance(t.place) < view.fog.end) {
        view.model(frame, &base, turret.place, Turn::default());
        view.model(frame, &barrel, turret.pivot(), turret.aim);
    }
    // Small things are drawn bigger the farther they are, or they would be lost between the pixels.
    // `least` is how small they may get up close.
    let grown = |model: &Model, place: Vec3, least: f32| -> Model {
        let by = (distance(place) / 55.0).max(least);
        model.iter().map(|(corners, color)| (corners.map(|p| p.map(|v| v * by)), *color)).collect()
    };
    // The ship's bolts start small, or a new one would hide what the sight is on.
    let bolt = shot_model(0.3, 2.5, named[palette::CYAN + 8]);
    let shell = shot_model(0.75, 1.4, named[palette::YELLOW + 8]);
    for (shots, model, least) in [(&game.bolts, &bolt, 0.3), (&game.shots, &shell, 1.0)] {
        for shot in shots {
            // They shine, so they are easy to tell from the land, and look the same from every side.
            let turn = game::turn_to(shot.velocity);
            for (corners, color) in grown(model, shot.place, least) {
                view.glow(frame, corners.map(|p| add(turn.apply(p), shot.place)), color);
            }
        }
    }
    for (i, scrap) in game.wreckage.iter().enumerate() {
        // Each burns down to nothing.
        let size = 1.3 * (1.0 - scrap.age / game::SCRAP_LIFE);
        let color = [named[palette::YELLOW + 8], named[palette::RED + 8], palette.foreground][i % 3];
        let piece = vec![([[-size, -size * 0.6, 0.0], [size, -size * 0.6, 0.0], [0.0, size, 0.0]], color)];
        for (corners, color) in grown(&piece, scrap.place, 1.0) {
            view.glow(frame, corners.map(|p| add(scrap.turn.apply(p), scrap.place)), color);
        }
    }
}

struct Options {
    chase: bool,
    inverted: bool,
    paused: bool,
}

fn sky(palette: &Palette) -> Rgb {
    mix(palette.background, palette.named[palette::BLUE], 0.22)
}

fn view_of(ship: &Ship, chase: bool, palette: &Palette) -> View {
    let fog = Fog { color: sky(palette), start: 110.0, end: world::REACH as f32 * world::SQUARE - 6.0 };
    let sun = unit([0.45, 0.8, 0.3]);
    if chase {
        // Behind and above the ship, looking where it is going.
        let level = Turn { yaw: ship.turn.yaw, pitch: 0.0, roll: 0.0 }.ahead();
        let mut eye = [ship.place[0] - level[0] * 14.0, ship.place[1] + 4.0, ship.place[2] - level[2] * 14.0];
        eye[1] = eye[1].max(world::drawn_height(eye[0], eye[2]) + 1.5);
        View { eye, turn: Turn { yaw: ship.turn.yaw, pitch: ship.turn.pitch * 0.5 - 0.14, roll: 0.0 }, sun, fog }
    } else {
        // The eye looks a little below the nose, to see the ground when flying level.
        View { eye: ship.place, turn: Turn { roll: ship.turn.roll * 0.7, pitch: ship.turn.pitch - 0.1, ..ship.turn }, sun, fog }
    }
}

/// The pixel where a bolt fired now would end, if it is in the picture.
fn sight(frame: &Frame, view: &View, game: &Game) -> Option<(usize, usize)> {
    let [x, y] = view.project(frame, game.target())?;
    let inside = (0.0..frame.width as f32).contains(&x) && (0.0..frame.height as f32).contains(&y);
    inside.then_some((x as usize, y as usize))
}

/// How big the dots of the letters are, for a picture of this height.
fn letters(frame: &Frame) -> usize {
    (frame.height / 170).max(1)
}

fn draw_flight(frame: &mut Frame, game: &Game, options: &Options, palette: &Palette, fps: f32) {
    let ship = &game.ship;
    // A crash flashes the sky.
    let flash = ship.crashed.map_or(0.0, |since| (1.0 - since / 0.5).max(0.0));
    frame.clear(mix(sky(palette), palette.named[palette::RED], flash));
    let view = view_of(ship, options.chase, palette);
    world::draw(frame, &view, palette);
    draw_fight(frame, &view, game, palette);
    if options.chase && ship.crashed.is_none() {
        view.model(frame, &ship_model(palette), ship.place, ship.turn);
    }

    // A hit on the shield flashes everything.
    if game.flash > 0.0 {
        frame.tint(palette.named[palette::RED + 8], 0.55 * game.flash / game::FLASH);
    }

    // The sight: four short strokes around the place a bolt would end.
    if ship.crashed.is_none() && !options.paused && let Some((x, y)) = sight(frame, &view, game) {
        let (size, ink) = (letters(frame), palette.foreground);
        for (dx, dy, wide, high) in [(-4, 0, 3, 1), (2, 0, 3, 1), (0, -4, 1, 3), (0, 2, 1, 3)] {
            let (px, py) = (x as i32 + dx * size as i32, y as i32 + dy * size as i32);
            if px >= 0 && py >= 0 {
                frame.fill(px as usize, py as usize, wide * size, high * size, ink);
            }
        }
    }

    let (size, ink, grey) = (letters(frame), palette.foreground, palette.named[palette::GREY]);
    let line = 7 * size;
    let above = ship.place[1] - world::drawn_height(ship.place[0], ship.place[2]);
    let heading = ship.turn.yaw.to_degrees().rem_euclid(360.0);
    // The shield, as words and as a bar that empties.
    let low = game.shield <= game::FULL_SHIELD * 2 / 5;
    let shield_ink = if low { palette.named[palette::RED + 8] } else { palette.named[palette::GREEN + 8] };
    frame.write(size, size, &format!("SHIELD {:3}", game.shield), shield_ink, size);
    let bar = 40 * size;
    frame.fill(size, size + line + size, bar, 2 * size, mix(palette.background, [0; 3], 0.4));
    frame.fill(size, size + line + size, bar * game.shield as usize / game::FULL_SHIELD as usize, 2 * size, shield_ink);
    let score = format!("SCORE {}", game.score);
    frame.write_centered(size, &score, ink, size);
    let flight = format!("SPEED {:2.0}  HEIGHT {:3.0}  HEADING {:03.0}", ship.speed(), above.max(0.0), heading);
    frame.write(frame.width.saturating_sub(Frame::text_width(&flight, size) + size), size, &flight, ink, size);
    let rate = format!("{fps:.0} FPS");
    frame.write(frame.width.saturating_sub(Frame::text_width(&rate, size) + size), size + line + size, &rate, grey, size);

    let foot = frame.height.saturating_sub(line + size);
    let stick = if options.inverted { "ARROWS TURN/DIVE/CLIMB" } else { "ARROWS TURN/CLIMB/DIVE" };
    let help = format!("{stick}  W/S AHEAD/BACK  A/D SLIDE  R/F UP/DOWN  SPACE FIRE  V VIEW  I INVERT  P PAUSE  ESC QUIT");
    // On a narrow picture the help would be cut off, so it is left to the pause screen.
    if Frame::text_width(&help, size) + 2 * size <= frame.width {
        frame.write_centered(foot, &help, grey, size);
    }
    let middle = frame.height / 2;
    let big = size * 2;
    if ship.crashed.is_some() {
        let words = if game.shield == 0 { "SHOT DOWN" } else { "CRASHED" };
        frame.write_centered(middle.saturating_sub(10 * big), words, palette.named[palette::RED + 8], big);
        frame.write_centered(middle + 2 * big, "ENTER TO FLY AGAIN   ESC TO QUIT", ink, size);
    } else if options.paused {
        frame.write_centered(middle.saturating_sub(10 * big), "PAUSED", palette.named[palette::YELLOW + 8], big);
        let lines = [
            "ARROWS  TURN, CLIMB AND DIVE", "W / S  AHEAD AND BACK", "A / D  SLIDE LEFT AND RIGHT", "R / F  SLIDE UP AND DOWN",
            "SPACE  FIRE", "V  COCKPIT OR CHASE VIEW", "I  INVERT CLIMB AND DIVE", "- / =  FINER OR BIGGER PIXELS", "F11  FULL SCREEN OR WINDOW",
            "P  FLY ON", "ESC  QUIT",
        ];
        for (i, text) in lines.iter().enumerate() {
            frame.write_centered(middle + (i * (line + size)), text, ink, size);
        }
    }
}

/// Step 0 of the plan: a few solid shapes turning over a floor, to judge the look and the speed.
fn draw_shapes(frame: &mut Frame, time: f32, palette: &Palette, fps: f32) {
    let named = &palette.named;
    frame.clear(sky(palette));
    let fog = Fog { color: sky(palette), start: 40.0, end: 110.0 };
    let view = View { eye: [0.0, 9.0, -26.0], turn: Turn { yaw: 0.0, pitch: -0.28, roll: 0.0 }, sun: unit([0.45, 0.8, -0.3]), fog };
    for i in -9..9 {
        for j in -4..14 {
            let (x, z) = (i as f32 * 6.0, j as f32 * 6.0);
            let color = if (i + j) & 1 == 0 { named[palette::GREEN] } else { mix(named[palette::GREEN], palette.background, 0.35) };
            view.triangle(frame, [[x, 0.0, z], [x + 6.0, 0.0, z], [x + 6.0, 0.0, z + 6.0]], color);
            view.triangle(frame, [[x, 0.0, z], [x + 6.0, 0.0, z + 6.0], [x, 0.0, z + 6.0]], color);
        }
    }
    let mut cube = Vec::new();
    world::block(3.0, 3.0, 6.0, named[palette::MAGENTA], named[palette::RED], &mut cube);
    let mut pyramid = Vec::new();
    world::block(4.0, 0.0, 7.0, named[palette::YELLOW], named[palette::YELLOW], &mut pyramid);
    let mut tower = Vec::new();
    world::block(1.5, 1.0, 14.0, named[palette::CYAN], named[palette::BLUE], &mut tower);
    let spin = |rate: f32| Turn { yaw: time * rate, pitch: 0.0, roll: 0.0 };
    // They circle each other, so each passes in front of and behind the rest.
    for (k, model) in [&cube, &pyramid, &tower].into_iter().enumerate() {
        let angle = time * 0.6 + k as f32 * 2.094;
        view.model(frame, model, [angle.sin() * 9.0, 0.0, 12.0 + angle.cos() * 9.0], spin(0.9 + k as f32 * 0.4));
    }
    let ship = Turn { yaw: time * 1.3, pitch: (time * 0.7).sin() * 0.4, roll: (time * 1.1).sin() * 0.6 };
    view.model(frame, &ship_model(palette), add([0.0, 9.0, 12.0], [0.0, (time * 2.0).sin(), 0.0]), ship);
    let size = letters(frame);
    frame.write(size, size, "UNDERMINE RENDERER TEST   ESC QUIT", palette.foreground, size);
    let rate = format!("{fps:.0} FPS");
    frame.write(frame.width.saturating_sub(Frame::text_width(&rate, size) + size), size, &rate, palette.named[palette::GREY], size);
}

/// Renders a flight without a window and reports how long a frame takes.
fn bench(width: usize, height: usize, shot: Option<&str>) {
    let palette = Palette::of_the_theme().unwrap_or_default();
    let mut frame = Frame::new(width, height);
    let mut canvas = vec![0u32; width * 3 * height * 3];
    let mut game = Game::new();
    let options = Options { chase: true, inverted: false, paused: false };
    let (mut think, mut draw, mut copy) = (Duration::ZERO, Duration::ZERO, Duration::ZERO);
    let frames = 120;
    for i in 0..frames {
        // Fly ahead, sliding left and right, firing all the way.
        let strafe = if (i / 40) % 2 == 0 { 0.6 } else { -0.6 };
        let start = Instant::now();
        game.update(1.0 / 60.0, Controls { thrust: 1.0, strafe, fire: true, ..Controls::default() });
        think += start.elapsed();
        game.ship.crashed = None;
        game.shield = game::FULL_SHIELD;
        let start = Instant::now();
        draw_flight(&mut frame, &game, &options, &palette, 60.0);
        draw += start.elapsed();
        let start = Instant::now();
        frame.blit(&mut canvas, width * 3, height * 3, 3);
        copy += start.elapsed();
    }
    let each = |time: Duration| time.as_secs_f64() * 1000.0 / frames as f64;
    println!("{width}x{height} pixels, {frames} frames");
    println!("move {:.2} ms/frame, draw {:.2} ms/frame, copy to a window three times the size {:.2} ms/frame", each(think), each(draw), each(copy));
    if let Some(path) = shot {
        std::fs::write(path, frame.ppm()).expect("could not write the picture");
        let picture = |name: &str, game: &Game, options: Options| {
            let mut frame = Frame::new(width, height);
            draw_flight(&mut frame, game, &options, &palette, 60.0);
            std::fs::write(format!("{path}.{name}.ppm"), frame.ppm()).unwrap();
        };
        picture("cockpit", &game, Options { chase: false, ..options });
        picture("start", &Game::new(), Options { chase: false, ..options });
        picture("paused", &Game::new(), Options { chase: false, paused: true, ..options });
        // A staged fight, near and at long range, from both cameras.
        for (away, chase, name) in [(70.0, false, "fight"), (70.0, true, "fight-chase"), (140.0, false, "far"), (140.0, true, "far-chase")] {
            picture(name, &Game::staged(away), Options { chase, ..options });
        }
        let mut shapes = Frame::new(width, height);
        draw_shapes(&mut shapes, 1.4, &palette, 60.0);
        std::fs::write(format!("{path}.shapes.ppm"), shapes.ppm()).unwrap();
    }
}

const HELP: &str = "undermine                 fly, full screen
undermine --window        fly in a window
undermine --shapes        the renderer test
undermine --bench [WIDTH HEIGHT [PICTURE.ppm]]   time the renderer without a window, and write pictures
undermine --sound-check   say whether sound can play
undermine --frames N      quit after N frames, for testing

Arrows turn, climb and dive. W/S ahead and back, A/D slide left and right, R/F slide up and down.
Space fires. V view, I invert, P pause, - and = pixel size, F11 full screen, Esc quit.";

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
    if flag("--sound-check") {
        let mut audio = Audio::new();
        std::thread::sleep(Duration::from_millis(300));
        audio.engine(0.5);
        for noise in [Noise::Blip, Noise::Fire, Noise::TurretFire, Noise::ShieldHit, Noise::Explosion] {
            audio.play(noise);
            std::thread::sleep(Duration::from_millis(500));
        }
        return println!("{}", if audio.works() { "sound is playing through pw-cat" } else { "no sound: pw-cat did not start or stopped" });
    }
    let shapes = flag("--shapes");
    let frames_wanted: Option<usize> = after("--frames").and_then(|rest| rest.first()?.parse().ok());

    let mut window = match Window::open("Undermine", "terminal-arcade.undermine", !flag("--window")) {
        Ok(window) => window,
        Err(trouble) => {
            eprintln!("undermine: {trouble}");
            std::process::exit(1);
        }
    };
    let audio = Audio::new();
    let mut palette = Palette::of_the_theme().unwrap_or_default();
    let mut input = Input::default();
    let mut game = Game::new();
    let mut options = Options { chase: false, inverted: false, paused: false };
    // How many of the window's pixels make one of ours: none chosen yet.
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
        for code in std::mem::take(&mut input.pressed) {
            match code {
                key::ESCAPE => break 'game,
                key::V => options.chase = !options.chase,
                key::I => options.inverted = !options.inverted,
                key::P if game.ship.crashed.is_none() => options.paused = !options.paused,
                key::ENTER if game.ship.crashed.is_some() => game = Game::new(),
                key::F11 => window.set_fullscreen(!window.is_fullscreen()),
                // Finer pixels, as shrinking the text did in a terminal, or bigger ones.
                key::MINUS => scale = scale.saturating_sub(1).max(1),
                key::EQUAL => scale = (scale + 1).min(12),
                _ => {}
            }
        }
        // The theme's colors again now and then, so a theme switch shows in the game.
        if now - themed > 1.5 {
            themed = now;
            palette = Palette::of_the_theme().unwrap_or(palette);
        }

        // To begin with, pixels big enough that the picture is around 360 of them high.
        if scale == 0 {
            scale = ((window.height + 200) / 400).max(1);
        }
        let (width, height) = (window.width.div_ceil(scale), window.height.div_ceil(scale));
        if (width, height) != (frame.width, frame.height) {
            frame = Frame::new(width, height);
        }

        if shapes {
            draw_shapes(&mut frame, now, &palette, fps);
        } else {
            if !options.paused {
                let climb = input.axis(key::UP, key::DOWN) * if options.inverted { -1.0 } else { 1.0 };
                game.update(dt, Controls {
                    turn: input.axis(key::RIGHT, key::LEFT),
                    climb,
                    thrust: input.axis(key::W, key::S),
                    strafe: input.axis(key::D, key::A),
                    lift: input.axis(key::R, key::F),
                    fire: input.held(key::SPACE) || input.held(key::LEFT_CONTROL),
                });
            }
            for event in game.events.drain(..) {
                audio.play(match event {
                    Event::Fired => Noise::Fire,
                    Event::TurretFired => Noise::TurretFire,
                    Event::TurretHit => Noise::Blip,
                    Event::ShieldHit => Noise::ShieldHit,
                    Event::TurretDestroyed => Noise::Explosion,
                    Event::Crashed => Noise::Crash,
                });
            }
            let quiet = options.paused || game.ship.crashed.is_some();
            audio.engine(if quiet { -1.0 } else { 0.15 + 0.85 * game.ship.speed() / game::FASTEST });
            draw_flight(&mut frame, &game, &options, &palette, fps);
        }

        let (wide, high) = (window.width, window.height);
        match window.canvas() {
            Some(canvas) => {
                frame.blit(canvas, wide, high, scale);
                // This waits for the monitor, which sets the pace.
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
        eprintln!("undermine: {trouble}");
        std::process::exit(1);
    }
    if frames_wanted.is_some() {
        println!("{frames} frames in {:.2} seconds, {}x{} window, pixels {scale} big", start.elapsed().as_secs_f32(), window.width, window.height);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Flies for a moment with a stick held, fires one bolt, and checks at every frame of its
    /// flight from `after` seconds on that it is seen where the sight was when it was fired.
    fn follow_a_bolt(turn: f32, climb: f32, chase: bool, after: f32) {
        let palette = Palette::default();
        let frame = Frame::new(200, 120);
        let mut game = Game::new();
        // High up, so that nothing is in the way, and still, so the eye stays where it is.
        game.ship.place[1] = 95.0;
        game.ship.velocity = [0.0; 3];
        for _ in 0..10 {
            game.update(1.0 / 30.0, Controls { turn, climb: climb * 0.4, ..Controls::default() });
        }
        let view = view_of(&game.ship, chase, &palette);
        let place = game.ship.place;
        let [x, y] = view.project(&frame, game.target()).expect("the sight is ahead");
        assert!(sight(&frame, &view, &game).is_some(), "the sight is off the screen: {x} {y}");
        // A frame of no length fires a bolt and moves nothing.
        game.update(0.0, Controls { fire: true, ..Controls::default() });
        assert_eq!((game.bolts.len(), game.ship.place), (1, place));
        let (mut time, mut looked) = (0.0, 0);
        while !game.bolts.is_empty() {
            if time >= after {
                looked += 1;
                let [bx, by] = view.project(&frame, game.bolts[0].place).unwrap();
                assert!((bx - x).abs() < 1.5 && (by - y).abs() < 1.5, "bolt at {bx} {by} after {time}, sight at {x} {y}");
            }
            game.update(1.0 / 30.0, Controls::default());
            time += 1.0 / 30.0;
        }
        assert!(looked >= 8, "the bolt met something");
    }

    #[test]
    fn bolts_go_where_the_sight_is() {
        for (turn, climb) in [(0.0, 0.0), (0.0, 1.0), (1.0, 0.0), (-1.0, 1.0)] {
            // From the cockpit the bolt is on the sight all the way.
            follow_a_bolt(turn, climb, false, 0.05);
            // From behind and above, it closes on the sight as it goes, and in a climb the
            // camera is farther off the nose's line, so look at the last part of its flight.
            follow_a_bolt(turn, climb, true, 1.2);
        }
    }

    #[test]
    fn the_sight_lies_on_a_near_target_in_both_views() {
        let palette = Palette::default();
        let frame = Frame::new(200, 120);
        for away in [40.0, 70.0, 140.0] {
            let game = Game::staged(away);
            let end = game.target();
            let gap = dot(sub(end, game.ship.place), sub(end, game.ship.place)).sqrt();
            assert!((gap - away).abs() < 8.0, "the sight is {gap} away, the turret {away}");
            for chase in [false, true] {
                let view = view_of(&game.ship, chase, &palette);
                let (px, py) = sight(&frame, &view, &game).unwrap();
                let [x, y] = view.project(&frame, end).unwrap();
                assert!((px as f32 - x).abs() <= 1.0 && (py as f32 - y).abs() <= 1.0);
            }
        }
    }
}
