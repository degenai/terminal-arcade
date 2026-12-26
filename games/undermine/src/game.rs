//! What happens in the game: the ship, its bolts, the turrets and their shots, and the score.
//! Nothing here knows about the terminal, the clock or the sound card. `update` moves
//! everything on, and `events` lists what happened, for whoever makes the noises.

use crate::raster::{Turn, Vec3, add, dot, sub, unit};
use crate::world;
use std::collections::HashSet;

/// How hard the engines push, and how quickly the ship slows with them off. Together
/// they set the top speed: the push divided by the slowing.
const PUSH: f32 = 105.0;
pub const SLOWING: f32 = 1.5;
pub const FASTEST: f32 = PUSH / SLOWING;
/// Radians a second.
const TURNING: f32 = 1.7;
const PITCHING: f32 = 1.4;

/// Seconds between bolts while the trigger is held.
const BOLT_EVERY: f32 = 0.16;
const BOLT_SPEED: f32 = 240.0;
const BOLT_LIFE: f32 = 1.5;
/// How far a bolt gets.
pub const BOLT_REACH: f32 = BOLT_SPEED * BOLT_LIFE;

/// How near the ship must come before a turret fires.
const TURRET_RANGE: f32 = 160.0;
/// Seconds between a turret's shots, and before its first one when the ship comes into range.
const TURRET_EVERY: f32 = 1.8;
const TURRET_WAKES: f32 = 0.9;
/// How fast a barrel swings, in radians a second.
const TURRET_SWING: f32 = 1.6;
/// How far off a shot may go to each side, in radians.
const TURRET_SPREAD: f32 = 0.035;
const TURRET_HITS: u32 = 3;
const TURRET_SCORE: u32 = 100;
const SHOT_SPEED: f32 = 110.0;
const SHOT_LIFE: f32 = 2.0;
/// How near a shot must pass to hit the ship.
const SHIP_RADIUS: f32 = 2.0;
pub const FULL_SHIELD: u32 = 100;
const SHOT_DAMAGE: u32 = 20;
/// How long the screen flashes when the shield is hit.
pub const FLASH: f32 = 0.25;

/// How high a turret's barrel turns above its foot, and how long the barrel is.
pub const PIVOT: f32 = 5.5;
pub const BARREL: f32 = 8.0;
/// The box that counts as the turret: half its width, and its height. A little more than is drawn.
const TURRET_BOX: f32 = world::TURRET_HALF + 0.6;
const TURRET_TALL: f32 = 7.2;

/// Turrets are awake in the ship's own plot and this many plots around it, which is
/// farther than the ground is drawn.
const AWAKE: i32 = 4;
/// Paths are tested for solid things in steps this long, less than half a tower's width.
const STEP: f32 = 1.0;

const SCRAPS: usize = 12;
pub const SCRAP_LIFE: f32 = 1.3;
const GRAVITY: f32 = 30.0;

pub struct Ship {
    pub place: Vec3,
    pub turn: Turn,
    /// Which way it is moving and how fast, which need not be the way it points.
    pub velocity: Vec3,
    /// How quickly it slows with the engines off, each second.
    pub slowing: f32,
    /// Counts up from the moment of a crash.
    pub crashed: Option<f32>,
}

impl Ship {
    fn new() -> Ship {
        // Start over low ground with nothing as high as the ship for a long way ahead, so there
        // is something to see and room to learn, and out of every turret's range.
        let open = |x: f32, z: f32| {
            let ground = world::height(x, z);
            (6.0..14.0).contains(&ground) && (1..40).all(|k| world::height(x, z + k as f32 * 12.0) < ground + 14.0)
        };
        let quiet = |x: f32, z: f32| {
            let plot = |v: f32| (v / world::TURRET_PLOT).floor() as i32;
            let reach = (TURRET_RANGE / world::TURRET_PLOT) as i32 + 2;
            let near = (-reach..=reach).flat_map(|i| (-reach..=reach).filter_map(move |j| world::turret(plot(x) + i, plot(z) + j)));
            near.fold(f32::MAX, |least, t| least.min(far(t, [x, t[1], z]))) > TURRET_RANGE + 40.0
        };
        let places = || (0..40_000).map(|n| ((n % 200) as f32 * 9.0, (n / 200) as f32 * 45.0));
        let (x, z) = places().find(|(x, z)| open(*x, *z) && quiet(*x, *z)).or(places().find(|(x, z)| open(*x, *z))).unwrap_or((0.0, 0.0));
        Ship { place: [x, world::height(x, z) + 24.0, z], turn: Turn::default(), velocity: [0.0, 0.0, 30.0], slowing: SLOWING, crashed: None }
    }

    pub fn speed(&self) -> f32 {
        dot(self.velocity, self.velocity).sqrt()
    }

