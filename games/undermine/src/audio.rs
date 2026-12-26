//! Sound, mixed here and streamed to PipeWire's `pw-cat` as raw samples.
//!
//! One thread makes the sound a few hundredths of a second at a time: an engine drone that
//! follows the ship's speed, wind, and one-off noises added on top.

use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const RATE: f32 = 22050.0;
const BLOCK: usize = 441; // a fiftieth of a second

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Noise {
    Crash,
    Blip,
    /// The ship fires.
    Fire,
    /// A turret fires.
    TurretFire,
    /// A shot hits the ship's shield.
    ShieldHit,
    /// A turret blows up.
    Explosion,
}

impl Noise {
    /// How many seconds it lasts.
    fn length(self) -> f32 {
        match self {
            Noise::Crash => 1.6,
            Noise::Blip => 0.07,
            Noise::Fire => 0.11,
            Noise::TurretFire => 0.24,
            Noise::ShieldHit => 0.3,
            Noise::Explosion => 0.9,
        }
    }
}

/// How far a tone has gone at `t` seconds, in radians, when it starts at `pitch` and falls
/// away `rate` times a second.
fn falling(t: f32, pitch: f32, rate: f32) -> f32 {
    pitch / rate * (1.0 - (-rate * t).exp()) * std::f32::consts::TAU
}

struct Shared {
    /// The engine's effort, 0..1, as the bits of an f32. Negative is silence.
    engine: AtomicU32,
    noises: Mutex<Vec<Noise>>,
    stop: AtomicBool,
}

pub struct Audio {
    shared: Arc<Shared>,
    player: Option<Child>,
    mixer: Option<JoinHandle<()>>,
}

/// Makes the samples. Kept apart from the player so that it can be tested.
struct Mixer {
    seed: u32,
    phases: [f32; 3],
    rumble: f32,
    effort: f32,
    playing: Vec<(Noise, usize)>,
}

impl Mixer {
    fn new() -> Mixer {
        Mixer { seed: 1, phases: [0.0; 3], rumble: 0.0, effort: -1.0, playing: Vec::new() }
    }

    fn noise(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.seed >> 8) as f32 / (1 << 23) as f32 - 1.0
    }

    fn block(&mut self, target: f32, out: &mut [f32]) {
        for sample in out.iter_mut() {
            // Glide to the new effort, so that nothing clicks.
            self.effort += (target - self.effort) * 0.0015;
            let effort = self.effort.max(0.0);
            let loud = (self.effort + 1.0).clamp(0.0, 1.0);
            let pitch = 46.0 + 58.0 * effort;
            let mut engine = 0.0;
            for (k, ratio) in [1.0, 1.506, 2.01].into_iter().enumerate() {
                self.phases[k] = (self.phases[k] + pitch * ratio / RATE).fract();
                engine += (self.phases[k] * 2.0 - 1.0) / (k + 1) as f32;
            }
            self.rumble += (self.noise() - self.rumble) * 0.04;
            let hiss = self.noise();
            let wind = hiss * 0.02 * effort * effort;
            let mut value = (engine * 0.085 + self.rumble * 0.25 * (0.3 + effort) + wind) * loud;

            for (noise, at) in &mut self.playing {
                let t = *at as f32 / RATE;
                *at += 1;
                let left = 1.0 - t / noise.length();
                if left <= 0.0 {
                    continue;
                }
                value += match noise {
                    Noise::Crash => {
                        let fade = left.powi(2);
                        (self.rumble * 5.0 + (t * 55.0 * std::f32::consts::TAU).sin() * 0.5) * fade * 0.6
                    }
                    Noise::Blip => (t * 880.0 * std::f32::consts::TAU).sin() * 0.12 * left,
                    // A quick high chirp that falls.
                    Noise::Fire => falling(t, 1500.0, 14.0).sin() * 0.09 * left,
                    // Lower and rougher, to tell it from the ship's own.
                    Noise::TurretFire => (falling(t, 420.0, 7.0).sin() * 0.13 + hiss * 0.05) * left,
                    // Two tones that don't agree, with a crackle: something struck metal.
                    Noise::ShieldHit => {
                        let ring = (t * 310.0 * std::f32::consts::TAU).sin() + (t * 437.0 * std::f32::consts::TAU).sin();
                        (ring * 0.1 + hiss * 0.12) * left * left
                    }
                    // Like the crash, but shorter and with more of a crack to it.
                    Noise::Explosion => (self.rumble * 1.6 + falling(t, 130.0, 3.0).sin() * 0.14 + hiss * 0.09 * left) * left * left,
                };
            }
            *sample = value.clamp(-1.0, 1.0);
        }
        self.playing.retain(|(noise, at)| (*at as f32 / RATE) < noise.length());
    }
}

