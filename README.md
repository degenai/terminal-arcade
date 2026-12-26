# Terminal Arcade

A collection of arcade games for Linux that run in a terminal. Every game is plain Rust with
no dependencies beyond the standard library, takes its colors from your terminal's theme,
and starts instantly.

![Undermine, flying low over the surface](assets/undermine.png)

These are early prototypes. Expect rough edges.

## The games

| Game | What it is | State |
|------|------------|-------|
| **Undermine** | Fly a small ship low over a solid, flat-shaded, fogged planet. Drawn in pixels with a software rasterizer and a depth buffer. | Flight only so far. Shooting, turrets and a mine to fly into are planned. |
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
| Undermine | W and S climb and dive, A and D turn, R and F faster and slower, V switches cockpit and chase view, I inverts pitch, P pauses, Enter flies again after a crash, Q quits |
| Wiretank | Arrows or WASD drive and turn, Space fires, P pauses, R restarts, Q quits |
| Snake | Arrows or WASD or HJKL steer, P pauses, R restarts, Q quits |

## Your terminal

- **Colors.** The games use the terminal's own palette. Undermine also asks the terminal for
  its exact theme colors (OSC 10, 11 and 4) and asks again every second and a half, so it
  recolors itself when the theme changes. It needs 24-bit color.
- **Keys.** Terminals that speak the kitty keyboard protocol (foot, kitty, Ghostty, WezTerm,
  Alacritty) report key releases, which makes holding a key feel right. Elsewhere the games
  fall back to treating each key repeat as a short hold.
- **Pixel size.** Undermine draws two pixels in each character cell, so its pixels are as
  big as your text. Shrink the text (often Ctrl and minus) for a finer picture. From the
  menu, a game whose `about.txt` has a third line such as `text size 4` opens in its own
  fullscreen [foot](https://codeberg.org/dnkl/foot) window at that size; without foot it
  runs in the menu's window.
- **Sound.** Through PipeWire: Undermine streams to `pw-cat`, Wiretank plays through
  `pw-play` (or `paplay` or `aplay`). Without them the games run silent.
  `UNDERMINE_VOLUME=0.5` sets Undermine's volume.

## How it is put together

```
arcade/            the menu
games/<name>/      one game each: its source and about.txt (title, one sentence, optional text size)
```

Each game talks to Linux in one small file, `term.rs`: raw mode through `ioctl`, the window
size, and reading keys. Everything else is ordinary safe Rust. Undermine's renderer
(`games/undermine/src/raster.rs`) fills flat-shaded triangles into a depth buffer and sends
only the cells that changed.

Undermine has a few ways to run without playing:

```
undermine --shapes                              spinning solids, a test of the renderer
undermine --bench [COLUMNS ROWS [PICTURE.ppm]]  time the renderer and write pictures, no terminal needed
undermine --sound-check                         say whether sound can play
```

## License

MIT. See [LICENSE](LICENSE).
