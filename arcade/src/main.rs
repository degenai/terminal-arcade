//! Terminal Arcade: a menu of the games in ~/Games/arcade.
//!
//! Each game is a folder there, `<name>/`, holding its program, `<name>`, and `about.txt`
//! (the title on the first line, a sentence about it on the second, and for a game drawn in
//! pixels a third line such as `text size 4`: such a game opens in its own fullscreen terminal
//! window with text that small, because its pixels are as big as the text).
//!
//!     arcade                      open the menu
//!     arcade --install [REPO]     build every game in this repository and put it in ~/Games/arcade
//!     arcade --list               print what is installed

mod term;

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

struct Game {
    program: PathBuf,
    title: String,
    about: String,
    /// For a game drawn in pixels: the text size its own window opens with.
    text_size: Option<f32>,
}

fn arcade() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Games/arcade")
}

/// The installed games, by title.
fn games(arcade: &Path) -> Vec<Game> {
    let mut games = Vec::new();
    for entry in std::fs::read_dir(arcade).into_iter().flatten().flatten() {
        let folder = entry.path();
        let Some(name) = folder.file_name() else { continue };
        let program = folder.join(name);
        if !program.is_file() {
            continue;
        }
        let text = std::fs::read_to_string(folder.join("about.txt")).unwrap_or_default();
        let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
        games.push(Game {
            program,
            title: lines.next().map_or_else(|| name.to_string_lossy().into_owned(), str::to_owned),
            about: lines.next().unwrap_or("").to_owned(),
            text_size: lines.next().and_then(|line| line.strip_prefix("text size")).and_then(|size| size.trim().parse().ok()),
        });
    }
    games.sort_by_key(|game| game.title.to_lowercase());
    games
}

/// Copies a file into place by way of a neighbour, so a program that is running is not written over.
fn put(from: &Path, to: &Path) -> Result<(), String> {
    let fresh = to.with_extension("new");
    std::fs::copy(from, &fresh).map_err(|e| format!("{}: {e}", from.display()))?;
    std::fs::rename(&fresh, to).map_err(|e| format!("{}: {e}", to.display()))
}

/// Builds the repository and copies the menu and every game in `games/` into ~/Games/arcade.
fn install(repo: &Path) -> Result<Vec<String>, String> {
    let repo = repo.canonicalize().map_err(|e| format!("{}: {e}", repo.display()))?;
    let built = Command::new("cargo").args(["build", "--release", "--quiet"]).current_dir(&repo).status();
    if !built.map_err(|e| format!("cargo did not start: {e}"))?.success() {
        return Err("the build failed".to_owned());
    }
    let (programs, arcade) = (repo.join("target/release"), arcade());
    std::fs::create_dir_all(&arcade).map_err(|e| e.to_string())?;
    put(&programs.join("arcade"), &arcade.join("arcade"))?;
    let mut installed = Vec::new();
    let sources = std::fs::read_dir(repo.join("games")).map_err(|e| format!("no games folder in {}: {e}", repo.display()))?;
    for source in sources.flatten().map(|entry| entry.path()) {
        let (Some(name), about) = (source.file_name().and_then(|n| n.to_str()), source.join("about.txt")) else { continue };
        if !about.is_file() {
            continue;
        }
        let folder = arcade.join(name);
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        put(&programs.join(name), &folder.join(name))?;
        put(&about, &folder.join("about.txt"))?;
        installed.push(name.to_owned());
    }
    installed.sort();
    Ok(installed)
}

/// The terminal's own font, from its settings, without the size.
fn font_family() -> String {
    let settings = PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config/foot/foot.ini");
    let text = std::fs::read_to_string(settings).unwrap_or_default();
    let font = text.lines().find_map(|line| line.trim().strip_prefix("font=")).unwrap_or("monospace");
    let first = font.split(',').next().unwrap_or("monospace");
    first.split(':').next().unwrap_or("monospace").trim().to_owned()
}

/// Runs a game and waits for it: in this window, or for a game drawn in pixels,
/// in a fullscreen window of its own with small text.
fn play(game: &Game) -> std::io::Result<()> {
    if let Some(size) = game.text_size {
        let font = format!("{}:size={size}", font_family());
        let own_window = Command::new("foot").args(["--fullscreen", "--app-id=terminal-arcade", "--font", &font]).arg(&game.program).status();
        if own_window.is_ok_and(|status| status.success()) {
            return Ok(());
        }
    }
    Command::new(&game.program).status().map(|_| ())
}

fn show(text: &str) {
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(text.as_bytes());
    let _ = stdout.flush();
}

