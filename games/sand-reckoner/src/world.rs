//! The sand. Grains are poured from the ceiling, fall, roll and come to rest, and drains in
//! the floor let them out again, back to the hopper that feeds the spouts.
//!
//! What is particular to this sand: a grain that comes to rest in the open lies on exactly
//! three others, and it takes its value (its color) from those three by a small rule. So a
//! heap is also a calculation, each grain one step of it, and the order in which the grains
//! happen to arrive makes no difference to the result. A grain that merely sinks inside the
//! heap keeps the value it has, so moving sand smears what was worked out, and the smear is
//! what the next grains to land read from.

/// The walls around the world are this many cells thick, so that looking four cells down
/// from any grain always finds something.
const WALL_THICKNESS: usize = 4;
/// The value of a cell of wall. An empty cell is 0, and a grain is one more than the number it holds.
const WALL: u8 = 255;
/// A grain that may have to move, and so is on the list to be looked at.
const AWAKE: u8 = 1;
/// A grain that has moved in the open, and so works out its number again when it comes to rest.
const LOOSE: u8 = 2;

/// Steps in a second of the sand's time.
pub const STEPS_A_SECOND: u32 = 240;
/// How many threads share the work when many grains are in the air.
const THREADS: usize = 8;
/// In cells and steps.
const GRAVITY: f32 = 0.0085;
const FASTEST: f32 = 3.2;
/// How likely a grain on a slope is to roll on one more cell. This sets how steep the heaps are.
const ROLL_ON: f32 = 0.98;
const ROLLS_A_STEP: usize = 4;
/// A grain is in the open with this many empty cells above it.
const OPEN: isize = 3;
/// How many cells a gap inside the heap rises in a step, on average.
const GAP_RISES: u32 = 16;
/// A gap goes sideways once in this many cells and else straight up. The rarer, the better the
/// layers keep together as they sink, and the narrower the funnel above a drain.
const STRAIGHT: u64 = 12;
/// In a blank age one grain in this many is marked.
const MARKS: u64 = 110;
/// The marks on the walls are this many cells apart.
const MARKS_APART: usize = 192;
/// How much of the world is sand, and how much of it may be on show at once.
const FILL: f32 = 0.56;
/// Grains poured in a step for each cell of the world's width.
const POUR: f32 = 0.019;

/// How a grain works out its number from the three it lies on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Rule {
    /// Zero, but for a rare grain that is one: a clean page with a few marks to start from.
    Blank,
    /// The sum of the left and the right one, or of all three, counted around a clock of so many hours.
    Sides(u8),
    All(u8),
    /// One of Wolfram's 256 rules for two values, by its number.
    Wolfram(u8),
}

impl Rule {
    /// How many different numbers the rule gives.
    pub fn values(self) -> u8 {
        match self {
            Rule::Sides(n) | Rule::All(n) => n,
            Rule::Blank | Rule::Wolfram(_) => 2,
        }
    }

    pub fn apply(self, left: u8, middle: u8, right: u8) -> u8 {
        let n = self.values();
        let (left, middle, right) = (left % n, middle % n, right % n);
        match self {
            Rule::Blank => 0,
            Rule::Sides(n) => (left + right) % n,
            Rule::All(n) => (left + middle + right) % n,
            Rule::Wolfram(number) => number >> (left * 4 + middle * 2 + right) & 1,
        }
    }
}

/// The rules the ages go through. Each is preceded by a short blank age.
const RULES: [Rule; 8] = [
    Rule::Sides(2), Rule::All(3), Rule::Wolfram(110), Rule::Sides(5),
    Rule::All(2), Rule::Sides(3), Rule::Wolfram(30), Rule::Sides(4),
];
/// How many sets of colors the ages take turns with.
pub const DYES: usize = 6;
/// The most numbers any rule gives.
pub const VALUES: usize = 5;

/// A stretch of time in which all grains that come to rest in the open follow the same rule.
#[derive(Clone, Copy, Debug)]
pub struct Age {
    pub rule: Rule,
    pub dye: u8,
    number: u32,
    /// Grains still to come down from the air in it.
    left: u32,
}

/// Which way is down.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Down {
    South,
    West,
    North,
    East,
}

impl Down {
    pub const ALL: [Down; 4] = [Down::South, Down::West, Down::North, Down::East];

    /// One cell downward, and one cell to the right as seen by someone standing on that floor.
    fn steps(self) -> ((i32, i32), (i32, i32)) {
        match self {
            Down::South => ((0, 1), (1, 0)),
            Down::West => ((-1, 0), (0, 1)),
            Down::North => ((0, -1), (-1, 0)),
            Down::East => ((1, 0), (0, -1)),
        }
    }
}

