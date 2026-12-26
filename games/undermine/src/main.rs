mod audio;
mod input;
mod palette;
mod raster;
mod term;
mod world;

use audio::{Audio, Noise};
use input::{Input, Key};
use palette::Palette;
use raster::{Fog, Frame, Rgb, Turn, Vec3, View, add, mix, unit};
use std::io::Write as _;
use std::time::{Duration, Instant};

const SLOWEST: f32 = 18.0;
const FASTEST: f32 = 80.0;

struct Ship {
    place: Vec3,
    turn: Turn,
    speed: f32,
    /// Counts up from the moment of a crash.
    crashed: Option<f32>,
}

impl Ship {
    fn new() -> Ship {
        // Start over low ground, so there is something to see and room to learn.
        let x = (0..400).map(|i| i as f32 * 9.0).find(|x| (6.0..14.0).contains(&world::height(*x, 0.0))).unwrap_or(0.0);
        Ship { place: [x, world::height(x, 0.0) + 24.0, 0.0], turn: Turn::default(), speed: 36.0, crashed: None }
    }

    /// Flies for `dt` seconds. Returns true at the moment of a crash.
    fn fly(&mut self, dt: f32, turn: f32, climb: f32, throttle: f32) -> bool {
        if let Some(since) = &mut self.crashed {
            *since += dt;
            return false;
        }
        self.turn.yaw = (self.turn.yaw + turn * 1.2 * dt).rem_euclid(std::f32::consts::TAU);
        if climb != 0.0 {
            self.turn.pitch = (self.turn.pitch + climb * 1.1 * dt).clamp(-1.1, 1.1);
        } else {
            // With the stick let go, the nose drifts back to level.
            self.turn.pitch -= self.turn.pitch.clamp(-0.4 * dt, 0.4 * dt);
        }
        // Bank into the turn: a turn to the right drops the right wing.
        self.turn.roll += (-turn * 0.55 - self.turn.roll) * (6.0 * dt).min(1.0);
        self.speed = (self.speed + throttle * 26.0 * dt).clamp(SLOWEST, FASTEST);
        let ahead = self.turn.ahead();
        for axis in 0..3 {
            self.place[axis] += ahead[axis] * self.speed * dt;
        }
        self.place[1] = self.place[1].min(world::CEILING);
        if world::solid(self.place) {
            self.crashed = Some(0.0);
            return true;
        }
        false
    }

