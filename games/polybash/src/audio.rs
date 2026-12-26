//! Sound, mixed here and streamed to PipeWire's `pw-cat` as raw samples.
//! One thread makes the sound a fiftieth of a second at a time from the noises asked for.

use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const RATE: f32 = 22050.0;
const BLOCK: usize = 441;
const TURN: f32 = std::f32::consts::TAU;

/// A noise, and for a blow how hard it was, 0..1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Noise {
    /// A limb through the air.
    Swing(f32),
    /// A blow landing on a body.
    Hit(f32),
    /// A blow landing on a guard.
    Block(f32),
    /// A body hitting the floor.
    Fall,
    Bell,
}

impl Noise {
    /// How many seconds it lasts.
    fn length(self) -> f32 {
        match self {
            Noise::Swing(_) => 0.16,
            Noise::Hit(_) => 0.22,
            Noise::Block(_) => 0.1,
            Noise::Fall => 0.4,
            Noise::Bell => 1.4,
        }
    }
}

/// Makes the samples. Kept apart from the player so that it can be tested.
struct Mixer {
    seed: u32,
    /// Hiss with the top taken off, twice over: a rush of air, and a thud.
    air: f32,
    thud: f32,
    playing: Vec<(Noise, usize)>,
}

impl Mixer {
    fn new() -> Mixer {
        Mixer { seed: 1, air: 0.0, thud: 0.0, playing: Vec::new() }
    }

    fn block(&mut self, out: &mut [f32]) {
        for sample in out.iter_mut() {
            self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let hiss = (self.seed >> 8) as f32 / (1 << 23) as f32 - 1.0;
            self.air += (hiss - self.air) * 0.25;
            self.thud += (hiss - self.thud) * 0.03;
            let mut value = 0.0;
            for (noise, at) in &mut self.playing {
                let t = *at as f32 / RATE;
                *at += 1;
                let left = 1.0 - t / noise.length();
                if left <= 0.0 {
                    continue;
                }
                value += match *noise {
                    // Air that swells and dies.
                    Noise::Swing(hard) => self.air * (t / 0.16 * std::f32::consts::PI).sin().max(0.0) * (0.05 + 0.1 * hard),
                    // A low knock that drops, with a slap on top.
                    Noise::Hit(hard) => {
                        let knock = (t * (150.0 - 220.0 * t) * TURN).sin() * left * left;
                        (knock * 0.5 + self.thud * 2.5 * left + hiss * 0.25 * left.powi(6)) * (0.25 + 0.75 * hard)
                    }
                    // Short and dry.
                    Noise::Block(hard) => ((t * 420.0 * TURN).sin() * 0.2 + hiss * 0.2) * left.powi(3) * (0.3 + 0.5 * hard),
                    Noise::Fall => (self.thud * 3.0 + (t * 60.0 * TURN).sin() * 0.3) * left * left,
                    // Two tones that ring on.
                    Noise::Bell => ((t * 880.0 * TURN).sin() + (t * 1320.0 * TURN).sin() * 0.5 + (t * 2210.0 * TURN).sin() * 0.25) * 0.09 * left * left,
                };
            }
            *sample = value.clamp(-1.0, 1.0);
        }
        self.playing.retain(|(noise, at)| (*at as f32 / RATE) < noise.length());
    }
}

struct Shared {
    noises: Mutex<Vec<Noise>>,
    stop: AtomicBool,
}

pub struct Audio {
    shared: Arc<Shared>,
    player: Option<Child>,
    mixer: Option<JoinHandle<()>>,
}

impl Audio {
    /// Starts the player. Without `pw-cat` the game is simply silent.
    pub fn new() -> Audio {
        let shared = Arc::new(Shared { noises: Mutex::new(Vec::new()), stop: AtomicBool::new(false) });
        let volume = std::env::var("POLYBASH_VOLUME").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0);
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
                mixer.block(&mut samples);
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

    #[test]
    fn every_noise_is_heard_stays_in_bounds_and_ends() {
        for noise in [Noise::Swing(1.0), Noise::Hit(1.0), Noise::Hit(0.1), Noise::Block(0.5), Noise::Fall, Noise::Bell] {
            let mut mixer = Mixer::new();
            mixer.playing.push((noise, 0));
            let mut sound = vec![0.0f32; (RATE * 2.0) as usize];
            mixer.block(&mut sound);
            let during = &sound[..(noise.length() * RATE) as usize];
            let loud = (during.iter().map(|s| s * s).sum::<f32>() / during.len() as f32).sqrt();
            assert!(loud > 0.004, "{noise:?} is too quiet: {loud}");
            assert!(sound.iter().all(|s| s.abs() < 0.99), "{noise:?} is too loud");
            assert!(sound[(noise.length() * RATE) as usize + 1..].iter().all(|s| *s == 0.0) && mixer.playing.is_empty());
        }
        // A harder blow is a louder one.
        let loudness = |noise| {
            let mut mixer = Mixer::new();
            mixer.playing.push((noise, 0));
            let mut sound = vec![0.0f32; 4000];
            mixer.block(&mut sound);
            sound.iter().map(|s| s * s).sum::<f32>()
        };
        assert!(loudness(Noise::Hit(1.0)) > loudness(Noise::Hit(0.2)) * 2.0);
    }
}
