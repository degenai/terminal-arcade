//! The rules of the game. Nothing here touches the terminal or the clock,
//! so this file should port to Rattle nearly as it is.

use std::collections::VecDeque;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

impl Dir {
    fn delta(self) -> (i16, i16) {
        match self {
            Dir::Up => (0, -1),
            Dir::Down => (0, 1),
            Dir::Left => (-1, 0),
            Dir::Right => (1, 0),
        }
    }

    fn opposite(self) -> Dir {
        match self {
            Dir::Up => Dir::Down,
            Dir::Down => Dir::Up,
            Dir::Left => Dir::Right,
            Dir::Right => Dir::Left,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Playing,
    Dead,
    Won,
}

pub struct Game {
    pub width: i16,
    pub height: i16,
    /// The head is at the front.
    pub snake: VecDeque<(i16, i16)>,
    pub food: (i16, i16),
    pub score: u32,
    pub state: State,
    dir: Dir,
    /// Turns that were asked for but not yet taken, at most two.
    pending: VecDeque<Dir>,
    rng: u64,
}

impl Game {
    pub fn new(width: i16, height: i16, seed: u64) -> Game {
        let (x, y) = (width / 2, height / 2);
        let mut game = Game {
            width,
            height,
            snake: VecDeque::from([(x, y), (x - 1, y), (x - 2, y)]),
            food: (0, 0),
            score: 0,
            state: State::Playing,
            dir: Dir::Right,
            pending: VecDeque::new(),
            rng: seed | 1,
        };
        game.place_food();
        game
    }

    pub fn seed(&self) -> u64 {
        self.rng
    }

    /// Queues a turn. A turn back onto the snake's own neck is ignored.
    pub fn turn(&mut self, dir: Dir) {
        let last = self.pending.back().copied().unwrap_or(self.dir);
        if dir != last && dir != last.opposite() && self.pending.len() < 2 {
            self.pending.push_back(dir);
        }
    }

    /// Moves the snake one cell.
    pub fn step(&mut self) {
        if self.state != State::Playing {
            return;
        }
        if let Some(dir) = self.pending.pop_front() {
            self.dir = dir;
        }
        let (dx, dy) = self.dir.delta();
        let (hx, hy) = self.snake[0];
        let head = (hx + dx, hy + dy);
        if head.0 < 0 || head.0 >= self.width || head.1 < 0 || head.1 >= self.height {
            self.state = State::Dead;
            return;
        }
        let grows = head == self.food;
        // The tail moves out of the way, unless the snake grows this step.
        let solid = if grows { self.snake.len() } else { self.snake.len() - 1 };
        if self.snake.iter().take(solid).any(|&cell| cell == head) {
            self.state = State::Dead;
            return;
        }
        self.snake.push_front(head);
        if grows {
            self.score += 1;
            self.place_food();
        } else {
            self.snake.pop_back();
        }
    }

    fn random(&mut self) -> u64 {
        // xorshift64*
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn place_food(&mut self) {
        let cells = self.width as usize * self.height as usize;
        let free = cells - self.snake.len();
        if free == 0 {
            self.state = State::Won;
            return;
        }
        let mut skip = (self.random() % free as u64) as usize;
        for y in 0..self.height {
            for x in 0..self.width {
                if self.snake.contains(&(x, y)) {
                    continue;
                }
                if skip == 0 {
                    self.food = (x, y);
                    return;
                }
                skip -= 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_right_by_default() {
        let mut game = Game::new(10, 10, 1);
        game.food = (0, 0);
        game.step();
        assert_eq!(game.snake[0], (6, 5));
        assert_eq!(game.snake.len(), 3);
    }

    #[test]
    fn eating_grows_and_scores() {
        let mut game = Game::new(10, 10, 1);
        game.food = (6, 5);
        game.step();
        assert_eq!(game.snake.len(), 4);
        assert_eq!(game.score, 1);
        assert!(!game.snake.contains(&game.food));
    }

    #[test]
    fn walls_kill() {
        let mut game = Game::new(10, 10, 1);
        game.food = (0, 0);
        for _ in 0..5 {
            game.step();
        }
        assert_eq!(game.state, State::Dead);
    }

    #[test]
    fn cannot_reverse_even_with_two_quick_turns() {
        let mut game = Game::new(10, 10, 1);
        game.food = (0, 0);
        game.turn(Dir::Left); // ignored: straight back
        game.turn(Dir::Up);
        game.turn(Dir::Left); // fine after the turn up
        game.turn(Dir::Down); // ignored: the queue is full
        game.step();
        assert_eq!(game.snake[0], (5, 4));
        game.step();
        assert_eq!(game.snake[0], (4, 4));
        assert_eq!(game.state, State::Playing);
    }

    #[test]
    fn biting_the_body_kills() {
        let mut game = Game::new(10, 10, 1);
        game.snake = VecDeque::from([(5, 5), (4, 5), (3, 5), (2, 5), (1, 5)]);
        game.food = (0, 0);
        for dir in [Dir::Down, Dir::Left, Dir::Up] {
            game.turn(dir);
            game.step();
        }
        assert_eq!(game.state, State::Dead);
    }

    #[test]
    fn may_follow_its_own_tail() {
        let mut game = Game::new(10, 10, 1);
        game.snake = VecDeque::from([(5, 5), (4, 5), (4, 6), (5, 6)]);
        game.food = (0, 0);
        game.turn(Dir::Down);
        game.step();
        assert_eq!(game.state, State::Playing);
    }

    #[test]
    fn filling_the_board_wins() {
        let mut game = Game::new(4, 1, 1);
        assert_eq!(game.food, (3, 0));
        game.step();
        assert_eq!(game.state, State::Won);
    }
}