    fn model(palette: &Palette) -> Vec<([Vec3; 3], Rgb)> {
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

fn draw_flight(frame: &mut Frame, ship: &Ship, options: &Options, palette: &Palette, fps: f32) {
    // A crash flashes the sky.
    let flash = ship.crashed.map_or(0.0, |since| (1.0 - since / 0.5).max(0.0));
    frame.clear(mix(sky(palette), palette.named[palette::RED], flash));
    let view = view_of(ship, options.chase, palette);
    world::draw(frame, &view, palette);
    if options.chase && ship.crashed.is_none() {
        view.model(frame, &Ship::model(palette), ship.place, ship.turn);
    }

    let ink = palette.foreground;
    let above = ship.place[1] - world::drawn_height(ship.place[0], ship.place[2]);
    let heading = ship.turn.yaw.to_degrees().rem_euclid(360.0);
    frame.print(1, 0, &format!(" UNDERMINE   speed {:3.0}   height {:3.0}   heading {:03.0} ", ship.speed, above.max(0.0), heading), ink);
    let rate = format!(" {fps:.0} fps ");
    frame.print(frame.columns.saturating_sub(rate.len() + 1), 0, &rate, palette.named[palette::GREY]);
    let last = frame.rows.saturating_sub(1);
    let stick = if options.inverted { "W/S dive/climb" } else { "W/S climb/dive" };
    frame.print(1, last, &format!(" {stick}   A/D turn   R/F speed   V view   I invert   P pause   Q quit "), palette.named[palette::GREY]);
    let middle = frame.rows / 2;
    if ship.crashed.is_some() {
        frame.print_centered(middle - 1, "  CRASHED  ", palette.named[palette::RED + 8]);
        frame.print_centered(middle + 1, "  Enter to fly again   Q quit  ", ink);
    } else if options.paused {
        frame.print_centered(middle - 1, "  PAUSED  ", palette.named[palette::YELLOW + 8]);
    } else if !options.chase {
        frame.print(frame.columns / 2, middle + frame.rows / 12, "+", ink);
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
    view.model(frame, &Ship::model(palette), add([0.0, 9.0, 12.0], [0.0, (time * 2.0).sin(), 0.0]), ship);
    frame.print(1, 0, " UNDERMINE renderer test   Q quit ", palette.foreground);
    let rate = format!(" {fps:.0} fps ");
    frame.print(frame.columns.saturating_sub(rate.len() + 1), 0, &rate, palette.named[palette::GREY]);
}

fn show(text: &str) {
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(text.as_bytes());
    let _ = stdout.flush();
}

/// Renders a flight without a terminal and reports how long a frame takes and how much it sends.
fn bench(columns: usize, rows: usize, shot: Option<&str>) {
    let palette = Palette::default();
    let mut frame = Frame::new(columns, rows);
    let mut ship = Ship::new();
    let options = Options { chase: true, inverted: false, paused: false };
    let mut out = String::new();
    let (mut draw, mut send, mut bytes) = (Duration::ZERO, Duration::ZERO, 0);
    let frames = 120;
    for i in 0..frames {
        // Weave left and right, as a player would.
        let turn = if (i / 40) % 2 == 0 { 0.6 } else { -0.6 };
        ship.fly(1.0 / 30.0, turn, 0.0, 0.0);
        ship.crashed = None;
        let start = Instant::now();
        draw_flight(&mut frame, &ship, &options, &palette, 30.0);
        draw += start.elapsed();
        let start = Instant::now();
        frame.emit(&mut out);
        send += start.elapsed();
        bytes += out.len();
    }
    println!("{columns}x{rows} cells ({}x{} pixels), {frames} frames", frame.width, frame.height);
    println!("draw {:.2} ms/frame, encode {:.2} ms/frame, {} KB/frame sent", draw.as_secs_f64() * 1000.0 / frames as f64, send.as_secs_f64() * 1000.0 / frames as f64, bytes / frames / 1024);
    if let Some(path) = shot {
        std::fs::write(path, frame.ppm()).expect("could not write the picture");
        let mut cockpit = Frame::new(columns, rows);
        draw_flight(&mut cockpit, &ship, &Options { chase: false, ..options }, &palette, 30.0);
        std::fs::write(format!("{path}.cockpit.ppm"), cockpit.ppm()).unwrap();
        let mut shapes = Frame::new(columns, rows);
        draw_shapes(&mut shapes, 1.4, &palette, 30.0);
        std::fs::write(format!("{path}.shapes.ppm"), shapes.ppm()).unwrap();
    }
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| arguments.iter().any(|a| a == name);
    if flag("--help") {
        println!("undermine            fly\nundermine --shapes   the renderer test\nundermine --bench [COLUMNS ROWS [PICTURE.ppm]]   time the renderer without a terminal\nundermine --sound-check   say whether sound can play");
        return;
    }
    if flag("--bench") {
        let number = |i: usize, default: usize| arguments.get(i).and_then(|a| a.parse().ok()).unwrap_or(default);
        bench(number(1, 200), number(2, 60), arguments.get(3).map(String::as_str));
        return;
    }
    if flag("--sound-check") {
        let mut audio = Audio::new();
        audio.engine(0.5);
        std::thread::sleep(Duration::from_millis(600));
        audio.play(Noise::Blip);
        std::thread::sleep(Duration::from_millis(300));
        println!("{}", if audio.works() { "sound is playing through pw-cat" } else { "no sound: pw-cat did not start or stopped" });
        return;
    }
    let shapes = flag("--shapes");

    let Some(raw) = term::RawMode::enable() else {
        eprintln!("undermine: this needs to run in a terminal");
        std::process::exit(1);
    };
    // The alternate screen with the cursor hidden; key releases (the kitty keyboard protocol)
    // and a question whether that was understood; and a question about the theme's colors.
    show(&format!("\x1b[?1049h\x1b[?25l\x1b[2J\x1b[>11u\x1b[?u{}", Palette::question()));

    let audio = Audio::new();
    let mut palette = Palette::default();
    let mut input = Input::default();
    let mut ship = Ship::new();
    let mut options = Options { chase: false, inverted: false, paused: false };
    let mut frame = Frame::new(1, 1);
    let mut out = String::new();
    let mut bytes = [0u8; 1024];
    let start = Instant::now();
    let (mut last, mut asked, mut redrawn, mut fps) = (0.0f32, 0.0f32, 0.0f32, 30.0f32);

    'game: loop {
        let began = Instant::now();
        let now = start.elapsed().as_secs_f32();
        let dt = (now - last).min(0.1);
        last = now;
        fps += (1.0 / dt.max(0.001) - fps) * 0.05;

        // A new picture when the window changes size, before anything is drawn on the old one.
        let (columns, rows) = term::size();
        if (columns, rows) != (frame.columns, frame.rows) {
            frame = Frame::new(columns, rows);
        }

        let count = term::read_keys(&mut bytes);
        input.feed(&bytes[..count], now);
        for answer in input.answers.drain(..) {
            palette.answer(&answer);
        }
        for key in input.pressed.drain(..) {
            match key {
                Key::Quit => break 'game,
                Key::Camera => options.chase = !options.chase,
                Key::Invert => options.inverted = !options.inverted,
                Key::Pause if ship.crashed.is_none() => options.paused = !options.paused,
                Key::Again if ship.crashed.is_some() => ship = Ship::new(),
                _ => {}
            }
        }

        if shapes {
            draw_shapes(&mut frame, now, &palette, fps);
        } else {
            if options.paused {
                input.release_all();
            } else {
                let climb = input.axis(Key::Up, Key::Down, now) * if options.inverted { -1.0 } else { 1.0 };
                if ship.fly(dt, input.axis(Key::Right, Key::Left, now), climb, input.axis(Key::Faster, Key::Slower, now)) {
                    audio.play(Noise::Crash);
                }
            }
            let quiet = options.paused || ship.crashed.is_some();
            audio.engine(if quiet { -1.0 } else { (ship.speed - SLOWEST) / (FASTEST - SLOWEST) });
            draw_flight(&mut frame, &ship, &options, &palette, fps);
        }

        // Now and then, send everything again in case something else wrote on the screen,
        // and ask for the colors again in case the theme changed.
        if now - redrawn > 3.0 {
            redrawn = now;
            frame.forget();
        }
        frame.emit(&mut out);
        if now - asked > 1.5 {
            asked = now;
            out.push_str(&Palette::question());
        }
        show(&out);
        std::thread::sleep(Duration::from_millis(33).saturating_sub(began.elapsed()));
    }

    // Undo the colors and the key reporting, show the cursor, and leave the alternate screen.
    drop(audio);
    show("\x1b[0m\x1b[<u\x1b[?25h\x1b[?1049l");
    drop(raw);
}

