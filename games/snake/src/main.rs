mod game;
mod term;

use game::{Dir, Game, State};
use std::fmt::Write as _;
use std::io::Write as _;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const WIDTH: i16 = 28;
const HEIGHT: i16 = 18;

enum Key {
    Turn(Dir),
    Pause,
    Restart,
    Quit,
}

/// Arrow keys arrive as ESC [ A..D.
fn parse_keys(bytes: &[u8], keys: &mut Vec<Key>) {
    let mut i = 0;
    while i < bytes.len() {
        let key = match bytes[i] {
            0x1b if i + 2 < bytes.len() && bytes[i + 1] == b'[' => {
                i += 2;
                match bytes[i] {
                    b'A' => Some(Key::Turn(Dir::Up)),
                    b'B' => Some(Key::Turn(Dir::Down)),
                    b'C' => Some(Key::Turn(Dir::Right)),
                    b'D' => Some(Key::Turn(Dir::Left)),
                    _ => None,
                }
            }
            b'w' | b'k' => Some(Key::Turn(Dir::Up)),
            b's' | b'j' => Some(Key::Turn(Dir::Down)),
            b'a' | b'h' => Some(Key::Turn(Dir::Left)),
            b'd' | b'l' => Some(Key::Turn(Dir::Right)),
            b'p' | b' ' => Some(Key::Pause),
            b'r' => Some(Key::Restart),
            b'q' | 3 => Some(Key::Quit), // 3 is Ctrl-C
            _ => None,
        };
        keys.extend(key);
        i += 1;
    }
}

fn tick(score: u32) -> Duration {
    Duration::from_millis(130u64.saturating_sub(score as u64 * 2).max(60))
}

fn render(game: &Game, best: u32, paused: bool, out: &mut String) {
    const END: &str = "\x1b[K\r\n";
    out.clear();
    out.push_str("\x1b[H");
    let _ = write!(out, " \x1b[1mSNAKE\x1b[0m   score {}   best {}{END}", game.score, best);
    let bar = "──".repeat(game.width as usize);
    let _ = write!(out, "\x1b[2m┌{bar}┐\x1b[0m{END}");
    for y in 0..game.height {
        out.push_str("\x1b[2m│\x1b[0m");
        for x in 0..game.width {
            let cell = (x, y);
            if game.snake[0] == cell {
                let color = if game.state == State::Dead { 31 } else { 92 };
                let _ = write!(out, "\x1b[{color}m██\x1b[0m");
            } else if game.snake.contains(&cell) {
                out.push_str("\x1b[32m▓▓\x1b[0m");
            } else if game.food == cell && game.state != State::Won {
                out.push_str("\x1b[91m● \x1b[0m");
            } else {
                out.push_str("  ");
            }
        }
        let _ = write!(out, "\x1b[2m│\x1b[0m{END}");
    }
    let _ = write!(out, "\x1b[2m└{bar}┘\x1b[0m{END}");
    let status = match game.state {
        State::Dead => " \x1b[31mGame over.\x1b[0m  r restart   q quit",
        State::Won => " \x1b[92mYou filled the board!\x1b[0m  r restart   q quit",
        State::Playing if paused => " \x1b[33mPaused.\x1b[0m  p resume   q quit",
        State::Playing => " \x1b[2marrows / wasd move   p pause   q quit\x1b[0m",
    };
    let _ = write!(out, "{status}\x1b[K\x1b[J");
}

fn show(text: &str) {
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(text.as_bytes());
    let _ = stdout.flush();
}

fn main() {
    let Some(raw) = term::RawMode::enable() else {
        eprintln!("snake: this needs to run in a terminal");
        std::process::exit(1);
    };
    // The alternate screen, with the cursor hidden.
    show("\x1b[?1049h\x1b[?25l\x1b[2J");

    let seed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |t| t.as_nanos() as u64);
    let mut game = Game::new(WIDTH, HEIGHT, seed);
    let mut best = 0;
    let mut paused = false;
    let mut frame = String::new();
    let mut bytes = [0u8; 64];
    let mut keys = Vec::new();
    let mut last_step = Instant::now();
    let mut dirty = true;

    'game: loop {
        let count = term::read_keys(&mut bytes);
        parse_keys(&bytes[..count], &mut keys);
        for key in keys.drain(..) {
            match key {
                Key::Quit => break 'game,
                Key::Turn(dir) if !paused => game.turn(dir),
                Key::Turn(_) => {}
                Key::Pause if game.state == State::Playing => {
                    paused = !paused;
                    last_step = Instant::now();
                    dirty = true;
                }
                Key::Pause => {}
                Key::Restart => {
                    game = Game::new(WIDTH, HEIGHT, game.seed());
                    paused = false;
                    last_step = Instant::now();
                    dirty = true;
                }
            }
        }
        if !paused && game.state == State::Playing && last_step.elapsed() >= tick(game.score) {
            last_step = Instant::now();
            game.step();
            best = best.max(game.score);
            dirty = true;
        }
        if dirty {
            render(&game, best, paused, &mut frame);
            show(&frame);
            dirty = false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    show("\x1b[?25h\x1b[?1049l");
    drop(raw);
    println!("Score {}, best {best}.", game.score);
}
