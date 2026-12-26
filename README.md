# Terminal Arcade

A collection of small arcade games for Linux. Every game is plain Rust with no dependencies
beyond the standard library, follows your theme's colors, and starts instantly. Most run in
a terminal; Undermine, Polybash and Sand Reckoner open windows of their own.

![Polybash, the boxer against the hammer](assets/polybash.png)

![Sand Reckoner, layers of computed sand](assets/sand-reckoner.png)

![Undermine, a fight with a turret](assets/undermine.png)

These are early prototypes. Expect rough edges.

## The games

| Game | What it is | State |
|------|------------|-------|
| **Undermine** | Fly a small ship low over a solid, flat-shaded, fogged planet and fight its turrets. A software rasterizer with a depth buffer, in a window opened by speaking the Wayland protocol directly. | Flight, shooting and turrets. A mine to fly into is planned. Needs a Wayland desktop. |
| **Polybash** | A fight between two flat-shaded figures, for one or two players. No blow is a canned animation: fists, feet and a hammer's head are weights that get pushed, damage comes from how fast they are going when they land, bodies are thrown by what hits them, and a fighter who flails too much falls over. Three fighters: a kicker, a boxer who throws fast punches from both hands, and a slow one with a heavy hammer that pulls its owner off balance. | Playable: four blows a fighter, high and low guard, circling, knockdowns, ring outs, rounds, a computer opponent. `polybash --trials` lets the computer fight itself and prints how the fighters compare. Needs a Wayland desktop. |
| **Sand Reckoner** | Not a game: sand that computes as it settles. A grain that comes to rest lies on three others and takes its color from them by a small rule, so a growing heap draws triangles and shell patterns in cross-section. Drains, slides and a floor that moves to another side of the screen then fold and bury the figures. | Runs by itself; you can dig, pour and turn the floor. Needs a Wayland desktop. |
| **Wiretank** | A wireframe tank duel among cubes and pylons, drawn in braille dots, with synthesized sound. | Playable. |
| **Snake** | Eat, grow, and don't bite yourself. | Playable. |

## Install

You need Linux and a Rust toolchain (edition 2024, so Rust 1.85 or newer).

```
git clone https://github.com/degenai/terminal-arcade
cd terminal-arcade
cargo run --release -p arcade -- --install
```

That builds everything and copies the menu and the games to `~/Games/arcade`. Open the menu
with:

```
~/Games/arcade/arcade
```

Or run one game straight from the repository, for example `cargo run --release -p wiretank`.

## Controls

| Game | Keys |
|------|------|
| Menu | Up and Down choose, Enter plays, Q quits |
| Undermine | Arrows turn, climb and dive. W and S push ahead and back, A and D slide left and right, R and F slide up and down; the ship keeps its motion. Space fires, V switches cockpit and chase view, I inverts climb and dive, P pauses, minus and equals change the pixel size, F11 toggles full screen, Enter flies again after a crash, Esc quits |
| Polybash | One player: W A S D move and circle, J punch, K kick, U strong punch, I strong kick. Two players at one keyboard: W A S D with G H T Y, and the arrows with ; ' [ ]. A controller (stick, Square, Cross, Triangle, Circle) is player 2 in a two player fight and another way to play player 1 otherwise. Back away to guard; back and down guards low. Any key gets you up off the floor. Tab pauses, Esc goes back |
| Sand Reckoner | Arrows choose which side is down, Space starts the next rule, left button digs, right button pours, R restarts, P pauses, H shows help, F11 toggles full screen, Esc quits |
| Wiretank | Arrows or WASD drive and turn, Space fires, P pauses, R restarts, Q quits |
| Snake | Arrows or WASD or HJKL steer, P pauses, R restarts, Q quits |

## Colors, keys and sound

- **Colors.** The terminal games use the terminal's own palette. Undermine reads the colors of
  the current [Omarchy](https://omarchy.org) theme and checks again every second and a half,
  so it recolors itself when the theme changes; elsewhere it uses a plain dark palette.
- **Keys in a terminal.** Terminals that speak the kitty keyboard protocol (foot, kitty,
  Ghostty, WezTerm, Alacritty) report key releases, which makes holding a key feel right.
  Elsewhere the games fall back to treating each key repeat as a short hold.
- **Sound.** Through PipeWire: Undermine streams to `pw-cat`, Wiretank plays through
  `pw-play` (or `paplay` or `aplay`). Without them the games run silent.
  `UNDERMINE_VOLUME=0.5` and `POLYBASH_VOLUME=0.5` set those games' volume.

## How it is put together

```
arcade/            the menu
games/<name>/      one game each: its source and about.txt (title, one sentence, optional text size)
```

Each terminal game talks to Linux in one small file, `term.rs`: raw mode through `ioctl`,
the window size, and reading keys. Everything else is ordinary safe Rust.

Undermine draws its own picture (`games/undermine/src/raster.rs` fills flat-shaded triangles
into a depth buffer) and shows it with big pixels in its own window. `window.rs` is a Wayland
client written by hand: it connects to the desktop's socket, shares the picture's memory
with it, and takes key presses and releases by where the keys sit on the keyboard.

Undermine has a few ways to run without playing:

```
undermine --window                              fly in a window, not full screen
undermine --shapes                              spinning solids, a test of the renderer
undermine --bench [WIDTH HEIGHT [PICTURE.ppm]]  time the renderer and write pictures, no window needed
undermine --sound-check                         say whether sound can play
```

## License

MIT. See [LICENSE](LICENSE).
