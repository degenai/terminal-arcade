//! Sound effects, made from arithmetic at startup and played by PipeWire's `pw-play`
//! (or PulseAudio's or ALSA's player, whichever is installed).

use crate::game::Sound;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

const RATE: f32 = 22050.0;

/// Noise and waves, kept apart from the game's own random numbers.
struct Synth {
    seed: u32,
    samples: Vec<f32>,
}

impl Synth {
    fn noise(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.seed >> 8) as f32 / (1 << 23) as f32 - 1.0
    }

    /// Adds a sound that lasts `seconds`. `voice` gets how far along it is (0..1) and
    /// returns (pitch in Hz, how square the wave is, how much noise, loudness).
    fn add(&mut self, seconds: f32, voice: impl Fn(f32) -> (f32, f32, f32, f32)) {
        let count = (seconds * RATE) as usize;
        let (mut phase, mut low) = (0.0f32, 0.0f32);
        for i in 0..count {
            let (pitch, square, noise, loudness) = voice(i as f32 / count as f32);
            phase = (phase + pitch / RATE).fract();
            let sine = (phase * std::f32::consts::TAU).sin();
            let wave = sine * (1.0 - square) + sine.signum() * square;
            // Smoothed noise rumbles and raw noise hisses.
            low += (self.noise() - low) * 0.15;
            self.samples.push((wave * (1.0 - noise) + low * 2.5 * noise) * loudness);
        }
    }

    fn wav(self) -> Vec<u8> {
        let data = self.samples.len() as u32 * 2;
        let mut bytes = Vec::with_capacity(44 + data as usize);
        bytes.extend(b"RIFF");
        bytes.extend((36 + data).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(1u16.to_le_bytes()); // PCM
        bytes.extend(1u16.to_le_bytes()); // mono
        bytes.extend((RATE as u32).to_le_bytes());
        bytes.extend((RATE as u32 * 2).to_le_bytes());
        bytes.extend(2u16.to_le_bytes());
        bytes.extend(16u16.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend(data.to_le_bytes());
        for sample in self.samples {
            bytes.extend(((sample.clamp(-1.0, 1.0) * 0.45 * 32767.0) as i16).to_le_bytes());
        }
        bytes
    }
}

const ALL: [(Sound, &str); 8] = [
    (Sound::Fire, "fire"),
    (Sound::EnemyFire, "enemy-fire"),
    (Sound::Boom, "boom"),
    (Sound::Thud, "thud"),
    (Sound::Bump, "bump"),
    (Sound::Hit, "hit"),
    (Sound::Spawn, "spawn"),
    (Sound::GameOver, "game-over"),
];

fn synthesize(sound: Sound) -> Vec<u8> {
    let mut s = Synth { seed: sound as u32 + 1, samples: Vec::new() };
    let fade = |t: f32| (1.0 - t) * (1.0 - t);
    match sound {
        Sound::Fire => s.add(0.28, |t| (900.0 - 760.0 * t.sqrt(), 0.8, 0.35, fade(t))),
        Sound::EnemyFire => s.add(0.35, |t| (380.0 - 300.0 * t.sqrt(), 1.0, 0.3, fade(t) * 0.8)),
        Sound::Boom => s.add(1.1, |t| (70.0 - 40.0 * t, 0.0, 0.8, fade(t) * 1.6)),
        Sound::Thud => s.add(0.14, |t| (110.0, 0.0, 0.7, fade(t) * 0.8)),
        Sound::Bump => s.add(0.09, |t| (75.0, 0.6, 0.2, (1.0 - t) * 0.7)),
        Sound::Hit => s.add(0.8, |t| (320.0 - 280.0 * t, 1.0, 0.6, fade(t) * 1.5)),
        Sound::Spawn => {
            for pitch in [660.0, 880.0] {
                s.add(0.09, |t| (pitch, 0.3, 0.0, (1.0 - t) * 0.5));
                s.add(0.03, |_| (0.0, 0.0, 0.0, 0.0));
            }
        }
        Sound::GameOver => {
            for pitch in [440.0, 370.0, 311.0, 220.0] {
                s.add(0.22, |t| (pitch - 15.0 * t, 0.5, 0.05, (1.0 - t) * 0.7));
            }
            s.add(0.9, |t| (60.0, 0.0, 0.8, fade(t) * 1.4));
        }
    }
    s.wav()
}

pub struct Audio {
    folder: PathBuf,
    player: Option<PathBuf>,
    playing: Vec<Child>,
}

impl Audio {
    pub fn new() -> Audio {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
        let folder = runtime.join(format!("wiretank-{}", std::process::id()));
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut player = ["pw-play", "paplay", "aplay"]
            .iter()
            .find_map(|name| std::env::split_paths(&path).map(|folder| folder.join(name)).find(|file| file.is_file()));
        if std::fs::create_dir_all(&folder).is_err() {
            player = None;
        }
        for (sound, name) in ALL {
            if player.is_some() && std::fs::write(folder.join(name).with_extension("wav"), synthesize(sound)).is_err() {
                player = None;
            }
        }
        Audio { folder, player, playing: Vec::new() }
    }

    pub fn works(&self) -> bool {
        self.player.is_some()
    }

    pub fn play(&mut self, sound: Sound) {
        // Collect the players that have finished.
        self.playing.retain_mut(|child| !matches!(child.try_wait(), Ok(Some(_)) | Err(_)));
        let Some(player) = &self.player else { return };
        if self.playing.len() >= 8 {
            return;
        }
        let name = ALL.iter().find(|(s, _)| *s == sound).unwrap().1;
        let child = Command::new(player)
            .arg(self.folder.join(name).with_extension("wav"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        self.playing.extend(child);
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        for child in &mut self.playing {
            let _ = child.wait();
        }
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_is_a_sane_wav() {
        for (sound, name) in ALL {
            let wav = synthesize(sound);
            assert_eq!(&wav[..4], b"RIFF", "{name}");
            assert_eq!(wav.len() - 44, u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize, "{name}");
            let samples: Vec<i16> = wav[44..].chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
            let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap();
            assert!(peak > 3000, "{name} is nearly silent: {peak}");
            assert!(samples.len() > 1500, "{name} is too short");
        }
    }
}
