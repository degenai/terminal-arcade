//! Sand Reckoner: sand that computes as it settles.
//!
//! Every grain that comes to rest takes its color from the three grains it lies on, so the
//! heaps work out figures while they grow, and slides, drains and a floor that changes sides
//! break the figures up for later grains to carry on from.

mod draw;
mod palette;
mod window;
mod world;

use draw::Paint;
use palette::Palette;
use std::time::{Duration, Instant};
use window::{Event, Window};
use world::{Down, STEPS_A_SECOND, World};

/// Linux's numbers for the keys and buttons in use.
mod key {
    pub const ESCAPE: u32 = 1;
    pub const R: u32 = 19;
    pub const P: u32 = 25;
    pub const H: u32 = 35;
    pub const SPACE: u32 = 57;
    pub const F11: u32 = 87;
    pub const UP: u32 = 103;
    pub const LEFT: u32 = 105;
    pub const RIGHT: u32 = 106;
    pub const DOWN: u32 = 108;
    pub const LEFT_BUTTON: u32 = 272;
    pub const RIGHT_BUTTON: u32 = 273;
}

const HELP: &str = "ARROWS TURN THE WORLD    SPACE NEW RULE    MOUSE DIG AND POUR    R RESTART    P PAUSE    F11 FULL SCREEN    H HELP    ESC QUIT";
/// How long the help and the pointer's ring stay, in seconds, the last of them fading.
const HELP_TIME: f32 = 9.0;
const RING_TIME: f32 = 2.0;
/// Reach of the pointer, in grains.
const REACH: f32 = 11.0;
/// The part of a sixtieth of a second that may go to moving sand; drawing needs the rest.
const MOST_STEPPING: Duration = Duration::from_millis(8);
/// Steps for each picture on a monitor that shows sixty a second.
const STEPS_A_FRAME: u32 = STEPS_A_SECOND / 60;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let after = |flag: &str| arguments.iter().position(|a| a == flag).map(|at| &arguments[at + 1..]);
    let result = match after("--bench") {
        Some(rest) => bench(rest),
        None => {
            let frames = after("--frames").map(|rest| rest.first().and_then(|n| n.parse::<u64>().ok()));
            match frames {
                Some(None) => Err("--frames needs a number".to_owned()),
                frames => show(!arguments.iter().any(|a| a == "--window"), frames.flatten()),
            }
        }
    };
    if let Err(trouble) = result {
        eprintln!("sand-reckoner: {trouble}");
        std::process::exit(1);
    }
}

/// 1 until the last second of `whole`, then down to 0.
fn fading(since: Instant, whole: f32) -> f32 {
    (whole - since.elapsed().as_secs_f32()).clamp(0.0, 1.0)
}

fn seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |t| t.as_nanos() as u64)
}

/// Runs in a window, until it is closed or `frames` have been shown.
fn show(fullscreen: bool, frames: Option<u64>) -> Result<(), String> {
    let mut window = Window::open("Sand Reckoner", "sand-reckoner", fullscreen)?;
    let mut palette = Palette::of_the_theme().unwrap_or_default();
    let mut paint = Paint::new(&palette);
    let (w, h) = draw::cells(window.width, window.height);
    let mut world = World::new(w, h, seed());
    let started = Instant::now();
    let (mut looked, mut helped, mut moved) = (started, started, None);
    let (mut last, mut owed) = (started, 0.0f32);
    let (mut paused, mut digging, mut pouring) = (false, false, false);
    let mut pointer = None;
    let mut shown = 0u64;
    'frames: while frames.is_none_or(|n| shown < n) {
        for event in std::mem::take(&mut window.events) {
            match event {
                Event::Closed => break 'frames,
                Event::Pointer { x, y } => (pointer, moved) = (Some((x, y)), Some(Instant::now())),
                Event::PointerGone => (pointer, digging, pouring) = (None, false, false),
                Event::Button { code: key::LEFT_BUTTON, down } => digging = down,
                Event::Button { code: key::RIGHT_BUTTON, down } => pouring = down,
                Event::Key { code, down: true } => match code {
                    key::ESCAPE => break 'frames,
                    key::F11 => window.set_fullscreen(!window.is_fullscreen()),
                    key::P => paused = !paused,
                    key::R => world = World::new(world.width, world.height, seed()),
                    key::H => helped = Instant::now(),
                    key::SPACE => world.next_age(),
                    key::DOWN => world.turn(Down::South),
                    key::LEFT => world.turn(Down::West),
                    key::UP => world.turn(Down::North),
                    key::RIGHT => world.turn(Down::East),
                    _ => {}
                },
                _ => {}
            }
        }
        if looked.elapsed() > Duration::from_secs(1) {
            looked = Instant::now();
            // A theme that can't be read just now, as while it is being replaced, changes nothing.
            if let Some(now) = Palette::of_the_theme().filter(|now| *now != palette) {
                palette = now;
                paint = Paint::new(&palette);
            }
        }
        let (width, height) = (window.width, window.height);
        let (w, h) = draw::cells(width, height);
        if (world.width, world.height) != (w.max(8), h.max(8)) {
            world = world.resized(w, h);
        }

        // As many steps as time has passed, so that the sand falls equally fast on any
        // monitor; but if the machine can't keep up, the sand slows down and the picture does not.
        owed += last.elapsed().as_secs_f32() * STEPS_A_SECOND as f32;
        last = Instant::now();
        owed = owed.min(STEPS_A_FRAME as f32 * 1.5);
        let size = draw::grain_size(height) as f32;
        while owed >= 1.0 {
            owed -= 1.0;
            // When the whole heap comes down at once, it does so a little slower than life.
            if last.elapsed() > MOST_STEPPING {
                break;
            }
            if paused {
                continue;
            }
            if let Some((x, y)) = pointer {
                if digging {
                    world.dig(x / size, y / size, REACH);
                }
                if pouring {
                    world.sprinkle(x / size, y / size, REACH);
                }
            }
            world.step();
        }

        let Some(canvas) = window.canvas() else {
            // The desktop still holds both pictures, as when the window is out of sight.
            window.wait(Duration::from_millis(5));
            continue;
        };
        paint.draw(&world, canvas, width, height);
        if let (Some(at), Some(moved)) = (pointer, moved) {
            let strength = if digging || pouring { 1.0 } else { fading(moved, RING_TIME) };
            paint.ring(canvas, width, at, REACH * size, strength * 0.8);
        }
        paint.caption(canvas, width, HELP, fading(helped, HELP_TIME) * 0.8);
        window.present();
        shown += 1;
    }
    if frames.is_some() {
        println!("{shown} frames, {:.2} seconds, {}x{}", started.elapsed().as_secs_f32(), window.width, window.height);
    }
    window.trouble.take().map_or(Ok(()), Err)
}

