//! The fight itself: two bodies, their fists and feet, and the rules of a match.
//!
//! Nothing here is a canned animation. A fist, a foot or a hammer's head is a weight on the
//! end of a limb, and a blow is a push on that weight toward where some part of the other
//! fighter was. What it hits, how fast it is going when it lands, how the struck body is
//! thrown back, and how much the thrower is pulled off balance all come out of that motion.
//! Nothing here knows about the window, the clock or the sound card.

use crate::raster::{Vec3, add, dot, sub, unit};

/// Sizes, in metres.
pub const RING: f32 = 4.0;
pub const ARM: [f32; 2] = [0.31, 0.31];
pub const LEG: [f32; 2] = [0.46, 0.46];
/// How long the hammer is, from the hand to its head.
pub const SHAFT: f32 = 0.42;
const STANDING: f32 = 0.84;
const SHOULDERS: f32 = 0.2;
const HIPS: f32 = 0.11;
const HEAD: f32 = 0.15;
/// The two can't stand closer than this, and can't walk closer than a little more.
const APART: f32 = 0.8;

/// The physics runs in steps this long, whatever the picture's pace.
const STEP: f32 = 1.0 / 240.0;
pub const FULL_HEALTH: f32 = 100.0;
pub const ROUND_SECONDS: f32 = 60.0;
pub const WINS_NEEDED: u32 = 2;
/// Seconds on the floor before a fighter can get up.
pub const GET_UP: f32 = 0.8;
/// Lean this far, in radians, and there is no saving it: the fighter falls.
const TOPPLE: f32 = 0.8;

/// The four things a player can throw. What each one is depends on the fighter.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Blow {
    FastPunch,
    StrongPunch,
    FastKick,
    StrongKick,
}

pub const BLOWS: [Blow; 4] = [Blow::FastPunch, Blow::StrongPunch, Blow::FastKick, Blow::StrongKick];

/// Where a blow is thrown.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Height {
    Head,
    Belly,
    Legs,
}

/// Who is fighting: each has its own four blows and its own way of standing up to them.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Style {
    /// Punches and kicks, a low kick among them. Good at everything, best at nothing.
    Kicker,
    /// Hands only, very fast, left and right in turn, to the head or the body. Hard to tip over.
    Boxer,
    /// A heavy hammer in the right hand: slow, long, crushing, and it pulls its owner
    /// off balance when it misses.
    Hammer,
}

pub const STYLES: [Style; 3] = [Style::Kicker, Style::Boxer, Style::Hammer];

/// One blow as one fighter throws it.
#[derive(Clone, Copy)]
pub struct Thrown {
    pub kick: bool,
    /// 0 is the leading side (left), 1 the rear (right).
    pub side: usize,
    pub at: Height,
    /// Seconds drawing back before the push.
    windup: f32,
    /// The push on the weight, as metres a second gained each second.
    push: f32,
    /// How much it counts for when it lands, per metre a second.
    weight: f32,
    /// How big the thing that lands is.
    size: f32,
    /// Seconds before the limb can be used again once the blow is over.
    recover: f32,
    /// How far the shoulders turn into it, and how far the body leans.
    twist: f32,
    lean: f32,
    /// A step into the blow, in metres a second.
    lunge: f32,
    /// Where it is drawn back to first: to the right, up and ahead of the shoulder or hip.
    back: [f32; 3],
    /// How much of the fighter's balance it uses up, of 1.
    effort: f32,
}