    /// Flies for `dt` seconds. Returns true at the moment of a crash.
    fn fly(&mut self, dt: f32, controls: Controls) -> bool {
        if let Some(since) = &mut self.crashed {
            *since += dt;
            return false;
        }
        // The nose stays where it is put: nothing brings it back to level.
        self.turn.yaw = (self.turn.yaw + controls.turn * TURNING * dt).rem_euclid(std::f32::consts::TAU);
        self.turn.pitch = (self.turn.pitch + controls.climb * PITCHING * dt).clamp(-1.45, 1.45);
        // Lean into a turn or a slide, for the look of it.
        let lean = -controls.turn * 0.4 - controls.strafe * 0.3;
        self.turn.roll += (lean - self.turn.roll) * (6.0 * dt).min(1.0);

        // The engines push along the ship's own three directions, and the ship keeps its
        // motion, losing a part of it each second.
        let level = Turn { roll: 0.0, ..self.turn };
        let (ahead, right, up) = (level.ahead(), level.apply([1.0, 0.0, 0.0]), level.apply([0.0, 1.0, 0.0]));
        for axis in 0..3 {
            let push = (ahead[axis] * controls.thrust + right[axis] * controls.strafe * 0.8 + up[axis] * controls.lift * 0.8) * PUSH;
            self.velocity[axis] += (push - self.velocity[axis] * self.slowing) * dt;
        }
        // Move in short steps, so that a fast ship in a slow frame can't pass through a tower.
        let steps = (self.speed() * dt / STEP).ceil().max(1.0);
        for _ in 0..steps as usize {
            self.place = add(self.place, self.velocity.map(|v| v * dt / steps));
            if self.place[1] > world::CEILING {
                self.place[1] = world::CEILING;
                self.velocity[1] = self.velocity[1].min(0.0);
            }
            if world::solid(self.place) {
                self.crashed = Some(0.0);
                return true;
            }
        }
        false
    }
}

/// What the player asks for: each axis is -1, 0 or 1.
#[derive(Clone, Copy, Default)]
pub struct Controls {
    pub turn: f32,
    pub climb: f32,
    /// Forward and back, right and left, up and down, along the ship's own directions.
    pub thrust: f32,
    pub strafe: f32,
    pub lift: f32,
    pub fire: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Event {
    Fired,
    TurretFired,
    /// A bolt struck a turret that still stands.
    TurretHit,
    ShieldHit,
    TurretDestroyed,
    Crashed,
}

/// Something fired, by the ship or by a turret. It flies straight.
pub struct Shot {
    pub place: Vec3,
    pub velocity: Vec3,
    left: f32,
}

pub struct Turret {
    plot: (i32, i32),
    /// The middle of its foot.
    pub place: Vec3,
    /// Where the barrel points.
    pub aim: Turn,
    reload: f32,
    hits: u32,
}

impl Turret {
    fn new(plot: (i32, i32), place: Vec3) -> Turret {
        let yaw = world::hash(plot.0, plot.1, 23) * std::f32::consts::TAU;
        Turret { plot, place, aim: Turn { yaw, pitch: 0.15, roll: 0.0 }, reload: TURRET_WAKES, hits: 0 }
    }

    pub fn pivot(&self) -> Vec3 {
        add(self.place, [0.0, PIVOT, 0.0])
    }

    /// How far along the way from `from` to `to` (0..1) the turret is met, if it is.
    fn met(&self, from: Vec3, to: Vec3) -> Option<f32> {
        let low = add(self.place, [-TURRET_BOX, -2.0, -TURRET_BOX]);
        let high = add(self.place, [TURRET_BOX, TURRET_TALL, TURRET_BOX]);
        let (mut enter, mut leave) = (0.0f32, 1.0f32);
        for axis in 0..3 {
            let way = to[axis] - from[axis];
            if way.abs() < 1e-6 {
                if from[axis] < low[axis] || from[axis] > high[axis] {
                    return None;
                }
                continue;
            }
            let (a, b) = ((low[axis] - from[axis]) / way, (high[axis] - from[axis]) / way);
            (enter, leave) = (enter.max(a.min(b)), leave.min(a.max(b)));
        }
        (enter <= leave).then_some(enter)
    }

