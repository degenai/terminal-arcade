//! The fight itself: two bodies, their fists and feet, and the rules of a match.
//!
//! Nothing here is a canned animation. A fist or a foot is a weight on the end of a limb,
//! and a punch is a push on that weight toward where the other fighter's head was. What it
//! hits, how fast it is going when it lands, and how the struck body is thrown back all come
//! out of that motion. Nothing here knows about the window, the clock or the sound card.

use crate::raster::{Vec3, add, dot, sub, unit};

/// Sizes, in metres.
pub const RING: f32 = 4.0;
const ARM: [f32; 2] = [0.31, 0.31];
const LEG: [f32; 2] = [0.46, 0.46];
const STANDING: f32 = 0.84;
const SHOULDERS: f32 = 0.2;
const HIPS: f32 = 0.11;
const FIST: f32 = 0.09;
const FOOT: f32 = 0.11;
const HEAD: f32 = 0.15;

/// The physics runs in steps this long, whatever the picture's pace.
const STEP: f32 = 1.0 / 240.0;
pub const FULL_HEALTH: f32 = 100.0;
pub const ROUND_SECONDS: f32 = 60.0;
pub const WINS_NEEDED: u32 = 2;
/// Seconds on the floor before a fighter can get up.
pub const GET_UP: f32 = 0.8;
/// Lean this far, in radians, and there is no saving it: the fighter falls.
const TOPPLE: f32 = 0.8;

/// One kind of blow: which limb, how it is thrown, how heavy it lands.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Blow {
    FastPunch,
    StrongPunch,
    FastKick,
    StrongKick,
}

struct Thrown {
    kick: bool,
    /// 0 is the leading side (left), 1 the rear (right).
    side: usize,
    /// Seconds drawing back before the push.
    windup: f32,
    /// The push on the fist or foot, as metres a second gained each second.
    push: f32,
    /// How much it counts for when it lands, per metre a second.
    weight: f32,
    /// Seconds before the limb can be used again once the blow is over.
    recover: f32,
    /// How far the shoulders turn into it, and how far the body leans.
    twist: f32,
    lean: f32,
    /// A step into the blow, in metres a second.
    lunge: f32,
}

