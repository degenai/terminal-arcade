mod game;
mod input;
mod render;
mod sound;
mod term;

use game::{Controls, Game};
use input::{Input, Key};
use std::io::Write as _;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn show(text: &str) {
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(text.as_bytes());
    let _ = stdout.flush();
}

fn main() {
    let Some(raw) = term::RawMode::enable() else {
        eprintln!("wiretank: this needs to run in a terminal");
        std::process::exit(1);
    };
    // The alternate screen with the cursor hidden. Then ask for key releases
    // (the kitty keyboard protocol), and ask whether that was understood.
    show("\x1b[?1049h\x1b[?25l\x1b[2J\x1b[>11u\x1b[?u");

    let mut audio = sound::Audio::new();
    let models = render::Models::new();
    let seed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |t| t.as_nanos() as u64);
    let mut game = Game::new(seed);
    let mut input = Input::default();
    let mut canvas = render::Canvas::new(1, 1);
    let mut frame = String::new();
    let mut bytes = [0u8; 256];
    let mut paused = false;
    let start = Instant::now();
    let mut last = 0.0f32;

    'game: loop {
        let began = Instant::now();
        let now = start.elapsed().as_secs_f32();
        let dt = (now - last).min(0.1);
        last = now;

        let count = term::read_keys(&mut bytes);
        input.feed(&bytes[..count], now);
        for key in input.pressed.drain(..) {
            match key {
                Key::Quit => break 'game,
                Key::Pause if !game.over => paused = !paused,
                Key::Restart => {
                    game = Game::new(game.seed());
                    paused = false;
                }
                _ => {}
            }
        }
        if paused {
            input.release_all();
        } else {
            let axis = |plus, minus| input.held(plus, now) as i8 as f32 - input.held(minus, now) as i8 as f32;
            let controls = Controls {
                forward: axis(Key::Forward, Key::Back),
                turn: axis(Key::Right, Key::Left),
                fire: input.held(Key::Fire, now),
            };
            game.update(dt, &controls);
        }
        for sound in game.sounds.drain(..) {
            audio.play(sound);
        }

        let (columns, rows) = term::size();
        if (columns, rows) != (canvas.columns, canvas.rows) {
            canvas = render::Canvas::new(columns, rows);
        }
        render::render(&mut canvas, &game, &models, paused);
        canvas.emit(&mut frame);
        show(&frame);

        std::thread::sleep(Duration::from_millis(33).saturating_sub(began.elapsed()));
    }

    // Undo the key reporting, show the cursor, and leave the alternate screen.
    show("\x1b[<u\x1b[?25h\x1b[?1049l");
    drop(raw);
    println!("Score {}.{}", game.score, if audio.works() { "" } else { " (No sound player was found.)" });
}