    /// Swings the barrel toward a direction. Returns whether it points there.
    fn swing(&mut self, toward: Turn, dt: f32) -> bool {
        let most = TURRET_SWING * dt;
        let yaw = around(toward.yaw - self.aim.yaw);
        self.aim.yaw = around(self.aim.yaw + yaw.clamp(-most, most));
        // The barrel can't dip far, or it would go through its own base.
        let pitch = toward.pitch.clamp(-0.35, 1.4) - self.aim.pitch;
        self.aim.pitch += pitch.clamp(-most, most);
        around(toward.yaw - self.aim.yaw).abs() < 0.05 && (toward.pitch - self.aim.pitch).abs() < 0.05
    }
}

/// A piece of wreckage: one triangle, tumbling.
pub struct Scrap {
    pub place: Vec3,
    velocity: Vec3,
    pub turn: Turn,
    pub age: f32,
}

/// An angle brought into -half a turn..half a turn.
fn around(angle: f32) -> f32 {
    (angle + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

fn far(a: Vec3, b: Vec3) -> f32 {
    dot(sub(a, b), sub(a, b)).sqrt()
}

fn along(from: Vec3, to: Vec3, t: f32) -> Vec3 {
    [0, 1, 2].map(|i| from[i] + (to[i] - from[i]) * t)
}

/// The direction `way` as a turn.
pub fn turn_to(way: Vec3) -> Turn {
    let way = unit(way);
    Turn { yaw: way[0].atan2(way[2]), pitch: way[1].clamp(-1.0, 1.0).asin(), roll: 0.0 }
}

/// How near the way from `from` to `to` passes to the origin.
fn nearest(from: Vec3, to: Vec3) -> f32 {
    let way = sub(to, from);
    let t = (-dot(from, way) / dot(way, way).max(1e-9)).clamp(0.0, 1.0);
    let p = along(from, to, t);
    dot(p, p).sqrt()
}

/// Whether nothing solid stands between two points.
fn clear(from: Vec3, to: Vec3) -> bool {
    let steps = (far(from, to) / STEP).ceil().max(1.0);
    (1..steps as usize).all(|k| !world::solid(along(from, to, k as f32 / steps)))
}

/// What something flying from `from` to `to` runs into first: where, and which turret,
/// or no turret if it is the ground or a thing standing on it.
fn meets(from: Vec3, to: Vec3, turrets: &[Turret]) -> Option<(Vec3, Option<usize>)> {
    // The whole way is tested against each turret, so that nothing is too fast to hit one.
    let turret = turrets
        .iter()
        .enumerate()
        .filter_map(|(i, t)| t.met(from, to).map(|at| (at, i)))
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let steps = (far(from, to) / STEP).ceil().max(1.0);
    for k in 1..=steps as usize {
        let t = k as f32 / steps;
        if let Some((at, i)) = turret && at <= t {
            return Some((along(from, to, at), Some(i)));
        }
        let place = along(from, to, t);
        if world::solid(place) {
            return Some((place, None));
        }
    }
    None
}

pub struct Game {
    pub ship: Ship,
    pub shield: u32,
    pub score: u32,
    /// Counts down after a hit on the shield, while the screen flashes.
    pub flash: f32,
    /// The ship's own shots.
    pub bolts: Vec<Shot>,
    /// The turrets' shots.
    pub shots: Vec<Shot>,
    /// The turrets near the ship. The rest are only arithmetic until the ship comes near.
    pub turrets: Vec<Turret>,
    pub wreckage: Vec<Scrap>,
    /// What happened since the list was last emptied.
    pub events: Vec<Event>,
    /// The plots whose turret is gone.
    destroyed: HashSet<(i32, i32)>,
    /// The ship's plot when `turrets` was last brought up to date.
    home: Option<(i32, i32)>,
    reload: f32,
    /// How many shots the turrets have fired, to send each a little differently.
    count: i32,
}

impl Game {
    pub fn new() -> Game {
        let mut game = Game {
            ship: Ship::new(),
            shield: FULL_SHIELD,
            score: 0,
            flash: 0.0,
            bolts: Vec::new(),
            shots: Vec::new(),
            turrets: Vec::new(),
            wreckage: Vec::new(),
            events: Vec::new(),
            destroyed: HashSet::new(),
            home: None,
            reload: 0.0,
            count: 0,
        };
        game.wake();
        game
    }

    /// Moves everything on by `dt` seconds.
    pub fn update(&mut self, dt: f32, controls: Controls) {
        let before = self.ship.place;
        let flying = self.ship.crashed.is_none();
        let mut crashed = self.ship.fly(dt, controls);
        self.wake();
        if flying && !crashed && self.turrets.iter().any(|t| t.met(before, self.ship.place).is_some()) {
            self.ship.crashed = Some(0.0);
            crashed = true;
        }
        if crashed {
            self.events.push(Event::Crashed);
        }
        self.flash = (self.flash - dt).max(0.0);

        self.fire(dt, controls.fire);
        self.move_bolts(dt);
        self.aim_turrets(dt);
        self.move_shots(dt, before);

        for scrap in &mut self.wreckage {
            scrap.age += dt;
            scrap.velocity[1] -= GRAVITY * dt;
            scrap.place = add(scrap.place, scrap.velocity.map(|v| v * dt));
            scrap.turn.yaw += 7.0 * dt;
            scrap.turn.pitch += 5.0 * dt;
        }
        self.wreckage.retain(|s| s.age < SCRAP_LIFE && !world::solid(s.place));
    }

    /// Where a bolt fired now would end: what the nose points at, or as far as a bolt goes.
    pub fn target(&self) -> Vec3 {
        let end = add(self.ship.place, self.ship.turn.ahead().map(|a| a * BOLT_REACH));
        meets(self.ship.place, end, &self.turrets).map_or(end, |(place, _)| place)
    }

    /// Keeps the list of turrets to those near the ship, when it enters another plot.
    /// A damaged turret left far behind is whole again. A destroyed one stays gone.
    fn wake(&mut self) {
        let plot = |v: f32| (v / world::TURRET_PLOT).floor() as i32;
        let home = (plot(self.ship.place[0]), plot(self.ship.place[2]));
        if self.home == Some(home) {
            return;
        }
        self.home = Some(home);
        self.turrets.retain(|t| (t.plot.0 - home.0).abs() <= AWAKE && (t.plot.1 - home.1).abs() <= AWAKE);
        for i in home.0 - AWAKE..=home.0 + AWAKE {
            for j in home.1 - AWAKE..=home.1 + AWAKE {
                if self.destroyed.contains(&(i, j)) || self.turrets.iter().any(|t| t.plot == (i, j)) {
                    continue;
                }
                self.turrets.extend(world::turret(i, j).map(|place| Turret::new((i, j), place)));
            }
        }
    }

    fn fire(&mut self, dt: f32, trigger: bool) {
        self.reload -= dt;
        if !trigger || self.ship.crashed.is_some() {
            self.reload = self.reload.max(0.0);
            return;
        }
        if self.reload <= 0.0 {
            // The part of a frame that was waited too long counts toward the next bolt,
            // so the rate is the same however long the frames are.
            self.reload = self.reload.max(-dt) + BOLT_EVERY;
            // From the ship's middle, so that nothing is too close to hit.
            let velocity = self.ship.turn.ahead().map(|a| a * BOLT_SPEED);
            self.bolts.push(Shot { place: self.ship.place, velocity, left: BOLT_LIFE });
            self.events.push(Event::Fired);
        }
    }

    fn move_bolts(&mut self, dt: f32) {
        for mut bolt in std::mem::take(&mut self.bolts) {
            let to = add(bolt.place, bolt.velocity.map(|v| v * dt.min(bolt.left)));
            match meets(bolt.place, to, &self.turrets) {
                Some((_, Some(i))) => self.hit_turret(i),
                Some((_, None)) => {}
                None => {
                    bolt.place = to;
                    bolt.left -= dt;
                    if bolt.left > 0.0 {
                        self.bolts.push(bolt);
                    }
                }
            }
        }
    }

    fn hit_turret(&mut self, i: usize) {
        self.turrets[i].hits += 1;
        if self.turrets[i].hits < TURRET_HITS {
            self.events.push(Event::TurretHit);
            return;
        }
        let turret = self.turrets.remove(i);
        self.destroyed.insert(turret.plot);
        self.score += TURRET_SCORE;
        self.events.push(Event::TurretDestroyed);
        self.wreck(turret.pivot());
    }

    /// Throws scraps out from a place, up and all around.
    pub fn wreck(&mut self, place: Vec3) {
        for k in 0..SCRAPS {
            let some = |salt| world::hash(k as i32, self.score as i32, salt);
            let (angle, out) = (k as f32 / SCRAPS as f32 * std::f32::consts::TAU, 8.0 + 16.0 * some(30));
            self.wreckage.push(Scrap {
                place,
                velocity: [angle.sin() * out, 8.0 + 14.0 * some(31), angle.cos() * out],
                turn: Turn { yaw: angle, pitch: some(32) * 6.0, roll: 0.0 },
                age: 0.0,
            });
        }
    }

    fn aim_turrets(&mut self, dt: f32) {
        if self.ship.crashed.is_some() {
            return;
        }
        let ship = &self.ship;
        let velocity = ship.velocity;
        for turret in &mut self.turrets {
            let pivot = turret.pivot();
            if far(pivot, ship.place) > TURRET_RANGE {
                turret.reload = TURRET_WAKES;
                continue;
            }
            // Aim where the ship will be if it flies straight on. A turn makes this miss.
            let mut target = ship.place;
            for _ in 0..3 {
                let wait = far(pivot, target) / SHOT_SPEED;
                target = add(ship.place, velocity.map(|v| v * wait));
            }
            let toward = turn_to(sub(target, pivot));
            let ready = turret.swing(toward, dt);
            turret.reload = (turret.reload - dt).max(0.0);
            // Looking along the line is the slow part, so it comes last.
            if turret.reload > 0.0 || !ready || !clear(pivot, ship.place) {
                continue;
            }
            turret.reload = TURRET_EVERY;
            self.count = self.count.wrapping_add(1);
            let off = |salt| (world::hash(self.count, turret.plot.0 ^ turret.plot.1, salt) * 2.0 - 1.0) * TURRET_SPREAD;
            let way = Turn { yaw: toward.yaw + off(24), pitch: toward.pitch + off(25), roll: 0.0 }.ahead();
            let place = add(pivot, way.map(|w| w * BARREL));
            self.shots.push(Shot { place, velocity: way.map(|w| w * SHOT_SPEED), left: SHOT_LIFE });
            self.events.push(Event::TurretFired);
        }
    }

    /// `before` is where the ship was at the start of this frame.
    fn move_shots(&mut self, dt: f32, before: Vec3) {
        let after = self.ship.place;
        for mut shot in std::mem::take(&mut self.shots) {
            let from = shot.place;
            let to = add(from, shot.velocity.map(|v| v * dt));
            shot.place = to;
            shot.left -= dt;
            // The ship moves in the same time, so step both together.
            let steps = (far(from, to) / STEP).ceil().max(1.0);
            let mut gone = shot.left <= 0.0;
            for k in 0..steps as usize {
                let (t, u) = (k as f32 / steps, (k + 1) as f32 / steps);
                let (near, next) = (along(from, to, t), along(from, to, u));
                if self.ship.crashed.is_none()
                    && nearest(sub(near, along(before, after, t)), sub(next, along(before, after, u))) < SHIP_RADIUS
                {
                    self.hit_ship();
                    gone = true;
                    break;
                }
                if world::solid(next) {
                    gone = true;
                    break;
                }
            }
            if !gone {
                self.shots.push(shot);
            }
        }
    }

    fn hit_ship(&mut self) {
        self.shield = self.shield.saturating_sub(SHOT_DAMAGE);
        self.flash = FLASH;
        self.events.push(Event::ShieldHit);
        if self.shield == 0 {
            self.ship.crashed = Some(0.0);
            self.events.push(Event::Crashed);
        }
    }

    /// A game with a fight in front of the ship, for pictures: a turret about `away` ahead, a
    /// bolt on its way to it, a shot on its way back, and another turret's wreckage beside it.
    pub fn staged(away: f32) -> Game {
        let mut game = Game::facing(away, 9.0).expect("no turret stands in the open");
        let ship = &game.ship;
        let (place, ahead) = (ship.place, ship.turn.ahead());
        let side = Turn { pitch: 0.0, ..ship.turn }.apply([1.0, 0.0, 0.0]);
        for part in [0.2, 0.5, 0.75] {
            let velocity = ahead.map(|a| a * BOLT_SPEED);
            game.bolts.push(Shot { place: add(place, ahead.map(|a| a * away * part)), velocity, left: 1.0 });
        }
        let turret = game.turrets.iter_mut().min_by(|a, b| far(a.place, place).total_cmp(&far(b.place, place))).unwrap();
        let pivot = turret.pivot();
        turret.aim = turn_to(sub(place, pivot));
        for (part, off) in [(0.25, 3.0), (0.6, 6.0)] {
            let at = add(along(pivot, place, part), side.map(|s| s * off));
            game.shots.push(Shot { place: at, velocity: turret.aim.ahead().map(|a| a * SHOT_SPEED), left: 1.0 });
        }
        game.wreck(add(pivot, side.map(|s| s * -22.0)));
        for scrap in &mut game.wreckage {
            let age = 0.35;
            scrap.age = age;
            scrap.place = add(scrap.place, scrap.velocity.map(|v| v * age));
        }
        game
    }

    /// A game where the ship is `away` from a turret and `over` it, its nose right on it, with
    /// a clear line between. Nothing if there is no such place nearby.
    fn facing(away: f32, over: f32) -> Option<Game> {
        for n in 0..3600 {
            let Some(foot) = world::turret(n / 60 - 30, n % 60 - 30) else { continue };
            let middle = add(foot, [0.0, TURRET_TALL * 0.5, 0.0]);
            for k in 0..12 {
                let (sin, cos) = (k as f32 * 0.5236).sin_cos();
                let mut game = Game::new();
                game.ship.place = add(middle, [-sin * away, over, -cos * away]);
                game.ship.turn = turn_to(sub(middle, game.ship.place));
                // Coasting along its nose at a steady pace, which makes what follows plain to reason about.
                game.ship.velocity = game.ship.turn.ahead().map(|a| a * 36.0);
                game.ship.slowing = 0.0;
                if world::solid(game.ship.place) {
                    continue;
                }
                game.wake();
                // Along the nose this turret must be the first thing met, and no other may be near.
                let seen = matches!(meets(game.ship.place, middle, &game.turrets), Some((_, Some(i))) if game.turrets[i].place == foot);
                let alone = game.turrets.iter().filter(|t| far(t.place, game.ship.place) < TURRET_RANGE + 40.0).count() == 1;
                if seen && alone {
                    return Some(game);
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ship_keeps_its_motion_and_its_nose() {
        let mut game = Game::new();
        game.turrets.clear();
        let home = [game.ship.place[0], world::CEILING - 20.0, game.ship.place[2]];
        game.ship.place = home;
        let quiet = Controls::default();
        // Pitch up and let go: the nose stays up.
        for _ in 0..15 {
            game.update(1.0 / 30.0, Controls { climb: 1.0, ..quiet });
        }
        let pitch = game.ship.turn.pitch;
        assert!(pitch > 0.5);
        game.ship.turn.pitch = 0.0;
        // Full ahead reaches the top speed and no more.
        for _ in 0..200 {
            game.update(1.0 / 30.0, Controls { thrust: 1.0, ..quiet });
            game.ship.place = home;
        }
        assert!((game.ship.speed() - FASTEST).abs() < 2.0, "top speed {}", game.ship.speed());
        // A slide to the right moves it right of its nose, and it still carries on forward.
        game.update(0.3, Controls { strafe: 1.0, ..quiet });
        assert!(game.ship.velocity[0] > 10.0 && game.ship.velocity[2] > 30.0);
        // Engines off: it coasts on, slowing, and after a while is nearly still.
        game.update(0.2, quiet);
        assert!(game.ship.speed() > 20.0);
        for _ in 0..150 {
            game.update(1.0 / 30.0, quiet);
            game.ship.place = home;
        }
        assert!(game.ship.speed() < 1.0);
        // Up and down too.
        game.update(0.3, Controls { lift: 1.0, ..quiet });
        assert!(game.ship.velocity[1] > 10.0);
    }

    #[test]
    fn any_flight_stays_sane() {
        // Fly, turn and fire at random through several games: nothing may panic or go wild.
        for seed in 0..6 {
            let mut game = Game::new();
            let pick = |step: i32, salt| (world::hash(step / 20, seed, salt) * 3.0).floor() - 1.0;
            for step in 0..3000 {
                let dt = if step % 97 == 0 { 0.1 } else { 1.0 / 30.0 };
                game.update(dt, Controls { turn: pick(step, 40), climb: pick(step, 41), thrust: pick(step, 42), strafe: pick(step, 43), lift: pick(step, 44), fire: step % 3 != 0 });
                assert!(game.ship.place.iter().all(|v| v.is_finite()));
                assert!(game.bolts.len() < 40 && game.shots.len() < 200 && game.wreckage.len() < 400);
                assert!(game.shots.iter().chain(&game.bolts).all(|s| s.place.iter().all(|v| v.is_finite())));
                game.events.clear();
                if game.ship.crashed.is_some_and(|since| since > 1.0) {
                    game = Game::new();
                }
            }
        }
    }

    #[test]
    fn nothing_shoots_at_the_start() {
        // A new flight begins out of every turret's range, so there is time to find the keys.
        let game = Game::new();
        let nearest = game.turrets.iter().map(|t| far(t.pivot(), game.ship.place)).fold(f32::MAX, f32::min);
        assert!(nearest > TURRET_RANGE, "a turret stands {nearest} from the start");
    }
    use crate::world::Kind;

    const FRAME: f32 = 1.0 / 30.0;
    const FIRE: Controls = Controls { turn: 0.0, climb: 0.0, thrust: 0.0, strafe: 0.0, lift: 0.0, fire: true };
    const COAST: Controls = Controls { turn: 0.0, climb: 0.0, thrust: 0.0, strafe: 0.0, lift: 0.0, fire: false };

    /// The turret nearest the ship.
    fn foe(game: &Game) -> &Turret {
        game.turrets.iter().min_by(|a, b| far(a.place, game.ship.place).total_cmp(&far(b.place, game.ship.place))).unwrap()
    }

    /// Does away with every turret for a long way around but one.
    fn leave_only(game: &mut Game, foot: Vec3) {
        let (i, j) = ((foot[0] / world::TURRET_PLOT).floor() as i32, (foot[2] / world::TURRET_PLOT).floor() as i32);
        game.destroyed.extend((0..961).map(|n| (i + n / 31 - 15, j + n % 31 - 15)).filter(|plot| *plot != (i, j)));
        game.turrets.clear();
        game.home = None;
        game.wake();
        assert_eq!(game.turrets.len(), 1);
    }

    fn count(game: &Game, event: Event) -> usize {
        game.events.iter().filter(|e| **e == event).count()
    }

    #[test]
    fn a_turret_straight_ahead_falls_to_the_right_number_of_bolts() {
        let mut game = Game::facing(110.0, 0.0).unwrap();
        let plot = foe(&game).plot;
        for hit in 1..=TURRET_HITS {
            game.update(FRAME, FIRE);
            assert_eq!(game.bolts.len(), 1);
            while !game.bolts.is_empty() {
                assert_eq!(game.score, 0);
                game.update(FRAME, COAST);
            }
            if hit < TURRET_HITS {
                assert_eq!((foe(&game).plot, foe(&game).hits), (plot, hit));
            }
        }
        assert_eq!(game.score, TURRET_SCORE);
        assert_eq!(count(&game, Event::TurretDestroyed), 1);
        assert_eq!(count(&game, Event::Fired), TURRET_HITS as usize);
        assert!(!game.wreckage.is_empty());
        assert!(game.turrets.iter().all(|t| t.plot != plot));
        // It stays gone after flying far away and back, and the wreckage settles.
        let place = game.ship.place;
        game.ship.place = [place[0] + 3000.0, world::CEILING, place[2]];
        game.update(FRAME, COAST);
        assert!(game.turrets.iter().all(|t| far(t.place, place) > 1000.0));
        game.ship.place = [place[0], world::CEILING, place[2]];
        for _ in 0..60 {
            game.update(FRAME, COAST);
        }
        assert!(game.turrets.iter().all(|t| t.plot != plot));
        assert!(game.wreckage.is_empty());
    }

    #[test]
    fn a_bolt_aimed_away_hits_nothing() {
        let mut game = Game::facing(110.0, 0.0).unwrap();
        game.ship.turn.yaw += 0.12;
        for _ in 0..20 {
            game.update(FRAME, FIRE);
        }
        assert!(count(&game, Event::Fired) >= 3);
        assert_eq!((game.score, count(&game, Event::TurretDestroyed)), (0, 0));
        assert!(game.turrets.iter().all(|t| t.hits == 0));
    }

    #[test]
    fn the_rate_of_fire_does_not_depend_on_the_frames() {
        for dt in [0.1, FRAME, 0.007] {
            let mut game = Game::new();
            let frames = (4.0 / dt) as usize;
            for _ in 0..frames {
                game.ship.place = [0.0, world::CEILING, 0.0];
                game.update(dt, FIRE);
            }
            let fired = count(&game, Event::Fired) as f32;
            assert!((fired - 4.0 / BOLT_EVERY).abs() <= 1.5, "{fired} bolts at {dt}");
        }
    }

    #[test]
    fn a_bolt_stops_at_a_tower() {
        let mut tried = 0;
        for (i, j) in (0..2500).map(|n| (n / 50 - 25, n % 50 - 25)) {
            let Some(t) = world::thing(i, j).filter(|t| t.kind == Kind::Tower) else { continue };
            let middle = [t.x, t.ground + t.tall * 0.7, t.z];
            // Vary how far away the bolt starts, so that it meets the tower at every part of a frame.
            let from = add(middle, [0.0, 0.0, -30.0 - (tried % 27) as f32]);
            if !clear(from, add(middle, [0.0, 0.0, -4.0])) {
                continue;
            }
            tried += 1;
            for dt in [FRAME, 0.1] {
                let mut game = Game::new();
                game.turrets.clear();
                game.bolts.push(Shot { place: from, velocity: [0.0, 0.0, BOLT_SPEED], left: BOLT_LIFE });
                while let Some(bolt) = game.bolts.first() {
                    assert!(bolt.place[2] < t.z, "through the tower at {} {}", t.x, t.z);
                    game.move_bolts(dt);
                }
            }
        }
        assert!(tried > 20, "{tried} towers tried");
    }

    #[test]
    fn a_bolt_stops_at_the_ground() {
        for dt in [FRAME, 0.1] {
            let mut game = Game::new();
            game.turrets.clear();
            game.ship.turn.pitch = -0.9;
            let end = game.target();
            assert!(far(end, game.ship.place) < 60.0);
            game.fire(dt, true);
            for _ in 0..(0.5 / dt) as usize {
                game.move_bolts(dt);
                assert!(game.bolts.iter().all(|b| !world::solid(b.place) && b.place[1] > end[1] - 0.1));
            }
            assert!(game.bolts.is_empty());
        }
    }

    #[test]
    fn a_bolt_cannot_skip_a_turret_in_a_slow_frame() {
        // Every start within one slow frame's flight, so some frames begin and end around the turret.
        for k in 0..60 {
            let mut game = Game::facing(110.0, 0.0).unwrap();
            let ahead = game.ship.turn.ahead();
            let place = add(game.ship.place, ahead.map(|a| a * k as f32 * 0.5));
            game.bolts.push(Shot { place, velocity: ahead.map(|a| a * BOLT_SPEED), left: BOLT_LIFE });
            for _ in 0..10 {
                game.move_bolts(0.1);
            }
            assert_eq!(foe(&game).hits, 1, "started {} along", k as f32 * 0.5);
        }
    }

    /// Keeps the ship still for some seconds, and counts the shots the turrets fire at it.
    fn shots_at_a_still_ship(game: &mut Game, seconds: f32) -> usize {
        let place = game.ship.place;
        for _ in 0..(seconds / FRAME) as usize {
            game.update(FRAME, COAST);
            game.ship.place = place;
            game.shield = FULL_SHIELD;
        }
        count(game, Event::TurretFired)
    }

    #[test]
    fn a_turret_fires_only_in_range() {
        let mut near = Game::facing(TURRET_RANGE - 20.0, 20.0).unwrap();
        assert!(shots_at_a_still_ship(&mut near, 8.0) >= 3);
        let mut out = Game::facing(TURRET_RANGE + 15.0, 20.0).unwrap();
        assert_eq!(shots_at_a_still_ship(&mut out, 8.0), 0);
    }

    #[test]
    fn a_turret_fires_only_with_a_clear_line() {
        let mut tried = 0;
        for foot in (0..1600).filter_map(|n| world::turret(n / 40 - 20, n % 40 - 20)) {
            let mut game = Game::new();
            game.ship.place = add(foot, [90.0, 6.0, 40.0]);
            let place = game.ship.place;
            leave_only(&mut game, foot);
            let pivot = game.turrets[0].pivot();
            // Well hidden all around, as the ship moves a little within each frame.
            let hidden = [-3.0, 0.0, 3.0].iter().all(|d| !clear(pivot, add(place, [*d, 2.0, 3.0 - *d])));
            if world::solid(place) || world::solid(add(place, [0.0, 0.0, 3.0])) || !hidden {
                continue;
            }
            tried += 1;
            assert_eq!(shots_at_a_still_ship(&mut game, 5.0), 0, "turret at {foot:?}");
        }
        assert!(tried > 5, "{tried} hidden places tried");
    }

    /// Flies past turrets, weaving or not, and counts (flights hit, shots fired, shots that hit).
    fn passes(weave: bool) -> (usize, usize, usize, usize) {
        let (mut flights, mut struck, mut fired, mut hits) = (0, 0, 0, 0);
        for foot in (0..1600).filter_map(|n| world::turret(n / 40 - 20, n % 40 - 20)) {
            let mut game = Game::new();
            game.ship.place = [foot[0] + 25.0, foot[1] + 45.0, foot[2] - 150.0];
            // Past the turret at a steady pace, straight on or sliding from side to side.
            game.ship.velocity = [0.0, 0.0, 36.0];
            game.ship.slowing = 0.0;
            leave_only(&mut game, foot);
            for n in 0..240 {
                let strafe = if !weave { 0.0 } else if (n + 12) / 24 % 2 == 0 { 1.0 } else { -1.0 };
                game.update(FRAME, Controls { strafe, ..COAST });
                if weave {
                    // Slowed sideways only, as the engines would hold the pace forward.
                    game.ship.velocity[0] -= game.ship.velocity[0] * SLOWING * FRAME;
                }
            }
            if count(&game, Event::Crashed) > 0 && game.shield > 0 {
                continue; // flew into a hill
            }
            flights += 1;
            struck += (game.shield < FULL_SHIELD) as usize;
            fired += count(&game, Event::TurretFired);
            hits += count(&game, Event::ShieldHit);
        }
        (flights, struck, fired, hits)
    }

    #[test]
    fn steady_flight_is_hit_sometimes_and_weaving_rarely() {
        let (flights, struck, fired, hits) = passes(false);
        println!("steady: {flights} flights, {struck} hit, {fired} shots, {hits} hits");
        let steady = hits as f32 / fired as f32;
        assert!(flights > 100 && struck * 5 > flights * 2, "{struck} of {flights} steady flights hit");
        assert!((0.1..0.7).contains(&steady), "{hits} of {fired} shots hit a steady ship");
        let (flights, struck, fired, hits) = passes(true);
        println!("weaving: {flights} flights, {struck} hit, {fired} shots, {hits} hits");
        assert!(fired > 100 && (hits as f32 / fired as f32) < steady / 2.0, "{hits} of {fired} shots hit a weaving ship");
    }

    #[test]
    fn a_turret_hits_a_ship_flying_straight_and_level() {
        let mut game = Game::facing(140.0, 0.0).unwrap();
        game.ship.place[1] += 25.0;
        game.ship.turn.pitch = 0.0;
        game.ship.velocity = game.ship.turn.ahead().map(|a| a * 18.0);
        let mut time = 0.0;
        while game.shield == FULL_SHIELD {
            game.update(FRAME, COAST);
            time += FRAME;
            assert!(time < 10.0 && game.ship.crashed.is_none(), "not hit after {time} seconds");
        }
        assert_eq!(game.shield, FULL_SHIELD - SHOT_DAMAGE);
        assert_eq!(count(&game, Event::ShieldHit), 1);
        assert!(game.flash > 0.0);
    }

    #[test]
    fn a_shot_cannot_skip_the_ship_in_a_slow_frame() {
        for k in 0..40 {
            let mut game = Game::new();
            game.turrets.clear();
            game.ship.velocity = game.ship.turn.ahead().map(|a| a * FASTEST);
            // Head on, at both top speeds.
            let place = add(game.ship.place, [0.0, 0.0, 10.0 + k as f32 * 0.5]);
            game.shots.push(Shot { place, velocity: [0.0, 0.0, -SHOT_SPEED], left: SHOT_LIFE });
            for _ in 0..3 {
                game.update(0.1, COAST);
            }
            assert_eq!(count(&game, Event::ShieldHit), 1, "from {}", place[2]);
        }
    }

    #[test]
    fn the_last_of_the_shield_ends_the_flight_and_a_new_game_restores_everything() {
        let mut game = Game::facing(110.0, 0.0).unwrap();
        for _ in 0..40 {
            game.update(FRAME, FIRE);
        }
        assert!(game.score > 0 && !game.destroyed.is_empty());
        game.events.clear();
        for n in 1..=FULL_SHIELD.div_ceil(SHOT_DAMAGE) {
            assert!(game.ship.crashed.is_none(), "lost after {} hits", n - 1);
            game.shield = FULL_SHIELD - (n - 1) * SHOT_DAMAGE;
            game.shots = vec![Shot { place: game.ship.place, velocity: [0.0, 1.0, 0.0], left: 1.0 }];
            game.move_shots(FRAME, game.ship.place);
        }
        assert_eq!(game.shield, 0);
        assert!(game.ship.crashed.is_some());
        assert_eq!(count(&game, Event::Crashed), 1);
        // A lost ship neither flies, fires, nor is fired at, and is lost only once.
        let place = game.ship.place;
        game.shots.push(Shot { place, velocity: [0.0, 1.0, 0.0], left: 1.0 });
        game.events.clear();
        for _ in 0..90 {
            game.update(FRAME, FIRE);
        }
        assert_eq!((game.ship.place, game.events.len()), (place, 0));

        let game = Game::new();
        assert_eq!((game.shield, game.score, game.flash), (FULL_SHIELD, 0, 0.0));
        assert!(game.ship.crashed.is_none() && game.destroyed.is_empty());
        assert!(game.bolts.is_empty() && game.shots.is_empty() && game.wreckage.is_empty());
        assert!(!game.turrets.is_empty() && game.turrets.iter().all(|t| t.hits == 0));
    }

    #[test]
    fn flying_into_a_turret_is_a_crash() {
        for dt in [FRAME, 0.1] {
            let mut game = Game::facing(60.0, 0.0).unwrap();
            game.ship.velocity = game.ship.turn.ahead().map(|a| a * FASTEST);
            game.shield = 10_000;
            let end = foe(&game).place;
            while game.ship.crashed.is_none() {
                game.update(dt, COAST);
                assert!(game.events.len() < 100 && far(game.ship.place, end) < 70.0);
            }
            assert!(far(game.ship.place, end) < 15.0);
            assert_eq!(count(&game, Event::Crashed), 1);
        }
    }

    #[test]
    fn barrels_turn_toward_the_ship() {
        let mut game = Game::facing(100.0, 20.0).unwrap();
        shots_at_a_still_ship(&mut game, 3.0);
        let turret = foe(&game);
        // It leads the ship a little, so it is only roughly on it.
        assert!(dot(turret.aim.ahead(), unit(sub(game.ship.place, turret.pivot()))) > 0.9);
    }

    #[test]
    fn the_same_flight_twice_is_the_same() {
        let fly = || {
            let mut game = Game::new();
            for n in 0..300 {
                game.update(FRAME, Controls { turn: ((n / 50) % 3) as f32 - 1.0, fire: true, thrust: 1.0, ..COAST });
            }
            (game.ship.place, game.shield, game.score, game.events)
        };
        assert_eq!(fly(), fly());
    }
}