impl Blow {
    fn thrown(self) -> Thrown {
        match self {
            Blow::FastPunch => Thrown { kick: false, side: 0, windup: 0.0, push: 130.0, weight: 0.5, recover: 0.14, twist: -0.5, lean: 0.2, lunge: 0.3 },
            Blow::StrongPunch => Thrown { kick: false, side: 1, windup: 0.17, push: 175.0, weight: 1.05, recover: 0.34, twist: 0.95, lean: 0.3, lunge: 1.2 },
            Blow::FastKick => Thrown { kick: true, side: 0, windup: 0.0, push: 100.0, weight: 0.85, recover: 0.22, twist: -0.3, lean: -0.2, lunge: 0.4 },
            Blow::StrongKick => Thrown { kick: true, side: 1, windup: 0.22, push: 120.0, weight: 1.45, recover: 0.42, twist: 0.6, lean: -0.38, lunge: 0.6 },
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    /// Held where it belongs: up in guard, or planted on the floor.
    Rest,
    /// Drawn back, before a strong blow.
    Windup,
    /// Pushed at the target.
    Strike,
    /// On its way back.
    Recover,
}

/// A fist or a foot: a weight with a place and a speed.
#[derive(Clone, Copy)]
pub struct Limb {
    pub at: Vec3,
    pub vel: Vec3,
    pub phase: Phase,
    clock: f32,
    /// Where it is being thrown.
    aim: Vec3,
    blow: Blow,
    /// How fast it was going when it ran out of reach, in the step that happened.
    spent: Option<Vec3>,
}

/// What a player asks of a fighter. The four blows are asked for once, not held.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Controls {
    /// 1 toward the other fighter, -1 away.
    pub forward: f32,
    /// 1 circles to the fighter's own right, -1 to its left.
    pub strafe: f32,
    pub guard: bool,
    pub blow: Option<Blow>,
}

impl Controls {
    /// Whether anything at all is asked for.
    pub fn any(&self) -> bool {
        self.forward != 0.0 || self.strafe != 0.0 || self.guard || self.blow.is_some()
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Event {
    /// A blow was thrown.
    Swing { strong: bool },
    /// A blow landed, this hard, on the guard or on the body.
    Hit { power: f32, blocked: bool },
    /// Knocked down, or fallen over from throwing too much.
    Down,
    Bell,
}

pub struct Fighter {
    /// Where it stands on the ring (x, z), and how it is moving.
    pub at: [f32; 2],
    pub vel: [f32; 2],
    /// The way it faces: 0 is along z, turning toward x.
    pub facing: f32,
    /// How far the body leans, forward and to its right, in radians. A blow throws this.
    pub lean: [f32; 2],
    lean_vel: [f32; 2],
    /// How far the shoulders are turned, the right one forward.
    pub twist: f32,
    twist_vel: f32,
    pub hands: [Limb; 2],
    pub feet: [Limb; 2],
    /// A step being taken by a foot: how far through it is, from where, to where.
    step: [Option<(f32, Vec3, Vec3)>; 2],
    pub health: f32,
    /// Seconds left of being dazed by a blow.
    pub stun: f32,
    /// Seconds spent on the floor, if knocked down.
    pub down: Option<f32>,
    pub guarding: bool,
    /// Off the ring.
    pub out: bool,
    /// Set when it falls over by itself, until the fight takes note.
    fell: bool,
    /// Seconds left of getting up off the floor.
    pub rising: f32,
}

/// Where the parts of a body are, worked out from how it stands and leans.
pub struct Joints {
    pub pelvis: Vec3,
    pub chest: Vec3,
    pub neck: Vec3,
    pub head: Vec3,
    pub shoulders: [Vec3; 2],
    pub hips: [Vec3; 2],
    pub forward: Vec3,
    pub right: Vec3,
    /// The way the spine points.
    pub spine: Vec3,
}

pub fn scale(a: Vec3, by: f32) -> Vec3 {
    a.map(|v| v * by)
}

pub fn length(a: Vec3) -> f32 {
    dot(a, a).sqrt()
}

/// An angle brought into -half a turn..half a turn.
fn around(angle: f32) -> f32 {
    (angle + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

/// The joint between two bones of a limb that runs from `root` to `end`: the elbow or the
/// knee. It bends toward `pole`.
pub fn bend(root: Vec3, end: Vec3, bones: [f32; 2], pole: Vec3) -> Vec3 {
    let way = sub(end, root);
    let far = length(way).clamp(0.02, bones[0] + bones[1] - 0.001);
    let along = unit(way);
    let near = (bones[0] * bones[0] - bones[1] * bones[1] + far * far) / (2.0 * far);
    let out = (bones[0] * bones[0] - near * near).max(0.0).sqrt();
    let side = sub(pole, scale(along, dot(pole, along)));
    let side = if length(side) < 1e-4 { [0.0, -1.0, 0.0] } else { unit(side) };
    add(root, add(scale(along, near), scale(side, out)))
}

impl Fighter {
    fn new(at: [f32; 2], facing: f32) -> Fighter {
        let limb = Limb { at: [0.0; 3], vel: [0.0; 3], phase: Phase::Rest, clock: 0.0, aim: [0.0; 3], blow: Blow::FastPunch, spent: None };
        let mut fighter = Fighter {
            at,
            vel: [0.0; 2],
            facing,
            lean: [0.12, 0.0],
            lean_vel: [0.0; 2],
            twist: 0.0,
            twist_vel: 0.0,
            hands: [limb; 2],
            feet: [limb; 2],
            step: [None; 2],
            health: FULL_HEALTH,
            stun: 0.0,
            down: None,
            guarding: false,
            out: false,
            fell: false,
            rising: 0.0,
        };
        let joints = fighter.joints();
        for side in 0..2 {
            fighter.hands[side].at = fighter.guard_place(&joints, side);
            fighter.feet[side].at = fighter.stance(side);
        }
        fighter
    }

    pub fn joints(&self) -> Joints {
        let (sin, cos) = self.facing.sin_cos();
        let (forward, right) = ([sin, 0.0, cos], [cos, 0.0, -sin]);
        let tilt = (self.lean[0] * self.lean[0] + self.lean[1] * self.lean[1]).sqrt();
        let over = add(scale(forward, self.lean[0]), scale(right, self.lean[1]));
        let spine = if tilt < 1e-4 { [0.0, 1.0, 0.0] } else { add([0.0, tilt.cos(), 0.0], scale(over, tilt.sin() / tilt)) };
        // A body that leans far over sinks: it is falling, or lying on the floor.
        let height = if self.out { 0.25 } else { 0.22 + (STANDING - 0.22) * tilt.min(1.5).cos().max(0.0).powf(0.7) };
        let pelvis = [self.at[0], height, self.at[1]];
        let chest = add(pelvis, scale(spine, 0.44));
        let across = add(scale(right, self.twist.cos()), scale(forward, self.twist.sin()));
        Joints {
            pelvis,
            chest,
            neck: add(pelvis, scale(spine, 0.52)),
            head: add(pelvis, scale(spine, 0.68)),
            shoulders: [sub(chest, scale(across, SHOULDERS)), add(chest, scale(across, SHOULDERS))],
            hips: [sub(pelvis, scale(right, HIPS)), add(pelvis, scale(right, HIPS))],
            forward,
            right,
            spine,
        }
    }

    /// Where a hand is held when it is not thrown: up in front, higher and closer when guarding.
    fn guard_place(&self, joints: &Joints, side: usize) -> Vec3 {
        let out = if side == 0 { -1.0 } else { 1.0 };
        if self.down.is_some() || self.out {
            return add(joints.shoulders[side], add(scale(joints.right, out * 0.25), [0.0, -0.1, 0.0]));
        }
        let (across, up, ahead) = match (self.guarding, side) {
            (true, _) => (0.07, 0.2, 0.27),
            (false, 0) => (0.1, 0.1, 0.34),
            (false, _) => (0.13, 0.06, 0.2),
        };
        add(joints.chest, add(scale(joints.right, out * across), add(scale(joints.spine, up), scale(joints.forward, ahead))))
    }

    /// Where a foot belongs on the floor: the left ahead, the right behind.
    fn stance(&self, side: usize) -> Vec3 {
        let (sin, cos) = self.facing.sin_cos();
        let (across, ahead) = if side == 0 { (-0.15, 0.2) } else { (0.15, -0.22) };
        [self.at[0] + cos * across + sin * ahead, 0.0, self.at[1] - sin * across + cos * ahead]
    }

    /// Whether it is throwing something, or getting a limb back from having thrown it.
    pub fn busy(&self) -> bool {
        self.hands.iter().chain(&self.feet).any(|limb| limb.phase != Phase::Rest)
    }

    pub fn able(&self) -> bool {
        self.stun <= 0.0 && self.rising <= 0.0 && self.down.is_none() && !self.out && self.health > 0.0
    }

    /// The spheres a blow can land on: the two hands first, as they are in front, then the
    /// head, the chest and the belly. Each is (middle, radius, how much a blow there counts,
    /// how far above the hips it is).
    fn targets(&self, joints: &Joints) -> [(Vec3, f32, f32, f32); 5] {
        let glove = if self.guarding { 0.17 } else { 0.1 };
        [
            (self.hands[0].at, glove, 0.0, 0.0),
            (self.hands[1].at, glove, 0.0, 0.0),
            (joints.head, HEAD, 1.3, 1.0),
            (joints.chest, 0.2, 1.0, 0.6),
            (add(joints.pelvis, scale(joints.spine, 0.18)), 0.19, 1.0, 0.3),
        ]
    }
}

/// How a round stands.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stage {
    /// Counting down to the bell.
    Ready(f32),
    Fighting,
    /// The round is over: how long ago, who won it if anyone, and how.
    Over { since: f32, winner: Option<usize>, how: How },
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum How {
    Knockout,
    RingOut,
    Time,
}

/// What the computer's fighter has in mind.
#[derive(Clone, Copy, Default)]
struct Mind {
    /// Seconds until it thinks again.
    wait: f32,
    plan: Controls,
    /// Seconds until it answers a blow it has seen coming, and whether it saw one.
    notice: Option<f32>,
}

pub struct Fight {
    pub fighters: [Fighter; 2],
    pub stage: Stage,
    pub seconds_left: f32,
    pub round: u32,
    pub wins: [u32; 2],
    pub events: Vec<Event>,
    minds: [Mind; 2],
    seed: u32,
    /// Time not yet turned into steps.
    owed: f32,
}

impl Fight {
    pub fn new() -> Fight {
        let mut fight = Fight {
            fighters: [Fighter::new([0.0, 0.0], 0.0), Fighter::new([0.0, 0.0], 0.0)],
            stage: Stage::Ready(1.6),
            seconds_left: ROUND_SECONDS,
            round: 0,
            wins: [0; 2],
            events: Vec::new(),
            minds: [Mind::default(); 2],
            seed: 0x2545_f491,
            owed: 0.0,
        };
        fight.next_round();
        fight
    }

    /// Whoever has won the match, once someone has.
    pub fn champion(&self) -> Option<usize> {
        (0..2).find(|who| self.wins[*who] >= WINS_NEEDED)
    }

    fn next_round(&mut self) {
        self.round += 1;
        self.fighters = [Fighter::new([-0.9, 0.0], std::f32::consts::FRAC_PI_2), Fighter::new([0.9, 0.0], -std::f32::consts::FRAC_PI_2)];
        self.stage = Stage::Ready(1.6);
        self.seconds_left = ROUND_SECONDS;
        self.minds = [Mind::default(); 2];
    }

    fn chance(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed >> 8) as f32 / (1 << 24) as f32
    }

    /// Moves the fight on by `dt` seconds. A fighter with no controls given is the computer's.
    pub fn update(&mut self, dt: f32, controls: [Option<Controls>; 2]) {
        self.owed += dt.min(0.1);
        let mut asked = controls;
        while self.owed >= STEP {
            self.owed -= STEP;
            let mut now = [Controls::default(); 2];
            for who in 0..2 {
                now[who] = match asked[who] {
                    Some(controls) => controls,
                    None => self.think(who),
                };
                // A blow is asked for once: it is thrown in the first step that can, or not at all.
                if let Some(controls) = &mut asked[who] {
                    controls.blow = None;
                }
            }
            self.step(now);
        }
    }

    fn step(&mut self, controls: [Controls; 2]) {
        match self.stage {
            Stage::Ready(left) => {
                self.stage = if left > STEP { Stage::Ready(left - STEP) } else { Stage::Fighting };
                if self.stage == Stage::Fighting {
                    self.events.push(Event::Bell);
                }
            }
            Stage::Fighting => {
                self.seconds_left -= STEP;
                self.judge();
            }
            Stage::Over { since, winner, how } => {
                self.stage = Stage::Over { since: since + STEP, winner, how };
                if since > 3.2 && self.champion().is_none() {
                    self.next_round();
                }
            }
        }
        let fighting = self.stage == Stage::Fighting;
        for who in 0..2 {
            let other = self.fighters[1 - who].at;
            let theirs = self.fighters[1 - who].joints();
            let asked = if fighting { controls[who] } else { Controls::default() };
            let swing = self.fighters[who].act(asked, other, &theirs);
            self.events.extend(swing.map(|strong| Event::Swing { strong }));
            if std::mem::take(&mut self.fighters[who].fell) {
                self.events.push(Event::Down);
            }
        }
        for who in 0..2 {
            self.strike(who);
        }
        // Two bodies can't stand in one place.
        let between = [self.fighters[1].at[0] - self.fighters[0].at[0], self.fighters[1].at[1] - self.fighters[0].at[1]];
        let apart = (between[0] * between[0] + between[1] * between[1]).sqrt().max(1e-4);
        if apart < 0.5 && self.fighters.iter().all(|f| f.down.is_none() && !f.out) {
            for (who, sign) in [(0, -1.0), (1, 1.0)] {
                for axis in 0..2 {
                    self.fighters[who].at[axis] += sign * between[axis] / apart * (0.5 - apart) * 0.5;
                }
            }
        }
    }

    /// Decides whether the round is over.
    fn judge(&mut self) {
        let lost = |f: &Fighter| f.out || f.health <= 0.0;
        let (first, second) = (lost(&self.fighters[0]), lost(&self.fighters[1]));
        let how = if self.fighters.iter().any(|f| f.out) { How::RingOut } else { How::Knockout };
        let over = match (first, second) {
            (true, true) => Some((None, how)),
            (true, false) => Some((Some(1), how)),
            (false, true) => Some((Some(0), how)),
            (false, false) if self.seconds_left <= 0.0 => {
                let (a, b) = (self.fighters[0].health, self.fighters[1].health);
                Some((if a > b { Some(0) } else if b > a { Some(1) } else { None }, How::Time))
            }
            _ => None,
        };
        if let Some((winner, how)) = over {
            self.stage = Stage::Over { since: 0.0, winner, how };
            if let Some(winner) = winner {
                self.wins[winner] += 1;
            }
            self.events.push(Event::Bell);
        }
    }

    /// Lets the blows of one fighter land on the other.
    fn strike(&mut self, who: usize) {
        let (attacker, defender) = if who == 0 {
            let (a, b) = self.fighters.split_at_mut(1);
            (&mut a[0], &mut b[0])
        } else {
            let (a, b) = self.fighters.split_at_mut(1);
            (&mut b[0], &mut a[0])
        };
        if defender.down.is_some() || defender.rising > 0.0 || defender.out {
            return;
        }
        let joints = defender.joints();
        let targets = defender.targets(&joints);
        let body = [defender.vel[0], 0.0, defender.vel[1]];
        for index in 0..4 {
            let (limb, size) = if index < 2 { (&mut attacker.hands[index], FIST) } else { (&mut attacker.feet[index - 2], FOOT) };
            // Still on its way, or at full stretch in this very step.
            let spent = limb.spent.take();
            if limb.phase != Phase::Strike && spent.is_none() {
                continue;
            }
            let moving = spent.unwrap_or(limb.vel);
            // The first thing it touches, hands before the body behind them.
            let guard = defender.guarding;
            let Some((which, target)) = targets.iter().enumerate().find(|(i, t)| (*i >= 2 || guard) && length(sub(limb.at, t.0)) < t.1 + size) else { continue };
            // Hands stop a blow only when they are held up in guard.
            if which < 2 && !defender.guarding {
                continue;
            }
            let speed = length(sub(moving, body));
            let way = if speed > 1e-3 { unit(sub(moving, body)) } else { joints.forward };
            let blocked = which < 2;
            let power = limb.blow.thrown().weight * speed;
            // The fist stops; what it was carrying goes into what it hit.
            limb.vel = scale(moving, -0.15);
            limb.phase = Phase::Recover;
            limb.clock = 0.0;
            if power < 1.5 {
                continue;
            }
            let push = [way[0], way[2]];
            if blocked {
                defender.health -= power * 0.12;
                defender.hands[which].vel = add(defender.hands[which].vel, scale(way, speed * 0.45));
                for axis in 0..2 {
                    defender.vel[axis] += push[axis] * power * 0.05;
                }
            } else {
                defender.health -= power * target.2;
                defender.stun = defender.stun.max(0.1 + power * 0.016);
                for axis in 0..2 {
                    defender.vel[axis] += push[axis] * power * 0.1;
                }
                // The higher the blow lands, the more it tips the body over.
                let tip = power * 0.42 * target.3;
                defender.lean_vel[0] += dot(way, joints.forward) * tip;
                defender.lean_vel[1] += dot(way, joints.right) * tip;
                if power * target.2 >= 15.0 || defender.health <= 0.0 {
                    defender.down = Some(0.0);
                    self.events.push(Event::Down);
                }
            }
            defender.health = defender.health.max(0.0);
            self.events.push(Event::Hit { power, blocked });
        }
    }

    /// The computer's choice of what its fighter does in this step.
    fn think(&mut self, who: usize) -> Controls {
        let (me, them) = (&self.fighters[who], &self.fighters[1 - who]);
        let gap = ((me.at[0] - them.at[0]).powi(2) + (me.at[1] - them.at[1]).powi(2)).sqrt();
        let threat = them.hands.iter().chain(&them.feet).any(|l| matches!(l.phase, Phase::Windup | Phase::Strike));
        let (their_busy, my_edge) = (them.busy() || !them.able(), me.at[0].abs().max(me.at[1].abs()) > RING - 0.9);
        let mut mind = self.minds[who];
        mind.wait -= STEP;
        let mut plan = mind.plan;
        plan.blow = None;
        if me.down.is_some() {
            // Up as soon as the legs allow.
            return Controls { forward: -0.5, ..Controls::default() };
        }

        // A blow seen coming is answered a moment later, and not always.
        if threat && gap < 1.5 && mind.notice.is_none() {
            let (quick, sees) = (0.1 + 0.16 * self.chance(), self.chance() < 0.62);
            mind.notice = Some(if sees { quick } else { f32::MAX });
        } else if !threat {
            mind.notice = None;
            plan.guard = false;
        }
        if let Some(left) = &mut mind.notice {
            *left -= STEP;
            if *left <= 0.0 {
                plan.guard = true;
                plan.forward = -0.3;
            }
        }

        if mind.wait <= 0.0 {
            mind.wait = 0.12 + 0.2 * self.chance();
            let roll = self.chance();
            plan.forward = if gap > 0.98 { 1.0 } else if gap < 0.72 { -0.6 } else { 0.0 };
            plan.strafe = if roll < 0.2 { 1.0 } else if roll < 0.4 { -1.0 } else { 0.0 };
            if my_edge {
                // Get off the edge by circling and coming in.
                plan.forward = plan.forward.max(0.4);
            }
            let in_reach = gap < 1.04;
            let roll = self.chance();
            // Strong blows when the other can't answer; quick ones otherwise.
            if in_reach && !plan.guard {
                plan.blow = if their_busy && roll < 0.5 {
                    Some(if self.chance() < 0.5 { Blow::StrongPunch } else { Blow::StrongKick })
                } else if roll < 0.3 {
                    Some(Blow::FastPunch)
                } else if roll < 0.45 {
                    Some(Blow::FastKick)
                } else if roll < 0.52 {
                    Some(Blow::StrongPunch)
                } else if roll < 0.57 {
                    Some(Blow::StrongKick)
                } else {
                    None
                };
            }
        }
        mind.plan = plan;
        self.minds[who] = mind;
        plan
    }
}

impl Fighter {
    /// One step of one fighter: its feet, its body, and its fists. `other` is where the
    /// other fighter stands, and `theirs` where its body parts are. Says whether a blow
    /// was thrown, and whether it was a strong one.
    fn act(&mut self, asked: Controls, other: [f32; 2], theirs: &Joints) -> Option<bool> {
        let dt = STEP;
        self.stun = (self.stun - dt).max(0.0);
        self.rising = (self.rising - dt).max(0.0);
        if let Some(since) = &mut self.down {
            *since += dt;
            // Up again after a moment on the floor, if there is any fight left, but only
            // when asked: the body does the getting up, the player has to want it.
            if *since > GET_UP && asked.any() && self.health > 0.0 && !self.out {
                self.down = None;
                self.rising = 0.55;
            }
        }
        let able = self.able();
        let busy = self.busy();
        self.guarding = able && asked.guard && !busy;

        // Turn to face the other, slowly while throwing something, so a blow can be sidestepped.
        let toward = (other[0] - self.at[0]).atan2(other[1] - self.at[1]);
        if able {
            let most = if busy { 1.5 } else { 8.0 } * dt;
            self.facing += around(toward - self.facing).clamp(-most, most);
        }
        let (sin, cos) = self.facing.sin_cos();
        let (forward, right) = ([sin, cos], [cos, -sin]);

        // Walk: toward and away, and around the other by stepping sideways while facing it.
        let pace = if !able { 0.0 } else if busy { 0.5 } else if self.guarding { 1.1 } else { 2.5 };
        let gap = ((other[0] - self.at[0]).powi(2) + (other[1] - self.at[1]).powi(2)).sqrt();
        // No walking through the other fighter, or shoving it across the ring.
        let ahead = if asked.forward > 0.0 && gap < 0.62 { 0.0 } else { asked.forward.clamp(-1.0, 1.0) * if asked.forward < 0.0 { 0.8 } else { 1.0 } };
        let grip = if able { 12.0 } else { 3.5 };
        for axis in 0..2 {
            let wanted = (forward[axis] * ahead + right[axis] * asked.strafe.clamp(-1.0, 1.0) * 0.85) * pace;
            self.vel[axis] += (wanted - self.vel[axis]) * (grip * dt).min(1.0);
            self.at[axis] += self.vel[axis] * dt;
        }
        if self.at[0].abs() > RING || self.at[1].abs() > RING {
            self.out = true;
        }

        // Throw a blow, if one is asked for and nothing else is in the air.
        let mut thrown = None;
        if let Some(blow) = asked.blow.filter(|_| able && !busy) {
            let how = blow.thrown();
            let limb = if how.kick { &mut self.feet[how.side] } else { &mut self.hands[how.side] };
            limb.blow = blow;
            limb.clock = 0.0;
            limb.phase = if how.windup > 0.0 { Phase::Windup } else { Phase::Strike };
            // At the head with a fist or a strong kick, at the belly with a quick one.
            limb.aim = if blow == Blow::FastKick { add(theirs.pelvis, scale(theirs.spine, 0.2)) } else { theirs.head };
            self.step[how.side] = None;
            for axis in 0..2 {
                self.vel[axis] += forward[axis] * how.lunge;
            }
            thrown = Some(how.windup > 0.0);
        }

        // What the blow in the air asks of the body: a turn of the shoulders and a lean.
        let active = self.hands.iter().chain(&self.feet).find(|l| l.phase == Phase::Windup || l.phase == Phase::Strike).copied();
        let (mut twist_to, mut lean_to, mut stiff) = (0.0, [0.12, 0.0], 95.0);
        if let Some(limb) = active {
            let how = limb.blow.thrown();
            // Drawn back first, then thrown the other way.
            let part = if limb.phase == Phase::Windup { -0.7 } else { 1.0 };
            twist_to = how.twist * part;
            lean_to = [how.lean * part.max(0.3), 0.0];
        }
        if self.guarding {
            lean_to = [0.04, 0.0];
        }
        if self.down.is_some() || self.health <= 0.0 {
            // Nothing holds it up.
            let back = if self.lean[0] > 0.3 { 1.45 } else { -1.45 };
            (lean_to, stiff, twist_to) = ([back, 0.0], 38.0, 0.0);
        } else if self.rising > 0.0 {
            // Getting up: the body rights itself.
            stiff = 150.0;
        } else if self.stun > 0.0 {
            stiff = 45.0;
        } else if self.feet.iter().any(|foot| foot.phase != Phase::Rest) {
            // On one leg.
            stiff = 50.0;
        }
        for axis in 0..2 {
            self.lean_vel[axis] += (stiff * (lean_to[axis] - self.lean[axis]) - 13.0 * self.lean_vel[axis]) * dt;
            self.lean[axis] = (self.lean[axis] + self.lean_vel[axis] * dt).clamp(-1.5, 1.5);
        }
        self.twist_vel += (260.0 * (twist_to - self.twist) - 26.0 * self.twist_vel) * dt;
        self.twist += self.twist_vel * dt;

        let joints = self.joints();
        for side in 0..2 {
            let home = self.guard_place(&joints, side);
            let pull = sub(joints.shoulders[side], scale(joints.forward, 0.22));
            let yank = Fighter::drive(&mut self.hands[side], home, pull, joints.shoulders[side], ARM[0] + ARM[1], dt);
            self.pulled(&joints, yank, 0.02);
        }
        self.walk(&joints, dt);
        // Leaning too far over is a fall, whether a blow did it or the fighter's own flailing.
        let tilt = (self.lean[0] * self.lean[0] + self.lean[1] * self.lean[1]).sqrt();
        if tilt > TOPPLE && self.down.is_none() && self.rising <= 0.0 && !self.out {
            self.down = Some(0.0);
            self.fell = true;
        }
        thrown
    }

    /// A missed blow tips the body the way the limb was going.
    fn pulled(&mut self, joints: &Joints, yank: Vec3, by: f32) {
        self.lean_vel[0] += dot(yank, joints.forward) * by;
        self.lean_vel[1] += dot(yank, joints.right) * by;
    }

    /// Moves a fist or a foot for one step. `home` is where it rests, `back` where it is
    /// drawn to before a strong blow, and it can't go farther than `reach` from `root`.
    fn drive(limb: &mut Limb, home: Vec3, back: Vec3, root: Vec3, reach: f32, dt: f32) -> Vec3 {
        let how = limb.blow.thrown();
        limb.clock += dt;
        let spring = |limb: &Limb, to: Vec3, pull: f32, drag: f32| add(scale(sub(to, limb.at), pull), scale(limb.vel, -drag));
        let gain = match limb.phase {
            Phase::Rest => spring(limb, home, 240.0, 28.0),
            Phase::Windup => {
                if limb.clock >= how.windup {
                    limb.phase = Phase::Strike;
                    limb.clock = 0.0;
                }
                spring(limb, back, 300.0, 30.0)
            }
            Phase::Strike => {
                // A steady push at a point a little past the target, so it is still gaining
                // speed when it arrives. This is the whole of a punch.
                let through = add(limb.aim, scale(unit(sub(limb.aim, root)), 0.3));
                if limb.clock > 0.32 {
                    limb.phase = Phase::Recover;
                    limb.clock = 0.0;
                }
                scale(unit(sub(through, limb.at)), how.push)
            }
            Phase::Recover => {
                if limb.clock >= how.recover {
                    limb.phase = Phase::Rest;
                }
                spring(limb, home, 130.0, 22.0)
            }
        };
        limb.vel = add(limb.vel, scale(gain, dt));
        limb.at = add(limb.at, scale(limb.vel, dt));
        // The arm or leg is only so long: at full stretch the blow is spent.
        let out = sub(limb.at, root);
        let mut yank = [0.0; 3];
        if length(out) > reach {
            let way = unit(out);
            limb.at = add(root, scale(way, reach));
            let spent = dot(limb.vel, way).max(0.0);
            if limb.phase == Phase::Strike {
                limb.spent = Some(limb.vel);
            }
            limb.vel = sub(limb.vel, scale(way, spent));
            if limb.phase == Phase::Strike {
                // A blow that meets nothing pulls on the body that threw it.
                yank = scale(way, spent * how.weight);
                limb.phase = Phase::Recover;
                limb.clock = 0.0;
            }
        }
        limb.at[1] = limb.at[1].max(0.0);
        yank
    }

    /// The feet: planted, stepping to keep under the body, or kicking.
    fn walk(&mut self, joints: &Joints, dt: f32) {
        let fallen = self.down.is_some() || self.out;
        for side in 0..2 {
            let home = self.stance(side);
            if self.feet[side].phase != Phase::Rest {
                // A kick: drawn back and up behind, then thrown like a fist.
                let back = add(joints.hips[side], add(scale(joints.forward, -0.25), [0.0, -0.45, 0.0]));
                let yank = Fighter::drive(&mut self.feet[side], home, back, joints.hips[side], LEG[0] + LEG[1], dt);
                // A leg is heavy, and there is only one foot on the floor to take it.
                self.pulled(joints, yank, 0.06);
                if self.feet[side].phase == Phase::Rest {
                    self.feet[side].at = home;
                    self.feet[side].vel = [0.0; 3];
                }
                continue;
            }
            let other_planted = self.step[1 - side].is_none() && self.feet[1 - side].phase == Phase::Rest;
            match &mut self.step[side] {
                Some((part, from, to)) => {
                    *part += dt / 0.13;
                    let t = part.min(1.0);
                    let lift = ((t * std::f32::consts::PI).sin() * 0.09).max(0.0);
                    self.feet[side].at = [from[0] + (to[0] - from[0]) * t, lift, from[2] + (to[2] - from[2]) * t];
                    if *part >= 1.0 {
                        self.step[side] = None;
                    }
                }
                None => {
                    let off = length(sub(home, self.feet[side].at));
                    // A foot left too far from where it belongs steps there, one foot at a time,
                    // and a little past, as the body is still moving.
                    if off > 0.9 || (off > 0.24 && other_planted && !fallen) {
                        let lead = [home[0] + self.vel[0] * 0.1, 0.0, home[2] + self.vel[1] * 0.1];
                        self.step[side] = Some((0.0, self.feet[side].at, lead));
                    }
                    self.feet[side].at[1] = 0.0;
                }
            }
            // A leg is only so long.
            let out = sub(self.feet[side].at, joints.hips[side]);
            if length(out) > LEG[0] + LEG[1] {
                self.feet[side].at = add(joints.hips[side], scale(unit(out), LEG[0] + LEG[1]));
                self.feet[side].at[1] = self.feet[side].at[1].max(0.0);
            }
        }
    }

    /// Where the elbows and knees are, for drawing: (elbows, knees).
    pub fn bends(&self, joints: &Joints) -> ([Vec3; 2], [Vec3; 2]) {
        let mut elbows = [[0.0; 3]; 2];
        let mut knees = [[0.0; 3]; 2];
        for side in 0..2 {
            let out = if side == 0 { -1.0 } else { 1.0 };
            // Elbows point down and out; knees point ahead.
            let pole = add([0.0, -1.0, 0.0], scale(joints.right, out * 0.7));
            elbows[side] = bend(joints.shoulders[side], self.hands[side].at, ARM, pole);
            let ahead = add(joints.forward, scale(joints.right, out * 0.2));
            knees[side] = bend(joints.hips[side], add(self.feet[side].at, [0.0, 0.06, 0.0]), LEG, add(ahead, scale(joints.spine, 0.3)));
        }
        (elbows, knees)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDLE: Controls = Controls { forward: 0.0, strafe: 0.0, guard: false, blow: None };

    /// A fight past the bell, with the two this far apart and the second standing still.
    fn facing(gap: f32) -> Fight {
        let mut fight = Fight::new();
        fight.stage = Stage::Fighting;
        fight.fighters[0] = Fighter::new([-gap / 2.0, 0.0], std::f32::consts::FRAC_PI_2);
        fight.fighters[1] = Fighter::new([gap / 2.0, 0.0], -std::f32::consts::FRAC_PI_2);
        fight
    }

    fn blow(blow: Blow) -> Option<Controls> {
        Some(Controls { blow: Some(blow), ..IDLE })
    }

    /// Throws one blow and lets it play out. Gives the health it took and the events.
    fn throw(fight: &mut Fight, what: Blow, defender: Controls) -> (f32, Vec<Event>) {
        let before = fight.fighters[1].health;
        fight.events.clear();
        fight.update(1.0 / 60.0, [blow(what), Some(defender)]);
        for _ in 0..60 {
            fight.update(1.0 / 60.0, [Some(IDLE), Some(defender)]);
        }
        (before - fight.fighters[1].health, fight.events.clone())
    }

    fn hits(events: &[Event]) -> Vec<(f32, bool)> {
        events.iter().filter_map(|e| if let Event::Hit { power, blocked } = e { Some((*power, *blocked)) } else { None }).collect()
    }

    #[test]
    fn a_quick_punch_in_reach_lands_and_out_of_reach_misses() {
        let (taken, events) = throw(&mut facing(0.95), Blow::FastPunch, IDLE);
        assert_eq!(hits(&events).len(), 1, "{events:?}");
        assert!((2.0..12.0).contains(&taken), "a quick punch took {taken}");
        assert!(events.contains(&Event::Swing { strong: false }));
        let (taken, events) = throw(&mut facing(2.2), Blow::FastPunch, IDLE);
        assert_eq!((taken, hits(&events).len()), (0.0, 0));
    }

    #[test]
    fn every_blow_lands_from_its_own_distance_and_strong_ones_hurt_more() {
        let land = |what, gap| throw(&mut facing(gap), what, IDLE).0;
        let (jab, cross) = (land(Blow::FastPunch, 0.95), land(Blow::StrongPunch, 0.95));
        let (quick, heavy) = (land(Blow::FastKick, 1.0), land(Blow::StrongKick, 1.0));
        println!("quick punch {jab}, strong punch {cross}, quick kick {quick}, strong kick {heavy}");
        assert!(jab > 2.0 && quick > 3.0);
        assert!(cross > jab * 1.6 && heavy > quick * 1.5, "{jab} {cross} {quick} {heavy}");
        assert!(heavy < 45.0 && cross < 35.0);
    }

    #[test]
    fn a_blow_with_no_room_to_gather_speed_does_less() {
        // The same punch from arm's length and from chest to chest: only the speed differs.
        let far = throw(&mut facing(0.95), Blow::StrongPunch, IDLE).0;
        let near = throw(&mut facing(0.55), Blow::StrongPunch, IDLE).0;
        assert!(near < far * 0.85, "from close {near}, from arm's length {far}");
    }

    #[test]
    fn a_guard_takes_most_of_a_punch_to_the_head() {
        let open = throw(&mut facing(0.95), Blow::StrongPunch, IDLE).0;
        let mut fight = facing(0.95);
        let guard = Controls { guard: true, ..IDLE };
        // Hands up first.
        for _ in 0..20 {
            fight.update(1.0 / 60.0, [Some(IDLE), Some(guard)]);
        }
        let (taken, events) = throw(&mut fight, Blow::StrongPunch, guard);
        assert!(hits(&events).iter().all(|(_, blocked)| *blocked) && !hits(&events).is_empty(), "{events:?}");
        assert!(taken < open * 0.3, "guarded {taken}, open {open}");
        assert!(fight.fighters[1].down.is_none());
    }

    #[test]
    fn a_blow_throws_the_body_the_way_it_was_going() {
        let mut fight = facing(0.95);
        fight.update(1.0 / 60.0, [blow(Blow::StrongPunch), Some(IDLE)]);
        let (mut back, mut away) = (0.0f32, 0.0f32);
        for _ in 0..40 {
            fight.update(1.0 / 60.0, [Some(IDLE), Some(IDLE)]);
            // The second fighter faces -x, so being thrown back is leaning away from forward.
            back = back.min(fight.fighters[1].lean[0]);
            away = away.max(fight.fighters[1].vel[0]);
        }
        assert!(back < -0.2 && away > 0.5, "leaned {back}, moved {away}");
    }

    #[test]
    fn stepping_around_makes_a_strong_blow_miss() {
        let mut fight = facing(1.0);
        fight.update(1.0 / 60.0, [blow(Blow::StrongKick), Some(IDLE)]);
        for _ in 0..50 {
            fight.update(1.0 / 60.0, [Some(IDLE), Some(Controls { strafe: 1.0, forward: -0.6, ..IDLE })]);
        }
        assert_eq!(fight.fighters[1].health, FULL_HEALTH, "{:?}", fight.events);
    }

    #[test]
    fn limbs_never_stretch() {
        let mut fight = facing(1.0);
        let blows = [Blow::FastPunch, Blow::StrongPunch, Blow::FastKick, Blow::StrongKick];
        for n in 0..1200 {
            let asked = Controls { blow: (n % 40 == 0).then_some(blows[n / 40 % 4]), forward: ((n / 90) % 3) as f32 - 1.0, strafe: ((n / 70) % 3) as f32 - 1.0, guard: false };
            fight.update(1.0 / 60.0, [Some(asked), None]);
            fight.stage = Stage::Fighting;
            for fighter in &fight.fighters {
                let joints = fighter.joints();
                for side in 0..2 {
                    assert!(length(sub(fighter.hands[side].at, joints.shoulders[side])) <= ARM[0] + ARM[1] + 0.02);
                    assert!(length(sub(fighter.feet[side].at, joints.hips[side])) <= LEG[0] + LEG[1] + 0.02);
                    assert!(fighter.feet[side].at[1] >= 0.0 && fighter.hands[side].at[1] >= 0.0, "frame {n}: {:?} {:?} down {:?} out {}", fighter.feet[side].at, fighter.hands[side].at, fighter.down, fighter.out);
                }
                let (elbows, knees) = fighter.bends(&joints);
                for side in 0..2 {
                    assert!((length(sub(elbows[side], joints.shoulders[side])) - ARM[0]).abs() < 0.01);
                    assert!((length(sub(knees[side], joints.hips[side])) - LEG[0]).abs() < 0.01);
                }
            }
        }
    }

    #[test]
    fn enough_blows_end_the_round_and_two_rounds_end_the_match() {
        let mut fight = facing(0.95);
        let mut frames = 0;
        while fight.champion().is_none() {
            let throwing = (frames % 30 == 0).then_some(if frames % 60 == 0 { Blow::StrongPunch } else { Blow::FastKick });
            // The second fighter only walks in.
            fight.update(1.0 / 60.0, [Some(Controls { blow: throwing, forward: 0.3, ..IDLE }), Some(Controls { forward: 1.0, ..IDLE })]);
            frames += 1;
            if let Stage::Over { since, winner, how } = fight.stage && since < 0.02 {
                println!("round {} to {winner:?} by {how:?}, health {} {}", fight.round, fight.fighters[0].health, fight.fighters[1].health);
            }
            assert!(frames < 60 * 240, "no end after four minutes: {:?} {:?}", fight.stage, fight.wins);
        }
        assert_eq!((fight.champion(), fight.wins[0]), (Some(0), WINS_NEEDED), "{:?} {:?}", fight.stage, fight.wins);
        assert!(fight.events.contains(&Event::Down) && fight.round >= 2);
        assert!(matches!(fight.stage, Stage::Over { winner: Some(0), .. }));
    }

    #[test]
    fn walking_off_the_ring_loses_the_round() {
        let mut fight = facing(1.0);
        for _ in 0..600 {
            fight.update(1.0 / 60.0, [Some(Controls { forward: -1.0, ..IDLE }), Some(IDLE)]);
            if fight.stage != Stage::Fighting {
                break;
            }
        }
        assert!(matches!(fight.stage, Stage::Over { winner: Some(1), how: How::RingOut, .. } | Stage::Ready(_)), "{:?}", fight.stage);
        assert_eq!(fight.wins, [0, 1]);
    }

    #[test]
    fn time_running_out_goes_to_the_healthier() {
        let mut fight = facing(3.0);
        fight.fighters[1].health = 60.0;
        fight.seconds_left = 0.05;
        for _ in 0..10 {
            fight.update(1.0 / 60.0, [Some(IDLE), Some(IDLE)]);
        }
        assert!(matches!(fight.stage, Stage::Over { winner: Some(0), how: How::Time, .. }));
    }

    #[test]
    fn two_computers_fight_a_whole_match_the_same_way_twice() {
        let run = || {
            let mut fight = Fight::new();
            let (mut frames, mut landed) = (0, 0);
            while fight.champion().is_none() {
                fight.update(1.0 / 60.0, [None, None]);
                landed += hits(&fight.events).iter().filter(|(_, blocked)| !blocked).count();
                fight.events.clear();
                frames += 1;
                assert!(frames < 60 * 600, "no end after ten minutes");
                for fighter in &fight.fighters {
                    assert!(fighter.at.iter().chain(&fighter.lean).all(|v| v.is_finite()));
                    assert!(fighter.hands.iter().chain(&fighter.feet).all(|l| l.at.iter().all(|v| v.is_finite())));
                }
            }
            (frames, landed, fight.wins, fight.round)
        };
        let (first, second) = (run(), run());
        println!("{first:?}");
        assert_eq!(first, second);
        assert!(first.1 >= 6, "only {} blows landed", first.1);
    }

    #[test]
    fn the_frame_rate_does_not_change_the_fight() {
        let run = |dt: f32| {
            let mut fight = facing(0.95);
            fight.update(dt, [blow(Blow::StrongPunch), Some(IDLE)]);
            let mut time = dt;
            while time < 1.0 {
                fight.update(dt, [Some(IDLE), Some(IDLE)]);
                time += dt;
            }
            fight.fighters[1].health
        };
        assert!((run(1.0 / 60.0) - run(1.0 / 144.0)).abs() < 0.01 && (run(1.0 / 60.0) - run(1.0 / 30.0)).abs() < 0.01);
    }
}
