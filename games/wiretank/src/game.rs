//! The simulation. Nothing here touches the terminal, the clock or the sound card.

use std::f32::consts::{PI, TAU};

/// The world repeats every `WORLD` units in both directions.
pub const WORLD: f32 = 400.0;

/// The shortest signed distance along one axis of the repeating world.
pub fn wrap(d: f32) -> f32 {
    let d = d.rem_euclid(WORLD);
    if d >= WORLD / 2.0 { d - WORLD } else { d }
}

/// The signed turn from heading `b` to heading `a`, within ±π.
pub fn angle_diff(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(TAU);
    if d > PI { d - TAU } else { d }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shape {
    Cube,
    Pyramid,
    Pylon,
}

pub struct Obstacle {
    pub x: f32,
    pub z: f32,
    pub shape: Shape,
    pub radius: f32,
}

/// A heading of 0 faces +z, and it grows clockwise seen from above.
#[derive(Clone, Copy)]
pub struct Tank {
    pub x: f32,
    pub z: f32,
    pub heading: f32,
}

pub struct Enemy {
    pub tank: Tank,
    reload: f32,
    avoid: f32,
    avoid_dir: f32,
}

pub struct Shell {
    pub x: f32,
    pub z: f32,
    vx: f32,
    vz: f32,
    ttl: f32,
    pub mine: bool,
}

/// A line that flies off a wreck: its middle, and half of its length as a vector.
pub struct Debris {
    pub pos: [f32; 3],
    pub half: [f32; 3],
    vel: [f32; 3],
    pub ttl: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sound {
    Fire,
    EnemyFire,
    Boom,
    Thud,
    Bump,
    Hit,
    Spawn,
    GameOver,
}

#[derive(Default)]
pub struct Controls {
    /// 1 is full ahead and -1 is reverse.
    pub forward: f32,
    /// 1 is right and -1 is left.
    pub turn: f32,
    pub fire: bool,
}

pub struct Game {
    pub player: Tank,
    pub enemy: Option<Enemy>,
    pub obstacles: Vec<Obstacle>,
    pub shells: Vec<Shell>,
    pub debris: Vec<Debris>,
    pub score: u32,
    pub lives: u32,
    pub over: bool,
    /// Counts down after the player is hit, while the screen shows cracks.
    pub flash: f32,
    pub shielded: f32,
    pub reload: f32,
    respawn: f32,
    bump_wait: f32,
    rng: u64,
    /// What happened this step, for the caller to play and clear.
    pub sounds: Vec<Sound>,
}

fn blocked(obstacles: &[Obstacle], x: f32, z: f32, radius: f32) -> bool {
    obstacles.iter().any(|o| wrap(o.x - x).hypot(wrap(o.z - z)) < o.radius + radius)
}

impl Game {
    pub fn new(seed: u64) -> Game {
        let mut game = Game {
            player: Tank { x: WORLD / 2.0, z: WORLD / 2.0, heading: 0.0 },
            enemy: None,
            obstacles: Vec::new(),
            shells: Vec::new(),
            debris: Vec::new(),
            score: 0,
            lives: 3,
            over: false,
            flash: 0.0,
            shielded: 0.0,
            reload: 0.0,
            respawn: 1.5,
            bump_wait: 0.0,
            rng: seed | 1,
            sounds: Vec::new(),
        };
        while game.obstacles.len() < 45 {
            let (x, z) = (game.random() * WORLD, game.random() * WORLD);
            if wrap(x - game.player.x).hypot(wrap(z - game.player.z)) < 18.0 {
                continue;
            }
            let (shape, radius) = match (game.random() * 3.0) as u32 {
                0 => (Shape::Cube, 3.4),
                1 => (Shape::Pyramid, 3.2),
                _ => (Shape::Pylon, 1.7),
            };
            game.obstacles.push(Obstacle { x, z, shape, radius });
        }
        game
    }

    pub fn seed(&self) -> u64 {
        self.rng
    }

    /// A number in 0..1.
    fn random(&mut self) -> f32 {
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        (self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 24) as f32
    }

    fn spawn_enemy(&mut self) {
        for _ in 0..20 {
            let angle = self.random() * TAU;
            let distance = 90.0 + self.random() * 60.0;
            let x = (self.player.x + angle.sin() * distance).rem_euclid(WORLD);
            let z = (self.player.z + angle.cos() * distance).rem_euclid(WORLD);
            if blocked(&self.obstacles, x, z, 4.0) {
                continue;
            }
            let avoid_dir = if self.random() < 0.5 { -1.0 } else { 1.0 };
            let heading = self.random() * TAU;
            self.enemy = Some(Enemy { tank: Tank { x, z, heading }, reload: 2.5, avoid: 0.0, avoid_dir });
            self.sounds.push(Sound::Spawn);
            return;
        }
    }

    pub fn update(&mut self, dt: f32, controls: &Controls) {
        self.flash = (self.flash - dt).max(0.0);
        self.shielded = (self.shielded - dt).max(0.0);
        self.reload = (self.reload - dt).max(0.0);
        self.bump_wait = (self.bump_wait - dt).max(0.0);
        for d in &mut self.debris {
            d.ttl -= dt;
            d.vel[1] -= 14.0 * dt;
            for axis in 0..3 {
                d.pos[axis] += d.vel[axis] * dt;
            }
            if d.pos[1] < 0.0 {
                d.pos[1] = 0.0;
                d.vel = [0.0; 3];
            }
        }
        self.debris.retain(|d| d.ttl > 0.0);
        if self.over {
            return;
        }

        // The player.
        let p = &mut self.player;
        p.heading = (p.heading + controls.turn * 1.5 * dt).rem_euclid(TAU);
        let speed = if controls.forward >= 0.0 { 12.0 } else { 7.0 };
        let step = controls.forward * speed * dt;
        if step != 0.0 {
            let (x, z) = (p.x + p.heading.sin() * step, p.z + p.heading.cos() * step);
            let rammed = self.enemy.as_ref().is_some_and(|e| wrap(e.tank.x - x).hypot(wrap(e.tank.z - z)) < 5.0);
            if rammed || blocked(&self.obstacles, x, z, 2.0) {
                if self.bump_wait == 0.0 {
                    self.sounds.push(Sound::Bump);
                    self.bump_wait = 0.5;
                }
            } else {
                p.x = x.rem_euclid(WORLD);
                p.z = z.rem_euclid(WORLD);
            }
        }
        if controls.fire && self.reload == 0.0 {
            let (sin, cos) = p.heading.sin_cos();
            self.shells.push(Shell { x: p.x + sin * 3.0, z: p.z + cos * 3.0, vx: sin * 80.0, vz: cos * 80.0, ttl: 2.2, mine: true });
            self.reload = 0.9;
            self.sounds.push(Sound::Fire);
        }

        // The enemy turns to face the player, closes in, and fires when it is lined up.
        let player = self.player;
        match &mut self.enemy {
            None => {
                self.respawn -= dt;
                if self.respawn <= 0.0 {
                    self.spawn_enemy();
                }
            }
            Some(e) => {
                let (dx, dz) = (wrap(player.x - e.tank.x), wrap(player.z - e.tank.z));
                let distance = dx.hypot(dz);
                let off = angle_diff(dx.atan2(dz), e.tank.heading);
                let (sin, cos) = e.tank.heading.sin_cos();
                let (x, z) = (e.tank.x + sin * 7.0 * dt, e.tank.z + cos * 7.0 * dt);
                let free = !blocked(&self.obstacles, x, z, 2.6);
                e.reload -= dt;
                if e.avoid > 0.0 {
                    // Steer around whatever was in the way.
                    e.avoid -= dt;
                    if free {
                        (e.tank.x, e.tank.z) = (x.rem_euclid(WORLD), z.rem_euclid(WORLD));
                    } else {
                        e.tank.heading += e.avoid_dir * 1.2 * dt;
                    }
                } else {
                    e.tank.heading += off.clamp(-0.8 * dt, 0.8 * dt);
                    if distance > 35.0 && off.abs() < 0.6 {
                        if free {
                            (e.tank.x, e.tank.z) = (x.rem_euclid(WORLD), z.rem_euclid(WORLD));
                        } else {
                            e.avoid = 2.0;
                            e.avoid_dir = -e.avoid_dir;
                        }
                    }
                    if off.abs() < 0.04 && distance < 160.0 && e.reload <= 0.0 {
                        e.reload = 3.5;
                        self.shells.push(Shell { x: e.tank.x + sin * 4.0, z: e.tank.z + cos * 4.0, vx: sin * 42.0, vz: cos * 42.0, ttl: 4.0, mine: false });
                        self.sounds.push(Sound::EnemyFire);
                    }
                }
            }
        }

        // The shells.
        let mut killed = false;
        let mut struck = false;
        let mut i = 0;
        while i < self.shells.len() {
            let s = &mut self.shells[i];
            s.x = (s.x + s.vx * dt).rem_euclid(WORLD);
            s.z = (s.z + s.vz * dt).rem_euclid(WORLD);
            s.ttl -= dt;
            let mut gone = s.ttl <= 0.0;
            if blocked(&self.obstacles, s.x, s.z, 0.3) {
                gone = true;
                self.sounds.push(Sound::Thud);
            } else if s.mine {
                if let Some(e) = &self.enemy {
                    if wrap(e.tank.x - s.x).hypot(wrap(e.tank.z - s.z)) < 3.2 {
                        gone = true;
                        killed = true;
                    }
                }
            } else if self.shielded == 0.0 && wrap(player.x - s.x).hypot(wrap(player.z - s.z)) < 2.4 {
                gone = true;
                struck = true;
            }
            if gone {
                self.shells.swap_remove(i);
            } else {
                i += 1;
            }
        }
        if killed {
            let wreck = self.enemy.take().unwrap().tank;
            self.score += 1;
            self.respawn = 2.5;
            self.sounds.push(Sound::Boom);
            for _ in 0..18 {
                let angle = self.random() * TAU;
                let out = 3.0 + self.random() * 9.0;
                let up = 6.0 + self.random() * 12.0;
                let tilt = self.random() * TAU;
                let length = 0.5 + self.random() * 1.4;
                let height = 0.5 + self.random() * 1.5;
                let lean = (self.random() - 0.5) * length;
                let ttl = 1.2 + self.random() * 1.2;
                self.debris.push(Debris {
                    pos: [wreck.x, height, wreck.z],
                    half: [tilt.cos() * length, lean, tilt.sin() * length],
                    vel: [angle.sin() * out, up, angle.cos() * out],
                    ttl,
                });
            }
        }
        if struck {
            self.lives -= 1;
            self.flash = 0.7;
            self.shielded = 2.5;
            self.shells.clear();
            if self.lives == 0 {
                self.over = true;
                self.sounds.push(Sound::GameOver);
            } else {
                self.sounds.push(Sound::Hit);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty() -> Game {
        let mut game = Game::new(7);
        game.obstacles.clear();
        game.respawn = 1e9;
        game
    }

    fn enemy_at(game: &mut Game, x: f32, z: f32, heading: f32) {
        let tank = Tank { x: game.player.x + x, z: game.player.z + z, heading };
        game.enemy = Some(Enemy { tank, reload: 1e9, avoid: 0.0, avoid_dir: 1.0 });
    }

    fn run(game: &mut Game, seconds: f32, controls: &Controls) {
        for _ in 0..(seconds * 30.0) as u32 {
            game.update(1.0 / 30.0, controls);
        }
    }

    #[test]
    fn wraps_to_the_nearest_copy() {
        assert_eq!(wrap(10.0), 10.0);
        assert_eq!(wrap(390.0), -10.0);
        assert_eq!(wrap(-390.0), 10.0);
        assert!((angle_diff(0.1, TAU - 0.1) - 0.2).abs() < 1e-5);
    }

    #[test]
    fn a_shot_straight_ahead_kills() {
        let mut game = empty();
        enemy_at(&mut game, 0.0, 40.0, 0.0);
        game.update(1.0 / 30.0, &Controls { fire: true, ..Controls::default() });
        run(&mut game, 1.0, &Controls::default());
        assert_eq!(game.score, 1);
        assert!(game.enemy.is_none());
        assert!(game.sounds.contains(&Sound::Fire) && game.sounds.contains(&Sound::Boom));
        assert!(!game.debris.is_empty());
    }

    #[test]
    fn a_shot_to_the_side_misses() {
        let mut game = empty();
        enemy_at(&mut game, 40.0, 0.0, 0.0);
        game.update(1.0 / 30.0, &Controls { fire: true, ..Controls::default() });
        run(&mut game, 3.0, &Controls::default());
        assert_eq!(game.score, 0);
        assert!(game.shells.is_empty());
    }

    #[test]
    fn obstacles_stop_the_player_and_shells() {
        let mut game = empty();
        let (x, z) = (game.player.x, game.player.z + 10.0);
        game.obstacles.push(Obstacle { x, z, shape: Shape::Cube, radius: 3.4 });
        enemy_at(&mut game, 0.0, 40.0, 0.0);
        run(&mut game, 3.0, &Controls { forward: 1.0, fire: true, ..Controls::default() });
        assert!(game.player.z < z - 5.0);
        assert_eq!(game.score, 0);
        assert!(game.sounds.contains(&Sound::Bump) && game.sounds.contains(&Sound::Thud));
    }

    #[test]
    fn a_sitting_duck_loses_three_lives() {
        let mut game = empty();
        enemy_at(&mut game, 0.0, 60.0, PI);
        game.enemy.as_mut().unwrap().reload = 0.0;
        run(&mut game, 30.0, &Controls::default());
        assert!(game.over);
        assert_eq!(game.lives, 0);
        assert!(game.sounds.contains(&Sound::GameOver));
    }

    #[test]
    fn the_enemy_turns_and_closes_in() {
        let mut game = empty();
        enemy_at(&mut game, 0.0, 120.0, 0.0);
        run(&mut game, 8.0, &Controls::default());
        let e = &game.enemy.as_ref().unwrap().tank;
        assert!(wrap(e.z - game.player.z) < 110.0);
    }

    #[test]
    fn an_enemy_arrives_by_itself() {
        let mut game = Game::new(3);
        run(&mut game, 2.0, &Controls::default());
        assert!(game.enemy.is_some());
        assert!(game.sounds.contains(&Sound::Spawn));
    }
}