/// The menu, as text with escape codes. The colors are the terminal's own, so it follows the theme.
fn draw(games: &[Game], chosen: usize, note: &str) -> String {
    let (columns, rows) = term::size();
    let width = games.iter().map(|g| g.title.chars().count()).max().unwrap_or(0).max(24) + 6;
    let left = columns.saturating_sub(width) / 2;
    let top = rows.saturating_sub(games.len() + 9) / 2;
    let at = |row: usize, column: usize| format!("\x1b[{};{}H", top + row + 1, column + 1);
    let centered = |row: usize, text: &str| at(row, columns.saturating_sub(text.chars().count()) / 2);
    let mut out = String::from("\x1b[H\x1b[2J");
    out += &format!("{}\x1b[1;96mT E R M I N A L   A R C A D E\x1b[0m", centered(0, "T E R M I N A L   A R C A D E"));
    out += &format!("{}\x1b[2m{}\x1b[0m", at(2, left), "─".repeat(width));
    for (i, game) in games.iter().enumerate() {
        let row = at(3 + i, left);
        if i == chosen {
            out += &format!("{row}\x1b[7;1;92m ▶ {:<w$}\x1b[0m", game.title, w = width - 3);
        } else {
            out += &format!("{row}   {}", game.title);
        }
    }
    let below = 3 + games.len();
    out += &format!("{}\x1b[2m{}\x1b[0m", at(below, left), "─".repeat(width));
    if games.is_empty() {
        let empty = "No games are installed. Run: arcade --install";
        out += &format!("{}{empty}", centered(below + 2, empty));
    } else {
        let about = &games[chosen].about;
        out += &format!("{}\x1b[93m{about}\x1b[0m", centered(below + 2, about));
    }
    if !note.is_empty() {
        out += &format!("{}\x1b[91m{note}\x1b[0m", centered(below + 4, note));
    }
    let keys = "↑ ↓ choose    Enter play    Q quit";
    out += &format!("{}\x1b[2m{keys}\x1b[0m", centered(below + 6, keys));
    out
}

fn menu() {
    let arcade = arcade();
    let mut chosen = 0;
    let mut note = String::new();
    'arcade: loop {
        let games = games(&arcade);
        chosen = chosen.min(games.len().saturating_sub(1));
        let Some(raw) = term::RawMode::enable() else {
            eprintln!("arcade: this needs to run in a terminal");
            std::process::exit(1);
        };
        show("\x1b[?1049h\x1b[?25l");
        let mut drawn = (0, (0, 0));
        let mut bytes = [0u8; 64];
        let wants_game = 'menu: loop {
            if drawn != (chosen + 1, term::size()) {
                drawn = (chosen + 1, term::size());
                show(&draw(&games, chosen, &note));
            }
            let count = term::read_keys(&mut bytes);
            let mut i = 0;
            while i < count {
                let arrow = bytes[i] == 0x1b && bytes.get(i + 1) == Some(&b'[') && i + 2 < count;
                let key = if arrow { bytes[i + 2] } else { bytes[i].to_ascii_lowercase() };
                i += if arrow { 3 } else { 1 };
                match (arrow, key) {
                    (true, b'A') | (false, b'k' | b'w') => chosen = chosen.saturating_sub(1),
                    (true, b'B') | (false, b'j' | b's') => chosen = (chosen + 1).min(games.len().saturating_sub(1)),
                    (false, b'\r' | b'\n' | b' ') if !games.is_empty() => break 'menu true,
                    (false, b'q' | 3) => break 'menu false,
                    _ => {}
                }
            }
            std::thread::sleep(Duration::from_millis(25));
        };
        // Hand the terminal back as it was, for the game or for the shell.
        show("\x1b[?25h\x1b[?1049l");
        drop(raw);
        if !wants_game {
            break 'arcade;
        }
        note = match play(&games[chosen]) {
            Ok(()) => String::new(),
            Err(error) => format!("{} did not start: {error}", games[chosen].title),
        };
    }
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => menu(),
        ["--list"] => {
            for game in games(&arcade()) {
                let size = game.text_size.map_or(String::new(), |size| format!("\ttext size {size}"));
                println!("{}\t{}\t{}{size}", game.title, game.about, game.program.display());
            }
        }
        ["--install", ref repo @ ..] if repo.len() <= 1 => match install(Path::new(repo.first().copied().unwrap_or("."))) {
            Ok(names) => println!("Installed in {}: {}", arcade().display(), names.join(", ")),
            Err(error) => {
                eprintln!("arcade: {error}");
                std::process::exit(1);
            }
        },
        _ => {
            eprintln!("usage: arcade | arcade --list | arcade --install [REPO]");
            std::process::exit(2);
        }
    }
}