impl Style {
    pub fn name(self) -> &'static str {
        match self {
            Style::Kicker => "KICKER",
            Style::Boxer => "BOXER",
            Style::Hammer => "HAMMER",
        }
    }

    /// What the four buttons do for this fighter, for the screen.
    pub fn blows(self) -> [&'static str; 4] {
        match self {
            Style::Kicker => ["JAB", "CROSS", "LOW KICK", "HIGH KICK"],
            Style::Boxer => ["JAB, LEFT AND RIGHT", "HOOK", "BODY JAB", "BODY BLOW"],
            Style::Hammer => ["JAB", "HAMMER", "SHOVE KICK", "LOW SWEEP"],
        }
    }

    /// Walking speed, in metres a second.
    fn pace(self) -> f32 {
        match self {
            Style::Kicker => 2.7,
            Style::Boxer => 2.8,
            Style::Hammer => 2.1,
        }
    }

    /// How well it keeps its feet when a blow of its own pulls on it. Bigger is steadier.
    fn steady(self) -> f32 {
        match self {
            Style::Kicker => 0.7,
            Style::Boxer => 1.7,
            Style::Hammer => 0.4,
        }
    }

    /// How much of a blow gets through to it: the hammer's owner wears plate.
    fn soft(self) -> f32 {
        if self == Style::Hammer { 0.9 } else { 1.0 }
    }

    /// How big its guard is.
    fn guard(self) -> f32 {
        if self == Style::Boxer { 0.2 } else { 0.17 }
    }

    /// How far from the shoulder the weight on an arm can get.
    pub fn reach(self, side: usize) -> f32 {
        ARM[0] + ARM[1] + if self == Style::Hammer && side == 1 { SHAFT } else { 0.0 }
    }

    /// The distance it likes to fight from.
    pub fn range(self) -> f32 {
        match self {
            Style::Kicker => 1.05,
            Style::Boxer => 0.95,
            Style::Hammer => 1.3,
        }
    }

    /// One of its blows. `turn` says which hand a boxer's jab comes from this time.
    pub fn thrown(self, blow: Blow, turn: usize) -> Thrown {
        let fist = Thrown { kick: false, side: 0, at: Height::Head, windup: 0.0, push: 130.0, weight: 0.5, size: 0.09, recover: 0.22, twist: 0.5, lean: 0.2, lunge: 0.3, back: [0.0, 0.0, -0.22], effort: 0.07 };
        let foot = Thrown { kick: true, size: 0.11, back: [0.0, -0.45, -0.25], ..fist };
        match (self, blow) {
            (Style::Kicker, Blow::FastPunch) => fist,
            (Style::Kicker, Blow::StrongPunch) => Thrown { side: 1, windup: 0.17, push: 175.0, weight: 1.05, recover: 0.34, twist: 0.95, lean: 0.3, lunge: 1.2, effort: 0.2, ..fist },
            (Style::Kicker, Blow::FastKick) => Thrown { at: Height::Legs, push: 125.0, weight: 0.9, recover: 0.2, twist: 0.3, lean: -0.15, lunge: 0.4, effort: 0.12, ..foot },
            (Style::Kicker, Blow::StrongKick) => Thrown { side: 1, windup: 0.22, push: 135.0, weight: 1.45, recover: 0.42, twist: 0.6, lean: -0.38, lunge: 0.6, effort: 0.3, ..foot },

            (Style::Boxer, Blow::FastPunch) => Thrown { side: turn, push: 150.0, weight: 0.34, recover: 0.06, twist: 0.45, lunge: 0.25, effort: 0.04, ..fist },
            (Style::Boxer, Blow::StrongPunch) => Thrown { side: 1, windup: 0.12, push: 185.0, weight: 1.0, recover: 0.26, twist: 1.0, lean: 0.3, lunge: 1.0, back: [0.3, -0.05, -0.15], effort: 0.14, ..fist },
            (Style::Boxer, Blow::FastKick) => Thrown { side: turn, at: Height::Belly, push: 140.0, weight: 0.36, recover: 0.08, twist: 0.4, lean: 0.3, effort: 0.05, ..fist },
            (Style::Boxer, Blow::StrongKick) => Thrown { side: 1, at: Height::Belly, windup: 0.14, push: 175.0, weight: 1.1, recover: 0.3, twist: 0.9, lean: 0.4, lunge: 0.9, back: [0.15, -0.35, -0.1], effort: 0.16, ..fist },

            (Style::Hammer, Blow::FastPunch) => Thrown { push: 110.0, weight: 0.55, recover: 0.28, effort: 0.08, ..fist },
            (Style::Hammer, Blow::StrongPunch) => Thrown { side: 1, windup: 0.3, push: 150.0, weight: 1.35, size: 0.14, recover: 0.55, twist: 1.0, lean: 0.35, lunge: 0.9, back: [0.1, 0.55, -0.45], effort: 0.45, ..fist },
            (Style::Hammer, Blow::FastKick) => Thrown { at: Height::Belly, push: 95.0, weight: 0.9, recover: 0.26, twist: 0.2, lean: -0.2, lunge: 0.3, effort: 0.14, ..foot },
            (Style::Hammer, Blow::StrongKick) => Thrown { side: 1, at: Height::Legs, windup: 0.26, push: 140.0, weight: 1.2, size: 0.14, recover: 0.5, twist: 0.9, lean: 0.45, lunge: 0.6, back: [0.6, -0.2, -0.3], effort: 0.4, ..fist },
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

/// A fist, a foot or a hammer's head: a weight with a place and a speed.
#[derive(Clone, Copy)]
pub struct Limb {
    pub at: Vec3,
    pub vel: Vec3,
    pub phase: Phase,
    clock: f32,
    /// Where it is being thrown, and where it was when the push began.
    aim: Vec3,
    from: Vec3,
    pub how: Thrown,
    /// How fast it was going when it ran out of reach, in the step that happened.
    spent: Option<Vec3>,
}

/// What a player asks of a fighter. A blow is asked for once, not held.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Controls {
    /// 1 toward the other fighter, -1 away. Backing away is also the guard.
    pub forward: f32,
    /// 1 circles to the fighter's own right, -1 to its left.
    pub strafe: f32,
    /// With backing away: guard low, crouching, and not the head.
    pub low: bool,
    pub blow: Option<Blow>,
}

impl Controls {
    /// Whether anything at all is asked for.
    pub fn any(&self) -> bool {
        self.forward != 0.0 || self.strafe != 0.0 || self.low || self.blow.is_some()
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
    pub style: Style,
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
    /// How far down it is crouched, 0..1.
    pub crouch: f32,
    pub hands: [Limb; 2],
    pub feet: [Limb; 2],
    /// A step being taken by a foot: how far through it is, from where, to where.
    step: [Option<(f32, Vec3, Vec3)>; 2],
    pub health: f32,
    /// How well it has its balance, 0..1. Every blow thrown uses some; standing still wins it back.
    pub poise: f32,
    /// Seconds left of being dazed by a blow.
    pub stun: f32,
    /// Seconds spent on the floor, if knocked down.
    pub down: Option<f32>,
    /// Seconds left of getting up off the floor.
    pub rising: f32,
    /// Whether its guard is up, and whether it is the low one.
    pub guarding: bool,
    pub low: bool,
    /// Off the ring.
    pub out: bool,
    /// Set when it falls over by itself, until the fight takes note.
    fell: bool,
    /// Which hand a boxer's next jab comes from.
    turn: usize,
}

/// Where the parts of a body are, worked out from how it stands and leans.
pub struct Joints {
    pub pelvis: Vec3,
    pub chest: Vec3,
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
    fn new(style: Style, at: [f32; 2], facing: f32) -> Fighter {
        let limb = Limb { at: [0.0; 3], vel: [0.0; 3], phase: Phase::Rest, clock: 0.0, aim: [0.0; 3], from: [0.0; 3], how: style.thrown(Blow::FastPunch, 0), spent: None };
        let mut fighter = Fighter {
            style,
            at,
            vel: [0.0; 2],
            facing,
            lean: [0.12, 0.0],
            lean_vel: [0.0; 2],
            twist: 0.0,
            twist_vel: 0.0,
            crouch: 0.0,
            hands: [limb; 2],
            feet: [limb; 2],
            step: [None; 2],
            health: FULL_HEALTH,
            poise: 1.0,
            stun: 0.0,
            down: None,
            rising: 0.0,
            guarding: false,
            low: false,
            out: false,
            fell: false,
            turn: 0,
        };
        let joints = fighter.joints();
        for side in 0..2 {
            fighter.hands[side].at = fighter.hand_place(&joints, side);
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
        let upright = tilt.min(1.5).cos().max(0.0).powf(0.7);
        let height = if self.out { 0.25 } else { 0.22 + (STANDING - 0.22 - 0.24 * self.crouch) * upright };
        let pelvis = [self.at[0], height, self.at[1]];
        let chest = add(pelvis, scale(spine, 0.44));
        let across = add(scale(right, self.twist.cos()), scale(forward, self.twist.sin()));
        Joints {
            pelvis,
            chest,
            head: add(pelvis, scale(spine, 0.68)),
            shoulders: [sub(chest, scale(across, SHOULDERS)), add(chest, scale(across, SHOULDERS))],
            hips: [sub(pelvis, scale(right, HIPS)), add(pelvis, scale(right, HIPS))],
            forward,
            right,
            spine,
        }
    }

    /// Where a hand (or the hammer's head) is held when it is not thrown.
    fn hand_place(&self, joints: &Joints, side: usize) -> Vec3 {
        let out = if side == 0 { -1.0 } else { 1.0 };
        let from = |root: Vec3, [across, up, ahead]: [f32; 3]| add(root, add(scale(joints.right, out * across), add(scale(joints.spine, up), scale(joints.forward, ahead))));
        if self.down.is_some() || self.out {
            return add(joints.shoulders[side], add(scale(joints.right, out * 0.25), [0.0, -0.1, 0.0]));
        }
        let hammer = self.style == Style::Hammer && side == 1;
        match (self.guarding, self.low) {
            // The low guard: hands down in front of the belly and the leading thigh.
            (true, true) if hammer => from(joints.pelvis, [0.05, -0.2, 0.5]),
            (true, true) => from(joints.pelvis, [0.08, if side == 0 { -0.16 } else { 0.1 }, 0.3]),
            // The high guard: both up in front of the face.
            (true, false) if hammer => from(joints.chest, [-0.05, 0.3, 0.42]),
            (true, false) => from(joints.chest, [0.07, 0.2, 0.27]),
            // Ready: the hammer upright by the shoulder, the leading hand out, the other by the chin.
            _ if hammer => from(joints.shoulders[1], [0.08, 0.55, 0.22]),
            _ if side == 0 => from(joints.chest, [0.1, 0.1, 0.34]),
            _ => from(joints.chest, [0.13, 0.06, 0.2]),
        }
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

    /// The blow in the air, if there is one: still being drawn back, or on its way.
    pub fn coming(&self) -> Option<Thrown> {
        self.hands.iter().chain(&self.feet).find(|l| matches!(l.phase, Phase::Windup | Phase::Strike)).map(|l| l.how)
    }

    /// The middle of each leg, where a low blow lands.
    fn legs(&self, joints: &Joints) -> [Vec3; 2] {
        [0, 1].map(|side| add(scale(add(joints.hips[side], self.feet[side].at), 0.5), [0.0, 0.05, 0.0]))
    }

    /// The spheres a blow can land on: the two hands first, as they are in front, then the
    /// head, the chest, the belly and the legs. Each is (middle, radius, how much a blow
    /// there counts, how much it tips the body over).
    fn targets(&self, joints: &Joints) -> [(Vec3, f32, f32, f32); 7] {
        let glove = self.style.guard();
        let legs = self.legs(joints);
        [
            (self.hands[0].at, glove, 0.0, 0.0),
            (self.hands[1].at, glove, 0.0, 0.0),
            (joints.head, HEAD, 1.3, 1.0),
            (joints.chest, 0.2, 1.0, 0.6),
            (add(joints.pelvis, scale(joints.spine, 0.18)), 0.19, 1.0, 0.3),
            (legs[0], 0.13, 0.7, 0.25),
            (legs[1], 0.13, 0.7, 0.25),
        ]
    }

    /// Where on this body a blow at that height is thrown.
    fn mark(&self, joints: &Joints, at: Height) -> Vec3 {
        match at {
            Height::Head => joints.head,
            Height::Belly => add(joints.pelvis, scale(joints.spine, 0.2)),
            Height::Legs => self.legs(joints)[0],
        }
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
    /// Seconds until it answers a blow it has seen coming, if it has seen one, and
    /// whether it will guard low.
    notice: Option<(f32, bool)>,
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
    pub fn new(styles: [Style; 2], seed: u32) -> Fight {
        let mut fight = Fight {
            fighters: [Fighter::new(styles[0], [0.0, 0.0], 0.0), Fighter::new(styles[1], [0.0, 0.0], 0.0)],
            stage: Stage::Ready(1.6),
            seconds_left: ROUND_SECONDS,
            round: 0,
            wins: [0; 2],
            events: Vec::new(),
            minds: [Mind::default(); 2],
            seed: seed.wrapping_mul(0x9e37_79b9) | 1,
            owed: 0.0,
        };
        fight.next_round();
        fight
    }

    /// Whoever has won the match, once someone has.
    pub fn champion(&self) -> Option<usize> {
        (0..2).find(|who| self.wins[*who] >= WINS_NEEDED)
    }

    pub fn gap(&self) -> f32 {
        let (a, b) = (self.fighters[0].at, self.fighters[1].at);
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
    }

    fn next_round(&mut self) {
        self.round += 1;
        let styles = [self.fighters[0].style, self.fighters[1].style];
        self.fighters = [Fighter::new(styles[0], [-1.0, 0.0], std::f32::consts::FRAC_PI_2), Fighter::new(styles[1], [1.0, 0.0], -std::f32::consts::FRAC_PI_2)];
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
            let them = &self.fighters[1 - who];
            let theirs = them.joints();
            let marks = [Height::Head, Height::Belly, Height::Legs].map(|at| them.mark(&theirs, at));
            let asked = if fighting { controls[who] } else { Controls::default() };
            let swing = self.fighters[who].act(asked, other, marks);
            self.events.extend(swing.map(|strong| Event::Swing { strong }));
            if std::mem::take(&mut self.fighters[who].fell) {
                self.events.push(Event::Down);
            }
        }
        for who in 0..2 {
            self.strike(who);
        }
        self.keep_apart();
    }

    /// Two bodies can't be in one place: not the two fighters, and not a resting hand or
    /// foot of one inside the head or the trunk of the other.
    fn keep_apart(&mut self) {
        let between = [self.fighters[1].at[0] - self.fighters[0].at[0], self.fighters[1].at[1] - self.fighters[0].at[1]];
        let apart = (between[0] * between[0] + between[1] * between[1]).sqrt().max(1e-4);
        if apart < APART && self.fighters.iter().all(|f| f.down.is_none() && !f.out) {
            for (who, sign) in [(0, -1.0), (1, 1.0)] {
                for axis in 0..2 {
                    self.fighters[who].at[axis] += sign * between[axis] / apart * (APART - apart) * 0.5;
                }
            }
        }
        for who in 0..2 {
            let joints = self.fighters[1 - who].joints();
            let solid = self.fighters[1 - who].targets(&joints);
            let own = self.fighters[who].joints();
            let me = &mut self.fighters[who];
            let style = me.style;
            let mut limbs: Vec<&mut Limb> = me.hands.iter_mut().chain(me.feet.iter_mut()).collect();
            for (index, limb) in limbs.iter_mut().enumerate() {
                if limb.phase == Phase::Strike {
                    continue;
                }
                // The other's head, chest and belly; and for a hand, its own head and chest too.
                let mut spheres = vec![(solid[2].0, solid[2].1), (solid[3].0, solid[3].1), (solid[4].0, solid[4].1)];
                if index < 2 {
                    spheres.extend([(own.head, HEAD), (own.chest, 0.19)]);
                }
                for (middle, radius) in spheres {
                    let out = sub(limb.at, middle);
                    let room = radius + 0.07;
                    if length(out) < room {
                        limb.at = add(middle, scale(if length(out) < 1e-4 { own.forward } else { unit(out) }, room));
                    }
                }
                // Pushed aside, but still on the end of its own arm or leg.
                let (root, reach) = if index < 2 { (own.shoulders[index], style.reach(index)) } else { (own.hips[index - 2], LEG[0] + LEG[1]) };
                let out = sub(limb.at, root);
                if length(out) > reach {
                    limb.at = add(root, scale(unit(out), reach));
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
        let guard = defender.guarding;
        let toward = attacker.joints().forward;
        for index in 0..4 {
            let limb = if index < 2 { &mut attacker.hands[index] } else { &mut attacker.feet[index - 2] };
            // Still on its way, or at full stretch in this very step.
            let spent = limb.spent.take();
            if limb.phase != Phase::Strike && spent.is_none() {
                continue;
            }
            let moving = spent.unwrap_or(limb.vel);
            // The first thing it touches. Hands stop a blow only when they are held up in guard.
            let size = limb.how.size;
            let Some((which, target)) = targets.iter().enumerate().find(|(i, t)| (*i >= 2 || guard) && length(sub(limb.at, t.0)) < t.1 + size) else { continue };
            let speed = length(sub(moving, body));
            let way = if speed > 1e-3 { unit(sub(moving, body)) } else { joints.forward };
            let blocked = which < 2;
            let power = limb.how.weight * speed;
            // The fist stops; what it was carrying goes into what it hit.
            limb.vel = scale(moving, -0.15);
            limb.phase = Phase::Recover;
            limb.clock = 0.0;
            if power < 1.5 {
                continue;
            }
            let push = [way[0], way[2]];
            if blocked {
                defender.health -= power * 0.07;
                defender.hands[which].vel = add(defender.hands[which].vel, scale(way, speed * 0.45));
                for axis in 0..2 {
                    defender.vel[axis] += push[axis] * power * 0.1;
                    // A blow that is stopped throws its thrower back a little, too.
                    attacker.vel[axis] -= [toward[0], toward[2]][axis] * power * 0.04;
                }
            } else {
                defender.health -= power * target.2 * 0.75 * defender.style.soft();
                defender.stun = defender.stun.max(0.1 + power * 0.016);
                for axis in 0..2 {
                    defender.vel[axis] += push[axis] * power * 0.16;
                }
                let tip = power * 0.42 * target.3;
                defender.lean_vel[0] += dot(way, joints.forward) * tip;
                defender.lean_vel[1] += dot(way, joints.right) * tip;
                if power * target.2 >= 17.0 || defender.health <= 0.0 {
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
        let gap = self.gap();
        let (me, them) = (&self.fighters[who], &self.fighters[1 - who]);
        if me.down.is_some() {
            // Up as soon as the legs allow.
            return Controls { strafe: 1.0, ..Controls::default() };
        }
        let (style, poise) = (me.style, me.poise);
        let coming = them.coming();
        let their_busy = them.busy() || !them.able();
        let my_edge = me.at[0].abs().max(me.at[1].abs()) > RING - 0.9;
        let range = style.range();
        let mut mind = self.minds[who];
        mind.wait -= STEP;
        let mut plan = mind.plan;
        plan.blow = None;

        // A blow seen coming is answered a moment later, and not always, and not always
        // with the right guard.
        match (coming, mind.notice) {
            (Some(blow), None) if gap < them.style.range() + 0.5 => {
                let (quick, sees, right) = (0.09 + 0.15 * self.chance(), self.chance() < 0.72, self.chance() < 0.8);
                let low = (blow.at != Height::Head) == right;
                mind.notice = Some((if sees { quick } else { f32::MAX }, low));
            }
            (None, Some(_)) => {
                mind.notice = None;
                (plan.forward, plan.low) = (0.0, false);
            }
            _ => {}
        }
        let mut guarding = false;
        if let Some((left, low)) = &mut mind.notice {
            *left -= STEP;
            if *left <= 0.0 {
                (plan.forward, plan.low, plan.strafe, guarding) = (-1.0, *low, 0.0, true);
            }
        }

        if mind.wait <= 0.0 && !guarding {
            mind.wait = 0.1 + 0.18 * self.chance();
            let roll = self.chance();
            plan.low = false;
            plan.forward = if gap > range { 1.0 } else if gap < range - 0.2 && self.chance() < 0.5 { -0.7 } else { 0.0 };
            plan.strafe = if roll < 0.22 { 1.0 } else if roll < 0.44 { -1.0 } else { 0.0 };
            if my_edge {
                // Get off the edge by circling and coming in.
                plan.forward = plan.forward.max(0.5);
                plan.strafe = if plan.strafe == 0.0 { 1.0 } else { plan.strafe };
            }
            let roll = self.chance();
            // How keen it is on each of its four blows; strong ones when the other can't
            // answer, and none at all when it is off balance.
            let keen: [f32; 4] = match style {
                Style::Kicker => [0.2, 0.07, 0.26, 0.1],
                Style::Boxer => [0.36, 0.08, 0.2, 0.06],
                Style::Hammer => [0.16, 0.2, 0.14, 0.1],
            };
            if gap < range + 0.1 && poise > 0.15 {
                let opening = their_busy && self.chance() < 0.55;
                let mut left = roll;
                for (blow, want) in BLOWS.iter().zip(keen) {
                    let strong = matches!(blow, Blow::StrongPunch | Blow::StrongKick);
                    let want = if strong && poise < 0.5 { 0.0 } else if strong && opening { want + 0.3 } else { want };
                    if left < want {
                        plan.blow = Some(*blow);
                        break;
                    }
                    left -= want;
                }
            }
        }
        mind.plan = plan;
        self.minds[who] = mind;
        plan
    }
}

impl Fighter {
    /// One step of one fighter: its feet, its body, and its fists. `other` is where the
    /// other fighter stands, and `marks` where its head, belly and leading leg are. Says
    /// whether a blow was thrown, and whether it was a strong one.
    fn act(&mut self, asked: Controls, other: [f32; 2], marks: [Vec3; 3]) -> Option<bool> {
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
                self.poise = self.poise.max(0.5);
            }
        }
        let able = self.able();
        let busy = self.busy();
        // Backing away is the guard: high, or low with a crouch.
        self.guarding = able && !busy && asked.forward < 0.0;
        self.low = self.guarding && asked.low;
        let crouch = if self.low { 1.0 } else { 0.0 };
        self.crouch += (crouch - self.crouch) * (14.0 * dt).min(1.0);
        // Balance comes back, slowly while something is in the air.
        self.poise = (self.poise + if busy { 0.12 } else { 0.8 } * dt).min(1.0);

        // Turn to face the other, slowly while throwing something, so a blow can be sidestepped.
        let toward = (other[0] - self.at[0]).atan2(other[1] - self.at[1]);
        if able {
            let most = if busy { 1.5 } else { 8.0 } * dt;
            self.facing += around(toward - self.facing).clamp(-most, most);
        }
        let (sin, cos) = self.facing.sin_cos();
        let (forward, right) = ([sin, cos], [cos, -sin]);

        // Walk: toward and away, and around the other by stepping sideways while facing it.
        let pace = if !able { 0.0 } else if busy { 0.5 } else if self.low { 0.0 } else if self.guarding { 1.3 } else { self.style.pace() };
        let gap = ((other[0] - self.at[0]).powi(2) + (other[1] - self.at[1]).powi(2)).sqrt();
        // No walking into the other fighter, or shoving it across the ring.
        let ahead = if asked.forward > 0.0 && gap < APART + 0.1 { 0.0 } else { asked.forward.clamp(-1.0, 1.0) * if asked.forward < 0.0 { 0.8 } else { 1.0 } };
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
            let how = self.style.thrown(blow, self.turn);
            if self.style == Style::Boxer && matches!(blow, Blow::FastPunch | Blow::FastKick) {
                self.turn = 1 - self.turn;
            }
            let limb = if how.kick { &mut self.feet[how.side] } else { &mut self.hands[how.side] };
            limb.how = how;
            limb.clock = 0.0;
            limb.phase = if how.windup > 0.0 { Phase::Windup } else { Phase::Strike };
            limb.aim = marks[how.at as usize];
            limb.from = limb.at;
            if how.kick {
                self.step[how.side] = None;
            }
            for axis in 0..2 {
                self.vel[axis] += forward[axis] * how.lunge;
            }
            self.poise = (self.poise - how.effort).max(0.0);
            self.guarding = false;
            thrown = Some(how.windup > 0.0);
        }

        // What the blow in the air asks of the body: a turn of the shoulders and a lean.
        let active = self.hands.iter().chain(&self.feet).find(|l| l.phase == Phase::Windup || l.phase == Phase::Strike).copied();
        // The less balance is left, the looser the body holds itself up.
        let hold = 0.3 + 0.7 * self.poise;
        let (mut twist_to, mut lean_to, mut stiff, mut damp) = (0.0, [0.12, 0.0], 95.0 * hold, 4.0 + 9.0 * hold);
        if let Some(limb) = active {
            // Drawn back first, then thrown the other way. The left shoulder leads a left hand.
            let part = if limb.phase == Phase::Windup { -0.7 } else { 1.0 };
            twist_to = limb.how.twist * part * if limb.how.side == 0 { -1.0 } else { 1.0 };
            lean_to = [limb.how.lean * part.max(0.3), 0.0];
        }
        if self.guarding {
            lean_to = [if self.low { 0.3 } else { 0.04 }, 0.0];
        }
        if self.down.is_some() || self.health <= 0.0 {
            // Nothing holds it up.
            let back = if self.lean[0] > 0.3 { 1.45 } else { -1.45 };
            (lean_to, stiff, damp, twist_to) = ([back, 0.0], 38.0, 13.0, 0.0);
        } else if self.rising > 0.0 {
            // Getting up: the body rights itself.
            (stiff, damp) = (150.0, 16.0);
        } else if self.stun > 0.0 {
            stiff = stiff.min(45.0);
        } else if self.feet.iter().any(|foot| foot.phase != Phase::Rest) {
            // On one leg.
            stiff *= 0.55;
        }
        for axis in 0..2 {
            self.lean_vel[axis] += (stiff * (lean_to[axis] - self.lean[axis]) - damp * self.lean_vel[axis]) * dt;
            self.lean[axis] = (self.lean[axis] + self.lean_vel[axis] * dt).clamp(-1.5, 1.5);
        }
        self.twist_vel += (260.0 * (twist_to - self.twist) - 26.0 * self.twist_vel) * dt;
        self.twist += self.twist_vel * dt;

        let joints = self.joints();
        for side in 0..2 {
            let home = self.hand_place(&joints, side);
            let pulls = self.pulls(&joints, &self.hands[side], side, joints.shoulders[side]);
            let (yank, shove) = Fighter::drive(&mut self.hands[side], home, pulls, joints.shoulders[side], self.style.reach(side), dt);
            self.pulled(&joints, yank, 0.045, shove);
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

    /// Where a limb is drawn back to before a strong blow.
    fn pulls(&self, joints: &Joints, limb: &Limb, side: usize, root: Vec3) -> Vec3 {
        let out = if side == 0 { -1.0 } else { 1.0 };
        let [across, up, ahead] = limb.how.back;
        add(root, add(scale(joints.right, out * across), add([0.0, up, 0.0], scale(joints.forward, ahead))))
    }

    /// What a fighter's own blow does to its balance: a missed one pulls the body after it
    /// (`yank`), and the push that throws a heavy weight shoves the body the other way.
    fn pulled(&mut self, joints: &Joints, yank: Vec3, by: f32, shove: Vec3) {
        // The less balance there is left, the more a blow of its own carries the body with it.
        let steady = self.style.steady() / (1.0 + 4.0 * (1.0 - self.poise));
        let tip = sub(scale(yank, by / steady), scale(shove, 0.006 * STEP / steady));
        self.lean_vel[0] += dot(tip, joints.forward);
        self.lean_vel[1] += dot(tip, joints.right);
    }

    /// Moves a fist or a foot for one step. `home` is where it rests, `back` where it is
    /// drawn to before a strong blow, and it can't go farther than `reach` from `root`.
    /// Gives back the pull of a blow that ran out of reach, and the push on one in flight,
    /// both counted by its weight.
    fn drive(limb: &mut Limb, home: Vec3, back: Vec3, root: Vec3, reach: f32, dt: f32) -> (Vec3, Vec3) {
        let how = limb.how;
        limb.clock += dt;
        let spring = |limb: &Limb, to: Vec3, pull: f32, drag: f32| add(scale(sub(to, limb.at), pull), scale(limb.vel, -drag));
        let mut shove = [0.0; 3];
        let gain = match limb.phase {
            Phase::Rest => spring(limb, home, 240.0, 28.0),
            Phase::Windup => {
                if limb.clock >= how.windup {
                    limb.phase = Phase::Strike;
                    limb.clock = 0.0;
                    limb.from = limb.at;
                }
                spring(limb, back, 300.0, 30.0)
            }
            Phase::Strike => {
                // A steady push at a point a little past the target, on the line from where
                // the push began, so it is still gaining speed when it arrives. This is the
                // whole of a blow.
                let through = add(limb.aim, scale(unit(sub(limb.aim, limb.from)), 0.3));
                if limb.clock > 0.34 {
                    limb.phase = Phase::Recover;
                    limb.clock = 0.0;
                }
                let push = scale(unit(sub(through, limb.at)), how.push);
                shove = scale(push, how.weight);
                push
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
                // A blow that meets nothing pulls on the body that threw it.
                yank = scale(way, spent * how.weight);
                limb.phase = Phase::Recover;
                limb.clock = 0.0;
            }
            limb.vel = sub(limb.vel, scale(way, spent));
        }
        limb.at[1] = limb.at[1].max(0.0);
        (yank, shove)
    }

    /// The feet: planted, stepping to keep under the body, or kicking.
    fn walk(&mut self, joints: &Joints, dt: f32) {
        let fallen = self.down.is_some() || self.out;
        for side in 0..2 {
            let home = self.stance(side);
            if self.feet[side].phase != Phase::Rest {
                let back = self.pulls(joints, &self.feet[side], side, joints.hips[side]);
                let (yank, shove) = Fighter::drive(&mut self.feet[side], home, back, joints.hips[side], LEG[0] + LEG[1], dt);
                // A leg is heavy, and there is only one foot on the floor to take it.
                self.pulled(joints, yank, 0.07, shove);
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

    /// Where a hand really is: for the hammer's hand, back along the shaft from its head.
    pub fn grip(&self, joints: &Joints, side: usize) -> Vec3 {
        let end = self.hands[side].at;
        if self.style != Style::Hammer || side == 0 {
            return end;
        }
        let out = sub(end, joints.shoulders[1]);
        let far = (length(out) - SHAFT).clamp(0.12, ARM[0] + ARM[1]);
        add(joints.shoulders[1], scale(unit(out), far))
    }

    /// Where the elbows and knees are, for drawing: (elbows, knees).
    pub fn bends(&self, joints: &Joints) -> ([Vec3; 2], [Vec3; 2]) {
        let mut elbows = [[0.0; 3]; 2];
        let mut knees = [[0.0; 3]; 2];
        for side in 0..2 {
            let out = if side == 0 { -1.0 } else { 1.0 };
            // Elbows point down and out; knees point ahead.
            let pole = add([0.0, -1.0, 0.0], scale(joints.right, out * 0.9));
            elbows[side] = bend(joints.shoulders[side], self.grip(joints, side), ARM, pole);
            let ahead = add(joints.forward, scale(joints.right, out * 0.25));
            knees[side] = bend(joints.hips[side], add(self.feet[side].at, [0.0, 0.06, 0.0]), LEG, add(ahead, scale(joints.spine, 0.3)));
        }
        (elbows, knees)
    }
}

/// What a set of matches between two computers came to.
#[derive(Default, Debug)]
pub struct Tally {
    pub matches: u32,
    pub wins: [u32; 2],
    pub seconds: f32,
    pub knockouts: u32,
    pub ring_outs: u32,
    pub time_outs: u32,
    pub swings: u32,
    pub landed: u32,
    pub blocked: u32,
    pub falls: u32,
    /// The closest the two stood, and how much of the time they stood nearer than a pace.
    pub closest: f32,
    pub crowded: f32,
}

/// Lets two computers fight `matches` matches and counts what happened.
pub fn trial(styles: [Style; 2], matches: u32) -> Tally {
    let mut tally = Tally { closest: f32::MAX, ..Tally::default() };
    let mut steps = 0u32;
    for seed in 0..matches {
        let mut fight = Fight::new(styles, seed * 2 + 1);
        let mut frames = 0;
        let mut counted = 0;
        while fight.champion().is_none() && frames < 60 * 900 {
            fight.update(1.0 / 60.0, [None, None]);
            frames += 1;
            for event in fight.events.drain(..) {
                match event {
                    Event::Swing { .. } => tally.swings += 1,
                    Event::Hit { blocked: true, .. } => tally.blocked += 1,
                    Event::Hit { .. } => tally.landed += 1,
                    Event::Down => tally.falls += 1,
                    Event::Bell => {}
                }
            }
            if fight.stage == Stage::Fighting {
                steps += 1;
                tally.closest = tally.closest.min(fight.gap());
                tally.crowded += (fight.gap() < 0.85) as u32 as f32;
            }
            if let Stage::Over { how, .. } = fight.stage && counted < fight.round {
                counted = fight.round;
                match how {
                    How::Knockout => tally.knockouts += 1,
                    How::RingOut => tally.ring_outs += 1,
                    How::Time => tally.time_outs += 1,
                }
            }
        }
        tally.matches += 1;
        tally.seconds += frames as f32 / 60.0;
        if let Some(who) = fight.champion() {
            tally.wins[who] += 1;
        }
    }
    tally.crowded /= steps.max(1) as f32;
    tally
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDLE: Controls = Controls { forward: 0.0, strafe: 0.0, low: false, blow: None };
    const HIGH: Controls = Controls { forward: -1.0, ..IDLE };
    const LOW: Controls = Controls { forward: -1.0, low: true, ..IDLE };

    /// A fight past the bell, with the two this far apart.
    fn facing(styles: [Style; 2], gap: f32) -> Fight {
        let mut fight = Fight::new(styles, 1);
        fight.stage = Stage::Fighting;
        fight.fighters[0] = Fighter::new(styles[0], [-gap / 2.0, 0.0], std::f32::consts::FRAC_PI_2);
        fight.fighters[1] = Fighter::new(styles[1], [gap / 2.0, 0.0], -std::f32::consts::FRAC_PI_2);
        fight
    }

    fn kickers(gap: f32) -> Fight {
        facing([Style::Kicker; 2], gap)
    }

    fn blow(blow: Blow) -> Option<Controls> {
        Some(Controls { blow: Some(blow), ..IDLE })
    }

    /// Throws one blow and lets it play out, the second fighter held where it stands.
    /// Gives the health it took and the events.
    fn throw(fight: &mut Fight, what: Blow, defender: Controls) -> (f32, Vec<Event>) {
        let (before, place) = (fight.fighters[1].health, fight.fighters[1].at);
        fight.events.clear();
        // The guard goes up first.
        for _ in 0..20 {
            fight.update(1.0 / 60.0, [Some(IDLE), Some(defender)]);
            fight.fighters[1].at = place;
        }
        fight.update(1.0 / 60.0, [blow(what), Some(defender)]);
        for _ in 0..70 {
            fight.update(1.0 / 60.0, [Some(IDLE), Some(defender)]);
            if fight.events.iter().all(|e| !matches!(e, Event::Hit { .. })) {
                fight.fighters[1].at = place;
            }
        }
        (before - fight.fighters[1].health, fight.events.clone())
    }

    fn hits(events: &[Event]) -> Vec<(f32, bool)> {
        events.iter().filter_map(|e| if let Event::Hit { power, blocked } = e { Some((*power, *blocked)) } else { None }).collect()
    }

    #[test]
    fn a_quick_punch_in_reach_lands_and_out_of_reach_misses() {
        let (taken, events) = throw(&mut kickers(0.95), Blow::FastPunch, IDLE);
        assert_eq!(hits(&events).len(), 1, "{events:?}");
        assert!((2.0..12.0).contains(&taken), "a quick punch took {taken}");
        assert!(events.contains(&Event::Swing { strong: false }));
        let (taken, events) = throw(&mut kickers(2.2), Blow::FastPunch, IDLE);
        assert_eq!((taken, hits(&events).len()), (0.0, 0));
    }

    #[test]
    fn every_blow_of_every_fighter_lands_from_its_own_distance() {
        for style in STYLES {
            let mut took = [0.0; 4];
            for (i, what) in BLOWS.into_iter().enumerate() {
                // From the distance it likes, or nearer: a hammer's owner has short blows too.
                took[i] = [0.0, 0.1, 0.2, 0.35, 0.5].iter().map(|nearer| throw(&mut facing([style, Style::Kicker], style.range() - nearer), what, IDLE).0).fold(0.0, f32::max);
                assert!(took[i] > 2.0, "{style:?} {what:?} took {}", took[i]);
                assert!(took[i] < 60.0, "{style:?} {what:?} took {}", took[i]);
            }
            println!("{style:?}: {took:?}");
            assert!(took[1] > took[0] * 1.5 && took[3] > took[2] * 1.2, "{style:?} {took:?}");
        }
    }

    #[test]
    fn a_blow_with_no_room_to_gather_speed_does_less() {
        // The same punch from arm's length and from chest to chest: only the speed differs.
        let far = throw(&mut kickers(0.95), Blow::StrongPunch, IDLE).0;
        let near = throw(&mut kickers(APART), Blow::StrongPunch, IDLE).0;
        assert!(near < far * 0.97, "from close {near}, from arm's length {far}");
    }

    #[test]
    fn backing_away_is_a_guard_for_the_head_but_not_for_the_legs() {
        let open = throw(&mut kickers(0.95), Blow::StrongPunch, IDLE).0;
        let mut fight = kickers(0.95);
        let (taken, events) = throw(&mut fight, Blow::StrongPunch, HIGH);
        assert!(fight.fighters[1].guarding && !fight.fighters[1].low);
        assert!(!hits(&events).is_empty() && hits(&events).iter().all(|(_, blocked)| *blocked), "{events:?}");
        assert!(taken < open * 0.3 && fight.fighters[1].down.is_none(), "guarded {taken}, open {open}");
        // A low kick goes under it.
        let (taken, events) = throw(&mut kickers(0.95), Blow::FastKick, HIGH);
        assert!(hits(&events).iter().any(|(_, blocked)| !blocked) && taken > 2.0, "{events:?}");
    }

    #[test]
    fn the_low_guard_stops_low_blows_and_leaves_the_head_open() {
        let mut fight = kickers(0.95);
        let (taken, events) = throw(&mut fight, Blow::FastKick, LOW);
        assert!(fight.fighters[1].low && fight.fighters[1].crouch > 0.9);
        assert!(!hits(&events).is_empty() && hits(&events).iter().all(|(_, blocked)| *blocked), "{events:?} {taken}");
        // A boxer's body blow is low enough for it, too.
        let (_, events) = throw(&mut facing([Style::Boxer, Style::Kicker], 0.85), Blow::StrongKick, LOW);
        assert!(!hits(&events).is_empty() && hits(&events).iter().all(|(_, blocked)| *blocked), "{events:?}");
        // The head is open.
        let (taken, events) = throw(&mut kickers(0.95), Blow::StrongPunch, LOW);
        assert!(hits(&events).iter().any(|(_, blocked)| !blocked) && taken > 8.0, "{events:?}");
    }

    #[test]
    fn a_blow_throws_the_body_the_way_it_was_going() {
        let mut fight = kickers(0.95);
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
        let mut fight = kickers(1.0);
        fight.update(1.0 / 60.0, [blow(Blow::StrongKick), Some(IDLE)]);
        for _ in 0..50 {
            fight.update(1.0 / 60.0, [Some(IDLE), Some(Controls { strafe: 1.0, ..IDLE })]);
        }
        assert_eq!(fight.fighters[1].health, FULL_HEALTH, "{:?}", fight.events);
    }

    /// Throws the same blow at nothing as fast as it can be thrown, or with a rest between,
    /// and says how many times the fighter fell.
    fn flail(style: Style, what: Blow, rest: usize) -> usize {
        let mut fight = facing([style, Style::Kicker], 3.5);
        let mut frames_since = 0;
        for _ in 0..60 * 12 {
            // The rest is counted from when the last blow is over and done with.
            let free = !fight.fighters[0].busy() && fight.fighters[0].able();
            let ready = free && frames_since >= rest;
            frames_since = if free && !ready { frames_since + 1 } else { 0 };
            // Any key gets a fallen fighter up; the other stands far off.
            fight.update(1.0 / 60.0, [Some(Controls { blow: ready.then_some(what), strafe: 0.01, ..IDLE }), Some(IDLE)]);
            fight.fighters[0].at = [-1.75, 0.0];
            fight.fighters[1].at = [1.75, 0.0];
        }
        fight.events.iter().filter(|e| **e == Event::Down).count()
    }

    #[test]
    fn the_hammer_tips_over_its_owner_when_swung_without_a_rest_and_a_boxer_never_falls() {
        let (spam, paced) = (flail(Style::Hammer, Blow::StrongPunch, 0), flail(Style::Hammer, Blow::StrongPunch, 60));
        println!("hammer falls: {spam} flailing, {paced} paced; sweep {} and {}", flail(Style::Hammer, Blow::StrongKick, 0), flail(Style::Hammer, Blow::StrongKick, 60));
        println!("kicker high kick: {} flailing, {} paced", flail(Style::Kicker, Blow::StrongKick, 0), flail(Style::Kicker, Blow::StrongKick, 45));
        assert!(spam >= 2 && paced == 0, "{spam} falls flailing, {paced} paced");
        assert_eq!(flail(Style::Boxer, Blow::FastPunch, 0) + flail(Style::Boxer, Blow::StrongPunch, 0), 0);
        // A kicker can keep jabbing, but not keep throwing high kicks.
        assert_eq!(flail(Style::Kicker, Blow::FastPunch, 0), 0);
        assert!(flail(Style::Kicker, Blow::StrongKick, 0) >= 1 && flail(Style::Kicker, Blow::StrongKick, 45) == 0);
    }

    #[test]
    fn a_boxer_lands_more_punches_in_a_while_than_anyone_else() {
        let landed = |style: Style| {
            let mut fight = facing([style, Style::Kicker], 0.85);
            for _ in 0..180 {
                fight.update(1.0 / 60.0, [blow(Blow::FastPunch), Some(IDLE)]);
                fight.fighters[1].at = [0.425, 0.0];
                fight.fighters[1].down = None;
                fight.fighters[1].health = FULL_HEALTH;
                fight.fighters[1].lean = [0.12, 0.0];
            }
            hits(&fight.events).len()
        };
        let (boxer, kicker, hammer) = (landed(Style::Boxer), landed(Style::Kicker), landed(Style::Hammer));
        println!("punches landed in three seconds: boxer {boxer}, kicker {kicker}, hammer {hammer}");
        assert!(boxer as f32 >= kicker.max(hammer) as f32 * 1.4 && boxer >= 12, "{boxer} {kicker} {hammer}");
    }

    #[test]
    fn nobody_can_crowd_the_other_or_put_a_hand_through_them() {
        let mut fight = kickers(2.0);
        for n in 0..600 {
            // Both walk in, the first throwing whatever it has.
            let asked = Controls { forward: 1.0, blow: (n % 25 == 0).then_some(BLOWS[n / 25 % 4]), ..IDLE };
            fight.update(1.0 / 60.0, [Some(asked), Some(Controls { forward: 1.0, ..IDLE })]);
            fight.stage = Stage::Fighting;
            fight.fighters[1].health = FULL_HEALTH;
            if fight.fighters.iter().any(|f| f.down.is_some() || f.out) {
                continue;
            }
            assert!(fight.gap() > APART - 0.02, "frame {n}: {} apart", fight.gap());
            for who in 0..2 {
                let joints = fight.fighters[1 - who].joints();
                for limb in fight.fighters[who].hands.iter().filter(|l| l.phase != Phase::Strike) {
                    assert!(length(sub(limb.at, joints.head)) > HEAD && length(sub(limb.at, joints.chest)) > 0.2, "frame {n}");
                }
            }
        }
    }

    #[test]
    fn limbs_never_stretch() {
        for style in STYLES {
            let mut fight = facing([style, Style::Hammer], 1.0);
            for n in 0..1200 {
                let asked = Controls { blow: (n % 40 == 0).then_some(BLOWS[n / 40 % 4]), forward: ((n / 90) % 3) as f32 - 1.0, strafe: ((n / 70) % 3) as f32 - 1.0, low: n / 200 % 2 == 0 };
                fight.update(1.0 / 60.0, [Some(asked), None]);
                fight.stage = Stage::Fighting;
                for fighter in &fight.fighters {
                    let joints = fighter.joints();
                    for side in 0..2 {
                        assert!(length(sub(fighter.hands[side].at, joints.shoulders[side])) <= fighter.style.reach(side) + 0.02);
                        assert!(length(sub(fighter.grip(&joints, side), joints.shoulders[side])) <= ARM[0] + ARM[1] + 0.02);
                        assert!(length(sub(fighter.feet[side].at, joints.hips[side])) <= LEG[0] + LEG[1] + 0.02);
                        assert!(fighter.feet[side].at[1] >= 0.0 && fighter.hands[side].at[1] >= 0.0);
                    }
                    let (elbows, knees) = fighter.bends(&joints);
                    for side in 0..2 {
                        assert!((length(sub(elbows[side], joints.shoulders[side])) - ARM[0]).abs() < 0.01);
                        assert!((length(sub(knees[side], joints.hips[side])) - LEG[0]).abs() < 0.01);
                    }
                }
            }
        }
    }

    #[test]
    fn enough_blows_end_the_round_and_two_rounds_end_the_match() {
        let mut fight = kickers(0.95);
        let mut frames = 0;
        while fight.champion().is_none() {
            let throwing = (frames % 45 == 0).then_some(if frames % 90 == 0 { Blow::StrongPunch } else { Blow::FastKick });
            // The second fighter only walks in.
            fight.update(1.0 / 60.0, [Some(Controls { blow: throwing, forward: 0.3, ..IDLE }), Some(Controls { forward: 1.0, ..IDLE })]);
            frames += 1;
            assert!(frames < 60 * 240, "no end after four minutes: {:?} {:?}", fight.stage, fight.wins);
        }
        assert_eq!((fight.champion(), fight.wins[0]), (Some(0), WINS_NEEDED), "{:?} {:?}", fight.stage, fight.wins);
        assert!(fight.events.contains(&Event::Down) && fight.round >= 2);
    }

    #[test]
    fn a_fallen_fighter_gets_up_only_when_asked() {
        let mut fight = kickers(3.0);
        fight.fighters[0].down = Some(0.0);
        for _ in 0..240 {
            fight.update(1.0 / 60.0, [Some(IDLE), Some(IDLE)]);
        }
        assert!(fight.fighters[0].down.is_some());
        for _ in 0..90 {
            fight.update(1.0 / 60.0, [Some(Controls { strafe: 1.0, ..IDLE }), Some(IDLE)]);
        }
        assert!(fight.fighters[0].down.is_none() && fight.fighters[0].able() && fight.fighters[0].lean[0].abs() < 0.4);
    }

    #[test]
    fn walking_off_the_ring_loses_the_round() {
        let mut fight = kickers(1.0);
        for _ in 0..900 {
            fight.update(1.0 / 60.0, [Some(HIGH), Some(IDLE)]);
            if fight.stage != Stage::Fighting {
                break;
            }
        }
        assert!(matches!(fight.stage, Stage::Over { winner: Some(1), how: How::RingOut, .. }), "{:?}", fight.stage);
        assert_eq!(fight.wins, [0, 1]);
    }

    #[test]
    fn time_running_out_goes_to_the_healthier() {
        let mut fight = kickers(3.0);
        fight.fighters[1].health = 60.0;
        fight.seconds_left = 0.05;
        for _ in 0..10 {
            fight.update(1.0 / 60.0, [Some(IDLE), Some(IDLE)]);
        }
        assert!(matches!(fight.stage, Stage::Over { winner: Some(0), how: How::Time, .. }));
    }

    #[test]
    fn computers_fight_whole_matches_the_same_way_twice() {
        let run = || trial([Style::Boxer, Style::Hammer], 2);
        let (first, second) = (run(), run());
        println!("{first:?}");
        assert_eq!(format!("{first:?}"), format!("{second:?}"));
        assert!(first.matches == 2 && first.wins[0] + first.wins[1] == 2 && first.landed >= 10);
    }

    #[test]
    fn the_frame_rate_does_not_change_the_fight() {
        let run = |dt: f32| {
            let mut fight = kickers(0.95);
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