/// One cell: empty, wall, or a grain of sand.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Cell {
    value: u8,
    /// The colors of the age it was worked out in.
    pub dye: u8,
    /// The grain's own small difference from the others. It never changes.
    pub shade: u8,
    flags: u8,
    /// The step it was worked out at.
    pub born: u32,
}

impl Cell {
    pub fn is_grain(self) -> bool {
        self.value != 0 && self.value != WALL
    }

    pub fn is_empty(self) -> bool {
        self.value == 0
    }

    /// The number the grain holds.
    pub fn number(self) -> u8 {
        if self.value == WALL { self.dye } else { self.value.saturating_sub(1) }
    }
}

/// A grain in the air. The place is in cells, with the corner of the world at (0, 0).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Mote {
    pub x: f32,
    pub y: f32,
    vx: f32,
    vy: f32,
    /// It has reached something to lie on.
    hit: bool,
    pub grain: Cell,
}

/// A hole in the floor, open for a while.
#[derive(Clone, Copy)]
struct Drain {
    at: i32,
    half: i32,
    left: u32,
}

/// Numbers that look random, the same ones for the same seed (splitmix64).
#[derive(Clone)]
struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        scramble(self.0)
    }

    /// From 0 up to but not including `end`.
    fn below(&mut self, end: u32) -> u32 {
        ((self.roll() >> 32) * end as u64 >> 32) as u32
    }

    /// From 0 to 1.
    fn part(&mut self) -> f32 {
        (self.roll() >> 40) as f32 / (1u64 << 24) as f32
    }

    fn chance(&mut self, odds: f32) -> bool {
        self.part() < odds
    }
}