impl Audio {
    /// Starts the player. Without `pw-cat` the game is simply silent.
    pub fn new() -> Audio {
        let shared = Arc::new(Shared { engine: AtomicU32::new((-1.0f32).to_bits()), noises: Mutex::new(Vec::new()), stop: AtomicBool::new(false) });
        let volume = std::env::var("UNDERMINE_VOLUME").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0);
        let player = Command::new("pw-cat")
            .args(["--playback", "--raw", "--format", "s16", "--rate", "22050", "--channels", "1", "--latency", "40ms"])
            .args(["--volume", &volume.clamp(0.0, 1.0).to_string(), "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok();
        let Some(mut player) = player else {
            return Audio { shared, player: None, mixer: None };
        };
        let mut pipe = player.stdin.take().unwrap();
        let theirs = Arc::clone(&shared);
        let mixer = std::thread::spawn(move || {
            let mut mixer = Mixer::new();
            let (mut samples, mut bytes) = ([0.0f32; BLOCK], [0u8; BLOCK * 2]);
            let (start, mut sent) = (Instant::now(), 0u64);
            while !theirs.stop.load(Ordering::Relaxed) {
                // Stay a little ahead of the clock and no more, so a new noise is heard at once.
                let due = (start.elapsed().as_secs_f32() + 0.06) * RATE;
                if sent as f32 > due {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                mixer.playing.extend(theirs.noises.lock().unwrap().drain(..).map(|n| (n, 0)));
                mixer.block(f32::from_bits(theirs.engine.load(Ordering::Relaxed)), &mut samples);
                for (pair, sample) in bytes.chunks_mut(2).zip(samples) {
                    pair.copy_from_slice(&((sample * 32767.0) as i16).to_le_bytes());
                }
                if pipe.write_all(&bytes).is_err() {
                    return;
                }
                sent += BLOCK as u64;
            }
        });
        Audio { shared, player: Some(player), mixer: Some(mixer) }
    }

    /// Whether the player started and is still running.
    pub fn works(&mut self) -> bool {
        self.player.as_mut().is_some_and(|p| matches!(p.try_wait(), Ok(None)))
    }

    /// Sets the engine's effort, 0..1. Anything below 0 is silence.
    pub fn engine(&self, effort: f32) {
        self.shared.engine.store(effort.to_bits(), Ordering::Relaxed);
    }

    pub fn play(&self, noise: Noise) {
        self.shared.noises.lock().unwrap().push(noise);
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(mixer) = self.mixer.take() {
            let _ = mixer.join();
        }
        if let Some(mut player) = self.player.take() {
            let _ = player.kill();
            let _ = player.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loudness(samples: &[f32]) -> f32 {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    }

    #[test]
    fn silence_engine_and_crash_differ() {
        let mut mixer = Mixer::new();
        let mut second = vec![0.0f32; RATE as usize];
        mixer.block(-1.0, &mut second);
        assert!(loudness(&second) < 0.001, "silent: {}", loudness(&second));
        mixer.block(0.5, &mut second);
        mixer.block(0.5, &mut second);
        let cruise = loudness(&second);
        assert!((0.02..0.3).contains(&cruise), "cruise: {cruise}");
        mixer.playing.push((Noise::Crash, 0));
        mixer.block(0.5, &mut second);
        assert!(loudness(&second) > cruise * 1.5);
        assert!(second.iter().all(|s| s.abs() <= 1.0));
        mixer.block(0.5, &mut second);
        mixer.block(0.5, &mut second);
        assert!(mixer.playing.is_empty());
    }

    #[test]
    fn every_noise_is_heard_stays_bounded_and_ends() {
        for noise in [Noise::Crash, Noise::Blip, Noise::Fire, Noise::TurretFire, Noise::ShieldHit, Noise::Explosion] {
            let mut mixer = Mixer::new();
            mixer.playing.push((noise, 0));
            // With the engine silent, so that only the noise is measured.
            let mut during = vec![0.0f32; (noise.length() * RATE) as usize + 1];
            mixer.block(-1.0, &mut during);
            println!("{noise:?}: loudness {:.3}, peak {:.2}", loudness(&during), during.iter().fold(0.0f32, |most, s| most.max(s.abs())));
            assert!(loudness(&during) > 0.02, "{noise:?} is too quiet: {}", loudness(&during));
            assert!(during.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
            if noise != Noise::Crash {
                assert!(during.iter().all(|s| s.abs() < 0.6), "{noise:?} is too loud");
            }
            let mut after = vec![0.0f32; BLOCK];
            mixer.block(-1.0, &mut after);
            assert!(mixer.playing.is_empty(), "{noise:?} never ends");
            assert!(loudness(&after) < 0.001, "{noise:?} leaves {}", loudness(&after));
        }
    }

    #[test]
    fn many_noises_at_once_stay_bounded() {
        let mut mixer = Mixer::new();
        for _ in 0..8 {
            mixer.playing.extend([Noise::Crash, Noise::Fire, Noise::TurretFire, Noise::ShieldHit, Noise::Explosion].map(|n| (n, 0)));
        }
        let mut second = vec![0.0f32; RATE as usize];
        mixer.block(1.0, &mut second);
        assert!(second.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
    }
}