/// Runs without a window as fast as it goes, and says how long the parts took.
/// The arguments, all optional: width, height, seconds of the sand's time, a picture's name.
fn bench(arguments: &[String]) -> Result<(), String> {
    let number = |at: usize, otherwise: usize| match arguments.get(at) {
        Some(text) => text.parse::<usize>().ok().filter(|n| *n > 0).ok_or(format!("--bench: {text} is not a size or a time")),
        None => Ok(otherwise),
    };
    let (width, height, seconds) = (number(0, 2560)?, number(1, 1440)?, number(2, 30)?);
    let stem = arguments.get(3).map(|name| name.trim_end_matches(".ppm"));
    let paint = Paint::new(&Palette::of_the_theme().unwrap_or_default());
    let (w, h) = draw::cells(width, height);
    let mut world = World::new(w, h, 1);
    let mut canvas = vec![0u32; width * height];
    let (mut stepping, mut drawing) = (Vec::new(), Vec::new());
    for frame in 1..=seconds * 60 {
        let start = Instant::now();
        (0..STEPS_A_FRAME).for_each(|_| world.step());
        let stepped = Instant::now();
        paint.draw(&world, &mut canvas, width, height);
        if frame < HELP_TIME as usize * 60 {
            paint.caption(&mut canvas, width, HELP, 0.8);
        }
        stepping.push((stepped - start).as_secs_f32() * 1000.0);
        drawing.push(stepped.elapsed().as_secs_f32() * 1000.0);
        let second = frame / 60;
        let wanted = [2, 10, 30].contains(&second) || second % 60 == 0 || second == seconds;
        if let Some(stem) = stem.filter(|_| frame % 60 == 0 && wanted) {
            let name = format!("{stem}-{second:04}s.ppm");
            let mut bytes = format!("P6\n{width} {height}\n255\n").into_bytes();
            bytes.extend(canvas.iter().flat_map(|pixel| [(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8]));
            std::fs::write(&name, bytes).map_err(|e| format!("{name}: {e}"))?;
            println!("{name}: rule {:?}, down is {:?}, {} in the air, {} awake, {} in the hopper", world.age.rule, world.down, world.motes.len(), world.awake(), world.hopper);
        }
    }
    println!("{width}x{height} pixels, {w}x{h} cells, {} grains, {seconds} seconds of sand", world.grains());
    let whole: Vec<f32> = stepping.iter().zip(&drawing).map(|(a, b)| a + b).collect();
    let late = whole.iter().filter(|t| **t > 1000.0 / 60.0).count();
    for (name, mut times, parts) in [("one step", stepping, STEPS_A_FRAME as f32), ("drawing", drawing, 1.0), ("whole frame", whole, 1.0)] {
        times.sort_by(f32::total_cmp);
        let at = |part: f32| times[((times.len() - 1) as f32 * part) as usize] / parts;
        let mean = times.iter().sum::<f32>() / times.len() as f32 / parts;
        println!("{name}: {mean:.2} ms on average, {:.2} at the 99th percentile, {:.2} at worst", at(0.99), at(1.0));
    }
    println!("{late} of {} frames took longer than a sixtieth of a second", seconds * 60);
    Ok(())
}