fn scramble(mut n: u64) -> u64 {
    n = (n ^ n >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ n >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
    n ^ n >> 31
}

pub struct World {
    /// In cells, without the walls.
    pub width: usize,
    pub height: usize,
    /// Cells from one row to the next, walls included.
    stride: usize,
    cells: Vec<Cell>,
    pub motes: Vec<Mote>,
    /// Where the grains that are awake lie. The second list is the one being filled.
    awake: Vec<u32>,
    next: Vec<u32>,
    /// Grains that have drained and wait to be poured, and grains lying in the world.
    pub hopper: usize,
    lying: usize,
    pub down: Down,
    pub age: Age,
    drains: Vec<Drain>,
    /// Steps so far.
    pub time: u32,
    /// Steps until the world turns by itself.
    turn_in: u32,
    /// Steps since the last turn; the spouts start at the middle and spread out from there.
    since_turn: u32,
    dice: Dice,
}

impl World {
    /// An empty world with all its sand still in the hopper.
    pub fn new(width: usize, height: usize, seed: u64) -> World {
        let (width, height) = (width.max(8), height.max(8));
        let stride = width + 2 * WALL_THICKNESS;
        let mut cells = vec![Cell::default(); stride * (height + 2 * WALL_THICKNESS)];
        for (at, cell) in cells.iter_mut().enumerate() {
            let (x, y) = (at % stride, at / stride);
            let inside = |n: usize, size: usize| (WALL_THICKNESS..size + WALL_THICKNESS).contains(&n);
            if !inside(x, width) || !inside(y, height) {
                // The wall reads as zero but for a mark in the middle of each side, and more
                // at equal distances: from these the heaps on that side start their figures.
                let marked = |n: usize, size: usize| n % MARKS_APART == (size / 2 + WALL_THICKNESS) % MARKS_APART;
                let mark = if inside(x, width) { marked(x, width) } else { marked(y, height) };
                *cell = Cell { value: WALL, dye: mark as u8, ..Cell::default() };
            }
        }
        World {
            width,
            height,
            stride,
            cells,
            motes: Vec::new(),
            awake: Vec::new(),
            next: Vec::new(),
            hopper: ((width * height) as f32 * FILL) as usize,
            lying: 0,
            down: Down::South,
            age: Age { rule: RULES[0], dye: 0, number: 0, left: width as u32 * 130 },
            drains: Vec::new(),
            time: 0,
            turn_in: 100 * STEPS_A_SECOND,
            since_turn: 0,
            dice: Dice(seed),
        }
    }

    /// The same sand in a world of another size. What no longer fits goes to the hopper.
    pub fn resized(&self, width: usize, height: usize) -> World {
        let mut world = World::new(width, height, 0);
        world.dice = self.dice.clone();
        (world.down, world.age, world.time) = (self.down, self.age, self.time);
        (world.turn_in, world.since_turn) = (self.turn_in, self.since_turn);
        world.hopper = self.hopper + self.motes.len();
        // Keep hold of the floor, and of the middle of it.
        let ((dx, dy), _) = self.down.steps();
        let shift = |down: i32, old: usize, new: usize| {
            let spare = new as i32 - old as i32;
            if down > 0 { spare } else if down < 0 { 0 } else { spare / 2 }
        };
        let (sx, sy) = (shift(dx, self.width, world.width), shift(dy, self.height, world.height));
        for y in 0..self.height {
            for (x, cell) in self.row(y).iter().enumerate().filter(|(_, cell)| cell.is_grain()) {
                let (nx, ny) = (x as i32 + sx, y as i32 + sy);
                if nx >= 0 && ny >= 0 && nx < world.width as i32 && ny < world.height as i32 {
                    let at = world.index(nx, ny);
                    world.cells[at] = Cell { flags: cell.flags & !AWAKE, ..*cell };
                    world.lying += 1;
                } else {
                    world.hopper += 1;
                }
            }
        }
        world.wake_the_unsupported();
        world
    }

    fn index(&self, x: i32, y: i32) -> usize {
        ((y + WALL_THICKNESS as i32) * self.stride as i32 + x + WALL_THICKNESS as i32) as usize
    }

    /// The cells of one row, walls left out.
    pub fn row(&self, y: usize) -> &[Cell] {
        let start = self.index(0, y as i32);
        &self.cells[start..start + self.width]
    }

    /// The row above, as gravity has it, of the same cells: what lies on each of them.
    pub fn row_above(&self, y: usize) -> &[Cell] {
        let start = (self.index(0, y as i32) as isize - self.ways().0) as usize;
        &self.cells[start..start + self.width]
    }

    /// Every grain there is, wherever it is.
    pub fn grains(&self) -> usize {
        self.lying + self.motes.len() + self.hopper
    }

    pub fn awake(&self) -> usize {
        self.next.len()
    }

    /// How far it is in the list of cells to the one below, and to the one on the right.
    fn ways(&self) -> (isize, isize) {
        let ((dx, dy), (rx, ry)) = self.down.steps();
        let way = |x: i32, y: i32| y as isize * self.stride as isize + x as isize;
        (way(dx, dy), way(rx, ry))
    }

    /// How long the floor is, and how high the ceiling.
    fn floor(&self) -> (usize, usize) {
        match self.down {
            Down::South | Down::North => (self.width, self.height),
            Down::West | Down::East => (self.height, self.width),
        }
    }

    /// The place `along` the floor from its left end and `up` from it, in cells of the world.
    fn above_floor(&self, along: f32, up: f32) -> (f32, f32) {
        let (w, h) = (self.width as f32, self.height as f32);
        match self.down {
            Down::South => (along, h - up),
            Down::West => (up, along),
            Down::North => (w - along, up),
            Down::East => (w - up, h - along),
        }
    }

    pub fn step(&mut self) {
        self.time += 1;
        self.since_turn += 1;
        if self.age.left == 0 {
            self.next_age();
        }
        self.turn_in = self.turn_in.saturating_sub(1);
        if self.turn_in == 0 {
            let others: Vec<Down> = Down::ALL.into_iter().filter(|d| *d != self.down).collect();
            let down = others[self.dice.below(3) as usize];
            self.turn(down);
        }
        self.pour_from_the_spouts();
        self.drain();
        self.fly();
        self.settle();
    }

    /// Ends this age. Ages with a rule and short blank ones take turns.
    pub fn next_age(&mut self) {
        let number = self.age.number + 1;
        // An age is over when enough grains have come down in it to cover the floor so many
        // deep. So its layer is about as thick after a trickle as after a landslide.
        let wide = self.width as u32;
        let mut deep = |from: u32, more: u32| (from + self.dice.below(more)) * wide;
        // A blank age already has the colors of the age that will be written on it.
        self.age = if number % 2 == 1 {
            Age { rule: Rule::Blank, dye: (self.age.dye + 1) % DYES as u8, number, left: deep(8, 7) }
        } else {
            let rule = RULES[number as usize / 2 % RULES.len()];
            Age { rule, dye: self.age.dye, number, left: deep(45, 45) }
        };
    }

    /// Makes another side of the world the floor.
    pub fn turn(&mut self, down: Down) {
        // The world is wider than it is high, so with a side wall for a floor the sand towers up
        // and flows a lot, which smears the figures: not for too long.
        let least = if matches!(down, Down::South | Down::North) { 80 } else { 28 };
        self.turn_in = (least + self.dice.below(least / 2)) * STEPS_A_SECOND;
        if down == self.down {
            return;
        }
        self.down = down;
        self.since_turn = 0;
        self.drains.clear();
        self.wake_the_unsupported();
    }

    fn wake_the_unsupported(&mut self) {
        let (down, right) = self.ways();
        for y in 0..self.height {
            for x in 0..self.width {
                let at = self.index(x as i32, y as i32);
                let below = at as isize + down;
                if [below - right, below, below + right].iter().any(|b| self.cells[*b as usize].is_empty()) {
                    self.wake(at);
                }
            }
        }
    }

    fn wake(&mut self, at: usize) {
        let cell = &mut self.cells[at];
        if cell.is_grain() && cell.flags & AWAKE == 0 {
            cell.flags |= AWAKE;
            self.next.push(at as u32);
        }
    }

    /// Wakes the three grains that lay on a cell that has just become empty, the
    /// middle one mostly first, as the first of them takes the place.
    fn wake_above(&mut self, at: usize) {
        let (down, right) = self.ways();
        let above = at as isize - down;
        let roll = self.dice.roll();
        let side = if roll >> 63 == 0 { right } else { -right };
        let order = if roll % STRAIGHT != 0 { [0, side, -side] } else { [side, 0, -side] };
        for way in order {
            self.wake((above + way) as usize);
        }
    }

    /// Takes the grain out of a cell.
    fn take(&mut self, at: usize) -> Cell {
        let grain = std::mem::take(&mut self.cells[at]);
        self.lying -= 1;
        self.wake_above(at);
        grain
    }

    fn pour_from_the_spouts(&mut self) {
        let (long, high) = self.floor();
        if self.lying + self.motes.len() > self.width * self.height * 64 / 100 {
            return;
        }
        // Three streams that wander along the ceiling, each at its own pace.
        let t = self.since_turn as f32 / STEPS_A_SECOND as f32;
        let spread = (t / 25.0).min(1.0);
        let much = (self.width as f32 * POUR / 3.0).max(0.4);
        for (pace, start) in [(0.071, 0.0f32), (0.047, 2.1), (0.031, 4.2)] {
            let sway = (t * pace + start).sin() * 0.75 + (t * pace * 2.7 + start * 1.7).sin() * 0.25;
            let along = long as f32 * (0.5 + 0.46 * spread * sway);
            let count = much as usize + self.dice.chance(much.fract()) as usize;
            for _ in 0..count {
                let wide = (self.dice.part() + self.dice.part() - 1.0) * 12.0;
                let up = high as f32 - 1.0 - self.dice.part() * 2.0;
                let (x, y) = self.above_floor(along + wide, up);
                self.pour(x, y);
            }
        }
    }

    /// Lets one grain from the hopper go at a place in the air.
    fn pour(&mut self, x: f32, y: f32) {
        let (x, y) = (x.clamp(0.0, self.width as f32 - 0.01), y.clamp(0.0, self.height as f32 - 0.01));
        if self.hopper == 0 || !self.cells[self.index(x as i32, y as i32)].is_empty() {
            return;
        }
        self.hopper -= 1;
        let grain = Cell { value: 1, dye: self.age.dye, shade: self.dice.roll() as u8, flags: 0, born: self.time };
        self.launch(x, y, 0.25, grain);
    }

    /// Puts a grain in the air, falling at about the speed given.
    fn launch(&mut self, x: f32, y: f32, speed: f32, grain: Cell) {
        let ((dx, dy), (rx, ry)) = self.down.steps();
        let fall = speed * (0.5 + self.dice.part());
        let sway = (self.dice.part() - 0.5) * 0.05;
        let of = |d: i32, r: i32| d as f32 * fall + r as f32 * sway;
        self.motes.push(Mote { x, y, vx: of(dx, rx), vy: of(dy, ry), hit: false, grain });
    }

    /// Opens drains when the hopper runs low, and lets out the sand that lies on them.
    fn drain(&mut self) {
        let (long, _) = self.floor();
        self.drains.retain_mut(|d| {
            d.left = d.left.saturating_sub(1);
            d.left > 0
        });
        let low = self.hopper < self.width * 12 || self.lying > self.width * self.height * 62 / 100;
        if !low {
            return;
        }
        while self.drains.len() < 2 {
            let half = (long as i32 / 45).max(1);
            let left = (14 + self.dice.below(16)) * STEPS_A_SECOND;
            self.drains.push(Drain { at: self.dice.below(long as u32) as i32, half, left });
        }
        for i in 0..self.drains.len() {
            let drain = self.drains[i];
            for along in (drain.at - drain.half).max(0)..(drain.at + drain.half).min(long as i32) {
                if self.dice.chance(0.4) {
                    let (x, y) = self.above_floor(along as f32 + 0.5, 0.5);
                    let at = self.index(x as i32, y as i32);
                    if self.cells[at].is_grain() {
                        self.take(at);
                        self.hopper += 1;
                    }
                }
            }
        }
    }

    /// Takes the sand around a place away to the hopper.
    pub fn dig(&mut self, x: f32, y: f32, radius: f32) {
        self.around(x, y, radius, |world, at, _, _| {
            if world.cells[at].is_grain() && world.dice.chance(0.2) {
                world.take(at);
                world.hopper += 1;
            }
        });
    }

    /// Pours sand from the hopper around a place.
    pub fn sprinkle(&mut self, x: f32, y: f32, radius: f32) {
        self.around(x, y, radius, |world, _, x, y| {
            if world.dice.chance(0.03) {
                world.pour(x, y);
            }
        });
    }

    fn around(&mut self, x: f32, y: f32, radius: f32, mut each: impl FnMut(&mut World, usize, f32, f32)) {
        let span = |middle: f32, size: usize| ((middle - radius).max(0.0) as i32, (middle + radius).min(size as f32 - 1.0) as i32);
        let ((x0, x1), (y0, y1)) = (span(x, self.width), span(y, self.height));
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                let (px, py) = (cx as f32 + 0.5, cy as f32 + 0.5);
                if (px - x).hypot(py - y) <= radius {
                    each(self, self.index(cx, cy), px, py);
                }
            }
        }
    }

    /// Moves the grains in the air, and lays down the ones that hit something.
    fn fly(&mut self) {
        // Flying only looks at the sand and changes nothing in it, so many hands can share it.
        let mut motes = std::mem::take(&mut self.motes);
        let share = motes.len().div_ceil(THREADS).max(4000);
        if share >= motes.len() {
            motes.iter_mut().for_each(|mote| self.fly_one(mote));
        } else {
            let world = &*self;
            std::thread::scope(|scope| {
                for part in motes.chunks_mut(share) {
                    scope.spawn(move || part.iter_mut().for_each(|mote| world.fly_one(mote)));
                }
            });
        }
        // Laying down is done one by one, always in the same order.
        let mut i = 0;
        while i < motes.len() {
            if motes[i].hit {
                let mote = motes.swap_remove(i);
                self.land(self.index(mote.x as i32, mote.y as i32), mote.grain);
            } else {
                i += 1;
            }
        }
        self.motes = motes;
    }

    /// Moves one grain through the air until it hits something or its step is over.
    fn fly_one(&self, mote: &mut Mote) {
        let ((dx, dy), _) = self.down.steps();
        let (down, _) = self.ways();
        let (w, h) = (self.width as f32 - 0.01, self.height as f32 - 0.01);
        mote.vx = (mote.vx + dx as f32 * GRAVITY).clamp(-FASTEST, FASTEST);
        mote.vy = (mote.vy + dy as f32 * GRAVITY).clamp(-FASTEST, FASTEST);
        // Go in strides of at most a cell, so that nothing is jumped over.
        let strides = mote.vx.abs().max(mote.vy.abs()).ceil().max(1.0);
        for _ in 0..strides as u32 {
            let (x, y) = (mote.x + mote.vx / strides, mote.y + mote.vy / strides);
            let to = self.index(x.floor() as i32, y.floor() as i32);
            let there = self.cells[to];
            // Sand that is itself still dropping is no floor to land on: go past it.
            if there.is_empty() || there.flags & AWAKE != 0 && self.cells[(to as isize + down) as usize].is_empty() {
                (mote.x, mote.y) = (x, y);
                continue;
            }
            // The ceiling or a side wall turns it back; the floor and other sand stop it.
            let falling = mote.vx * dx as f32 + mote.vy * dy as f32;
            if there.value == WALL && (falling <= 0.0 || self.beside(x, y)) {
                let (along, across) = if dy == 0 { (&mut mote.vx, &mut mote.vy) } else { (&mut mote.vy, &mut mote.vx) };
                *across *= -0.4;
                if falling <= 0.0 {
                    *along = 0.0;
                }
                (mote.x, mote.y) = (mote.x.clamp(0.0, w), mote.y.clamp(0.0, h));
            } else {
                mote.hit = true;
            }
            return;
        }
    }

    /// Whether a place is past one of the side walls.
    fn beside(&self, x: f32, y: f32) -> bool {
        match self.down {
            Down::South | Down::North => x < 0.0 || x >= self.width as f32,
            Down::West | Down::East => y < 0.0 || y >= self.height as f32,
        }
    }

    /// Lays a grain in a cell, or in the first empty one above it if it is taken.
    fn land(&mut self, at: usize, grain: Cell) {
        let (down, _) = self.ways();
        let mut at = at as isize;
        while self.cells[at as usize].is_grain() {
            at -= down;
        }
        if self.cells[at as usize].value == WALL {
            // Sand up to the ceiling: back to the hopper with it.
            self.hopper += 1;
            return;
        }
        self.cells[at as usize] = Cell { flags: AWAKE | LOOSE, ..grain };
        self.lying += 1;
        self.next.push(at as u32);
        self.age.left = self.age.left.saturating_sub(1);
    }

    /// Moves every grain that is awake a little, or lets it come to rest.
    fn settle(&mut self) {
        std::mem::swap(&mut self.awake, &mut self.next);
        let awake = std::mem::take(&mut self.awake);
        let (down, right) = self.ways();
        for &at in &awake {
            let at = at as usize;
            if self.cells[at].is_grain() && self.cells[at].flags & AWAKE != 0 {
                // A grain rolling in the open is quicker than one squeezing down inside the heap.
                let mut at = at;
                for _ in 0..ROLLS_A_STEP {
                    match self.settle_one(at, down, right) {
                        Some(to) if self.cells[to].flags & LOOSE != 0 => at = to,
                        Some(to) => {
                            self.fill_the_gap(at, down, right);
                            at = to;
                            break;
                        }
                        None => break,
                    }
                }
                if self.cells[at].flags & AWAKE != 0 {
                    self.next.push(at as u32);
                }
            }
        }
        // Keep the list's memory for the next step.
        self.awake = awake;
        self.awake.clear();
        if self.next.len() > self.lying * 2 + 64 {
            self.next.sort_unstable();
            self.next.dedup();
        }
    }

    /// Gives one grain a turn: it moves, and the answer is where to, or it waits or comes to rest.
    fn settle_one(&mut self, at: usize, down: isize, right: isize) -> Option<usize> {
        let place = |way: isize| (at as isize + way) as usize;
        let empty = |world: &World, way: isize| world.cells[place(way)].is_empty();
        if empty(self, down) {
            // A real drop: into the air with it. A slab without support crumbles from below.
            if empty(self, 2 * down) && empty(self, 3 * down) {
                if self.dice.chance(0.35) {
                    let grain = self.take(at);
                    let (x, y) = ((at % self.stride - WALL_THICKNESS) as f32, (at / self.stride - WALL_THICKNESS) as f32);
                    let grain = Cell { flags: 0, ..grain };
                    // It starts a cell lower, clear of the grains that slide into the place it left.
                    let ((dx, dy), _) = self.down.steps();
                    self.launch(x + 0.5 + dx as f32, y + 0.5 + dy as f32, 0.3, grain);
                }
                return None;
            }
            // Two empty cells are a fall and not a gap closing: what falls is worked out anew.
            if empty(self, 2 * down) {
                self.cells[at].flags |= LOOSE;
            }
            // Not all at once, or the gaps would rise through the heap in ranks like soldiers.
            return self.dice.chance(0.6).then(|| self.shift(at, place(down), down));
        }
        if empty(self, down + right) || empty(self, down - right) || empty(self, right) || empty(self, -right) {
            let side = if self.dice.chance(0.5) { right } else { -right };
            let buried = !empty(self, -down);
            for side in [side, -side] {
                if empty(self, down + side) {
                    // A buried grain at the edge of a drop mostly stays put. Otherwise sand left
                    // hanging by a turn would stir itself into dust instead of crumbling away.
                    if buried && (2..=4).any(|n| empty(self, n * down + side)) && !self.dice.chance(0.04) {
                        return None;
                    }
                    if empty(self, 2 * down + side) {
                        self.cells[at].flags |= LOOSE;
                    }
                    return Some(self.shift(at, place(down + side), down));
                }
            }
            // On a step of a slope: friction holds some grains, the rest roll on.
            for side in [side, -side] {
                if empty(self, side) && empty(self, 2 * side) && empty(self, 2 * side + down) && self.dice.chance(ROLL_ON) {
                    return Some(self.shift(at, place(side), down));
                }
            }
        }
        // It lies on three grains. If it came here in the open it reads them, once they have
        // worked out their own.
        if self.cells[at].flags & LOOSE != 0 {
            let below = [down - right, down, down + right].map(|way| self.cells[place(way)]);
            if below.iter().any(|b| b.flags & LOOSE != 0) {
                return None;
            }
            let [left, middle, right] = below.map(Cell::number);
            let marked = scramble((at as u64) << 32 | self.age.number as u64) % MARKS == 0;
            let number = if self.age.rule == Rule::Blank { marked as u8 } else { self.age.rule.apply(left, middle, right) };
            let shade = self.cells[at].shade;
            self.cells[at] = Cell { value: number + 1, dye: self.age.dye, shade, flags: 0, born: self.time };
        } else {
            self.cells[at].flags = 0;
        }
        None
    }

    /// A grain sank inside the heap. The one of the three above that gives way first takes its
    /// place, and one of the three above that takes the next, so a gap rises fast through the heap.
    fn fill_the_gap(&mut self, mut gap: usize, down: isize, right: isize) {
        // Not always equally far, or the gaps would gather in lines.
        for _ in 0..GAP_RISES / 2 + self.dice.below(GAP_RISES) {
            let roll = self.dice.roll();
            let way = if roll % STRAIGHT != 0 { 0 } else if roll >> 63 == 0 { right } else { -right };
            let above = [way, 0].map(|way| (gap as isize - down + way) as usize);
            let Some(from) = above.into_iter().find(|at| self.cells[*at].is_grain()) else { return };
            if !self.cells[gap].is_empty() {
                return;
            }
            let to = self.shift(from, gap, down);
            self.cells[to].flags |= AWAKE;
            self.next.push(to as u32);
            gap = from;
        }
    }

    /// Moves a grain to an empty cell next to it, and says where that is. It stays awake.
    fn shift(&mut self, from: usize, to: usize, down: isize) -> usize {
        let mut grain = self.take(from);
        self.lying += 1;
        // In the open means nothing close above it; a mere gap in the heap doesn't count.
        if (1..=OPEN).all(|n| self.cells[(from as isize - n * down) as usize].is_empty()) {
            grain.flags |= LOOSE;
        }
        self.cells[to] = grain;
        to
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Counts the grains one by one, and checks each cell and each grain in the air.
    fn check(world: &World) {
        let mut lying = 0;
        for y in 0..world.height as i32 {
            for x in 0..world.width as i32 {
                let at = world.index(x, y);
                let cell = world.cells[at];
                assert_ne!(cell.value, WALL, "a wall inside the world at {x}, {y}");
                if !cell.is_grain() {
                    continue;
                }
                lying += 1;
                assert!(cell.number() < VALUES as u8 && (cell.dye as usize) < DYES);
                if cell.flags & AWAKE == 0 {
                    let (down, right) = world.ways();
                    let below = at as isize + down;
                    let held = [below - right, below, below + right].iter().all(|b| !world.cells[*b as usize].is_empty());
                    assert!(held, "a grain hangs asleep in the air at {x}, {y}");
                }
            }
        }
        assert_eq!(lying, world.lying);
        assert_eq!(world.cells.iter().filter(|cell| cell.is_grain()).count(), lying, "a grain is in the wall");
        let inside = |m: &Mote| m.x >= 0.0 && m.y >= 0.0 && m.x < world.width as f32 && m.y < world.height as f32;
        assert!(world.motes.iter().all(inside));
    }

    #[test]
    fn the_rules_are_the_known_ones() {
        assert_eq!(Rule::Sides(5).apply(4, 1, 3), 2);
        assert_eq!(Rule::All(3).apply(2, 2, 1), 2);
        // Rule 110: 111 and 100 and 000 give nothing, the others give one.
        let bits: Vec<u8> = (0..8).rev().map(|n| Rule::Wolfram(110).apply(n >> 2 & 1, n >> 1 & 1, n & 1)).collect();
        assert_eq!(bits, [0, 1, 1, 0, 1, 1, 1, 0]);
        // Wolfram's rule 90 is the sum of the sides.
        assert!((0..8).all(|n| Rule::Wolfram(90).apply(n >> 2, n >> 1 & 1, n & 1) == Rule::Sides(2).apply(n >> 2, 0, n & 1)));
        // A number left by an age with more of them is counted around the clock.
        assert_eq!(Rule::Sides(2).apply(4, 0, 3), 1);
    }

    #[test]
    fn no_grain_is_lost_or_made_whatever_is_done_to_it() {
        for seed in 0..4 {
            let mut dice = Dice(seed);
            let mut world = World::new(90, 60, seed);
            let all = world.grains();
            for step in 0..20_000 {
                world.step();
                let (x, y) = (dice.part() * 100.0 - 5.0, dice.part() * 70.0 - 5.0);
                match dice.below(400) {
                    0 => world.turn(Down::ALL[dice.below(4) as usize]),
                    1 => world.next_age(),
                    2 => world = world.resized(8 + dice.below(120) as usize, 8 + dice.below(80) as usize),
                    3..60 => world.dig(x, y, 9.0),
                    60..120 => world.sprinkle(x, y, 9.0),
                    _ => {}
                }
                assert_eq!(world.grains(), all, "seed {seed}, step {step}");
                if step % 50 == 0 {
                    check(&world);
                }
            }
        }
    }

    #[test]
    fn a_long_run_by_itself_turns_and_drains_and_keeps_its_sand() {
        let mut world = World::new(160, 90, 7);
        let all = world.grains();
        let (mut downs, mut dyes) = (Vec::new(), std::collections::HashSet::new());
        for step in 0..300 * STEPS_A_SECOND {
            world.step();
            dyes.insert(world.age.dye);
            if downs.last() != Some(&world.down) {
                downs.push(world.down);
            }
            if step % 1000 == 0 {
                check(&world);
            }
        }
        assert_eq!(world.grains(), all);
        assert!(downs.len() > 2, "{downs:?}");
        assert_eq!(dyes.len(), DYES);
        assert!(world.hopper > 0 && world.lying > all / 2);
    }

    #[test]
    fn the_same_seed_gives_the_same_sand() {
        let run = |seed| {
            let mut world = World::new(200, 120, seed);
            (0..3000).for_each(|_| world.step());
            world.turn(Down::North);
            (0..1500).for_each(|_| world.step());
            world
        };
        let (a, b, c) = (run(5), run(5), run(6));
        assert!(a.cells == b.cells && a.motes == b.motes);
        assert!(a.cells != c.cells);
    }

    /// A heap poured in one age, with nothing to disturb it.
    fn heap(rule: Rule, seed: u64) -> World {
        let mut world = World::new(300, 200, seed);
        world.hopper = 15_000;
        world.age = Age { rule, dye: 0, number: 0, left: u32::MAX };
        // Stop pouring well before the hopper is low enough for a drain to open.
        while world.hopper > world.width * 14 {
            world.step();
        }
        assert!(world.drains.is_empty());
        world.hopper = 0;
        while !world.motes.is_empty() || !world.next.is_empty() {
            world.fly();
            world.settle();
        }
        world
    }

    #[test]
    fn a_heap_is_a_calculation() {
        for rule in RULES {
            let world = heap(rule, 3);
            let (down, right) = world.ways();
            let mut counted = 0;
            for (at, cell) in world.cells.iter().enumerate().filter(|(_, cell)| cell.is_grain()) {
                let [left, middle, right] = [down - right, down, down + right].map(|way| world.cells[(at as isize + way) as usize].number());
                assert_eq!(cell.number(), rule.apply(left, middle, right), "{rule:?}");
                counted += cell.number() as usize;
            }
            assert!(counted > 100, "{rule:?} drew nothing");
        }
    }

    #[test]
    fn the_order_in_which_grains_arrive_changes_nothing() {
        for rule in [Rule::Sides(2), Rule::All(3), Rule::Wolfram(30), Rule::Blank] {
            let (a, b) = (heap(rule, 11), heap(rule, 12));
            assert!(a.cells != b.cells, "the two heaps are the same grain for grain");
            // Wherever both heaps have a grain, it holds the same number.
            let both = a.cells.iter().zip(&b.cells).filter(|(a, b)| a.is_grain() && b.is_grain());
            assert!(both.clone().count() > 8000);
            assert!(both.clone().all(|(a, b)| a.number() == b.number()), "{rule:?}");
        }
    }

    #[test]
    fn a_turn_leaves_what_is_held_and_drops_the_rest() {
        let mut world = heap(Rule::Sides(2), 1);
        let before = world.cells.clone();
        world.hopper = 0;
        world.turn(Down::North);
        (0..400).for_each(|_| { world.fly(); world.settle(); });
        check(&world);
        let left = world.cells.iter().zip(&before).filter(|(now, then)| now.is_grain() && then.is_grain()).count();
        assert_eq!(left, 0, "upside down, nothing holds a heap to its old floor");
        assert!(world.lying > 0);
    }
}
