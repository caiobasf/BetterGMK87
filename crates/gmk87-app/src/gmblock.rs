//! GMblocK: falling blocks in a 10 × 16 field of 8-pixel cells, aligned to the video's 4×4
//! blocks (each block then has at most two colors: the cell and its shade, or black and an
//! outline). Pieces of four squares fall; full rows vanish; the pace rises every 10 rows.
//!
//! Screen layout (240 × 132): score, level and rows on the left; the field in the middle
//! (x 80..160, y 4..132); next piece and record on the right.

use std::time::{Duration, Instant};

use gmk87_proto::lighting::Rgb;

use crate::i18n::{current, Language};
use crate::minigame::{color, rgb, Button, Canvas, Game, Glow, Phase, Repeat, Rng};

pub const COLS: usize = 10;
pub const ROWS: usize = 16;
/// Rows above the field, where pieces appear.
const HIDDEN: usize = 2;
const TOTAL: usize = ROWS + HIDDEN;
const CELL: i32 = 8;
const FIELD_X: i32 = 80;
const FIELD_Y: i32 = 4;
const FIELD_W: i32 = COLS as i32 * CELL;
const LEFT_X: i32 = 4;
const RIGHT_X: i32 = 168;
const RIGHT_W: i32 = 64;

/// Time on the ground before the piece locks, and how many moves may extend it.
const LOCK: Duration = Duration::from_millis(450);
const LOCK_MOVES: u8 = 15;
/// Full rows flash for this long before vanishing.
const CLEAR: Duration = Duration::from_millis(180);
/// The keyboard lights flash for this long after rows vanish.
const FLASH: Duration = Duration::from_millis(300);

const SIDEWAYS: Repeat = Repeat {
    delay: Duration::from_millis(170),
    every: Duration::from_millis(50),
};
const FALL: Repeat = Repeat {
    delay: Duration::from_millis(40),
    every: Duration::from_millis(40),
};

/// The seven pieces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    I,
    O,
    T,
    S,
    Z,
    J,
    L,
}

const KINDS: [Kind; 7] = [
    Kind::I,
    Kind::O,
    Kind::T,
    Kind::S,
    Kind::Z,
    Kind::J,
    Kind::L,
];

impl Kind {
    /// Squares in the starting position, inside a box of `size()` (x right, y down).
    fn cells(self) -> [(i32, i32); 4] {
        match self {
            Kind::I => [(0, 1), (1, 1), (2, 1), (3, 1)],
            Kind::O => [(0, 0), (1, 0), (0, 1), (1, 1)],
            Kind::T => [(1, 0), (0, 1), (1, 1), (2, 1)],
            Kind::S => [(1, 0), (2, 0), (0, 1), (1, 1)],
            Kind::Z => [(0, 0), (1, 0), (1, 1), (2, 1)],
            Kind::J => [(0, 0), (0, 1), (1, 1), (2, 1)],
            Kind::L => [(2, 0), (0, 1), (1, 1), (2, 1)],
        }
    }

    fn size(self) -> i32 {
        match self {
            Kind::I => 4,
            Kind::O => 2,
            _ => 3,
        }
    }

    fn color(self) -> u8 {
        color::BRIGHT + KINDS.iter().position(|k| *k == self).unwrap_or(0) as u8
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Piece {
    kind: Kind,
    /// Quarter turns clockwise.
    turn: u8,
    x: i32,
    y: i32,
}

impl Piece {
    fn cells(self) -> [(i32, i32); 4] {
        let n = self.kind.size();
        self.kind.cells().map(|(mut x, mut y)| {
            for _ in 0..self.turn % 4 {
                (x, y) = (n - 1 - y, x);
            }
            (self.x + x, self.y + y)
        })
    }

    fn moved(self, dx: i32, dy: i32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            ..self
        }
    }
}

/// Text on the keyboard screen: English, or Portuguese when the app is in Portuguese (the screen
/// font only has Latin letters, so the other languages use English). The Portuguese words are
/// translation data and carry no accents, because the screen font has none.
fn say(en: &'static str, pt: &'static str) -> &'static str {
    if current() == Language::Pt {
        pt
    } else {
        en
    }
}

pub struct Gmblock {
    /// Each cell's color (0: empty); row 0 is the top hidden row.
    board: [[u8; COLS]; TOTAL],
    piece: Option<Piece>,
    next: Kind,
    bag: Vec<Kind>,
    rng: Rng,
    phase: Phase,
    score: u32,
    lines: u32,
    level: u32,
    /// Next gravity step.
    fall_at: Instant,
    /// When the piece on the ground locks, and how many moves extended it.
    lock_at: Option<Instant>,
    lock_moves: u8,
    /// Rows flashing, until when.
    clearing: Option<(Vec<usize>, Instant)>,
    flash_until: Option<Instant>,
}

impl Gmblock {
    pub fn new(rng: Rng) -> Self {
        let mut g = Self {
            board: [[0; COLS]; TOTAL],
            piece: None,
            next: Kind::T,
            bag: Vec::new(),
            rng,
            phase: Phase::Ready,
            score: 0,
            lines: 0,
            level: 1,
            fall_at: Instant::now(),
            lock_at: None,
            lock_moves: 0,
            clearing: None,
            flash_until: None,
        };
        g.next = g.draw_kind();
        g
    }

    pub fn lines(&self) -> u32 {
        self.lines
    }

    pub fn level(&self) -> u32 {
        self.level
    }

    /// Each of the seven pieces once, in random order, then again.
    fn draw_kind(&mut self) -> Kind {
        if self.bag.is_empty() {
            self.bag = KINDS.to_vec();
            for i in (1..self.bag.len()).rev() {
                let j = self.rng.below(i + 1);
                self.bag.swap(i, j);
            }
        }
        self.bag.pop().unwrap_or(Kind::T)
    }

    fn gravity(&self) -> Duration {
        let ms = 800.0 * 0.82f32.powi(self.level as i32 - 1);
        Duration::from_millis(ms.max(50.0) as u64)
    }

    fn start(&mut self, now: Instant) {
        let rng = self.rng.clone();
        *self = Self::new(rng);
        self.phase = Phase::Playing;
        self.spawn(now);
    }

    fn fits(&self, p: Piece) -> bool {
        p.cells().iter().all(|&(x, y)| {
            (0..COLS as i32).contains(&x)
                && (0..TOTAL as i32).contains(&y)
                && self.board[y as usize][x as usize] == 0
        })
    }

    fn spawn(&mut self, now: Instant) {
        let kind = self.next;
        self.next = self.draw_kind();
        let piece = Piece {
            kind,
            turn: 0,
            x: (COLS as i32 - kind.size()) / 2,
            y: 1,
        };
        self.lock_at = None;
        self.lock_moves = 0;
        self.fall_at = now + self.gravity();
        if self.fits(piece) {
            self.piece = Some(piece);
        } else {
            self.piece = None;
            self.phase = Phase::Over;
        }
    }

    fn on_ground(&self, p: Piece) -> bool {
        !self.fits(p.moved(0, 1))
    }

    /// A move succeeded: on the ground, it buys more time before locking.
    fn moved_to(&mut self, p: Piece, now: Instant) {
        self.piece = Some(p);
        if self.on_ground(p) {
            if self.lock_moves < LOCK_MOVES {
                self.lock_moves += 1;
                self.lock_at = Some(now + LOCK);
            }
        } else {
            self.lock_at = None;
        }
    }

    fn shift(&mut self, dx: i32, now: Instant) {
        if let Some(p) = self.piece.map(|p| p.moved(dx, 0)).filter(|p| self.fits(*p)) {
            self.moved_to(p, now);
        }
    }

    fn rotate(&mut self, turns: u8, now: Instant) {
        let Some(p) = self.piece else { return };
        let turned = Piece {
            turn: (p.turn + turns) % 4,
            ..p
        };
        // Tries in place, then a step to the sides, then up (against the floor).
        const KICKS: [(i32, i32); 6] = [(0, 0), (-1, 0), (1, 0), (0, -1), (-2, 0), (2, 0)];
        if let Some(q) = KICKS
            .iter()
            .map(|&(dx, dy)| turned.moved(dx, dy))
            .find(|q| self.fits(*q))
        {
            self.moved_to(q, now);
        }
    }

    fn soft_drop(&mut self, now: Instant) {
        if let Some(p) = self.piece.map(|p| p.moved(0, 1)).filter(|p| self.fits(*p)) {
            self.score += 1;
            self.moved_to(p, now);
            self.fall_at = now + self.gravity();
        }
    }

    fn ghost(&self, p: Piece) -> Piece {
        let mut g = p;
        while self.fits(g.moved(0, 1)) {
            g = g.moved(0, 1);
        }
        g
    }

    fn hard_drop(&mut self, now: Instant) {
        let Some(p) = self.piece else { return };
        let g = self.ghost(p);
        self.score += 2 * (g.y - p.y) as u32;
        self.piece = Some(g);
        self.lock(now);
    }

    fn lock(&mut self, now: Instant) {
        let Some(p) = self.piece.take() else { return };
        for (x, y) in p.cells() {
            self.board[y as usize][x as usize] = p.kind.color();
        }
        self.lock_at = None;
        if p.cells().iter().all(|&(_, y)| (y as usize) < HIDDEN) {
            self.phase = Phase::Over;
            return;
        }
        let full: Vec<usize> = (0..TOTAL)
            .filter(|&r| self.board[r].iter().all(|&c| c != 0))
            .collect();
        if full.is_empty() {
            return self.spawn(now);
        }
        let n = full.len();
        self.score += [0, 100, 300, 500, 800][n.min(4)] * self.level;
        self.lines += n as u32;
        self.level = (1 + self.lines / 10).min(20);
        self.clearing = Some((full, now + CLEAR));
        self.flash_until = Some(now + FLASH);
    }

    fn finish_clear(&mut self, now: Instant) {
        let Some((rows, _)) = self.clearing.take() else {
            return;
        };
        let kept: Vec<[u8; COLS]> = (0..TOTAL)
            .filter(|r| !rows.contains(r))
            .map(|r| self.board[r])
            .collect();
        self.board = [[0; COLS]; TOTAL];
        let start = TOTAL - kept.len();
        self.board[start..].copy_from_slice(&kept);
        self.spawn(now);
    }

    fn cell(c: &mut Canvas, x: i32, y: i32, fill: u8) {
        c.rect(x, y, CELL, CELL, fill);
        let shade = fill + color::SHADE;
        c.rect(x + CELL - 1, y, 1, CELL, shade);
        c.rect(x, y + CELL - 1, CELL, 1, shade);
    }

    fn outline(c: &mut Canvas, x: i32, y: i32) {
        let g = color::GHOST;
        c.rect(x, y, CELL, 1, g);
        c.rect(x, y + CELL - 1, CELL, 1, g);
        c.rect(x, y, 1, CELL, g);
        c.rect(x + CELL - 1, y, 1, CELL, g);
    }

    /// Screen position of a board cell (only the visible rows are drawn).
    fn at(x: i32, y: i32) -> Option<(i32, i32)> {
        let row = y - HIDDEN as i32;
        (row >= 0).then_some((FIELD_X + x * CELL, FIELD_Y + row * CELL))
    }

    /// Black band across the field with one or two lines of text.
    fn banner(c: &mut Canvas, first: &str, second: &str) {
        c.rect(FIELD_X, 52, FIELD_W, 28, color::BLACK);
        c.text_centered(FIELD_X, FIELD_W, 58, first, 1, color::WHITE);
        c.text_centered(FIELD_X, FIELD_W, 68, second, 1, color::DIM);
    }

    fn number(c: &mut Canvas, y: i32, label: &str, value: u32) {
        c.text(LEFT_X, y, label, 1, color::DIM);
        c.text(
            LEFT_X,
            y + 10,
            &value.min(999_999).to_string(),
            2,
            color::WHITE,
        );
    }
}

impl Game for Gmblock {
    fn press(&mut self, b: Button, now: Instant) {
        match (self.phase, b) {
            (Phase::Ready | Phase::Over, Button::Start | Button::Drop) => self.start(now),
            (Phase::Paused, Button::Start | Button::Pause) => {
                self.phase = Phase::Playing;
                self.fall_at = now + self.gravity();
                if self.lock_at.is_some() {
                    self.lock_at = Some(now + LOCK);
                }
                if let Some((_, until)) = &mut self.clearing {
                    *until = now + CLEAR;
                }
            }
            (Phase::Playing, Button::Pause) => self.pause(now),
            (Phase::Playing, Button::Left) => self.shift(-1, now),
            (Phase::Playing, Button::Right) => self.shift(1, now),
            (Phase::Playing, Button::Down) => self.soft_drop(now),
            (Phase::Playing, Button::Up | Button::Action) => self.rotate(1, now),
            (Phase::Playing, Button::Back) => self.rotate(3, now),
            (Phase::Playing, Button::Drop) => self.hard_drop(now),
            _ => {}
        }
    }

    fn repeat(&self, b: Button) -> Option<Repeat> {
        match b {
            Button::Left | Button::Right => Some(SIDEWAYS),
            Button::Down => Some(FALL),
            _ => None,
        }
    }

    fn update(&mut self, now: Instant) {
        if self.phase != Phase::Playing {
            return;
        }
        if self.flash_until.is_some_and(|t| now >= t) {
            self.flash_until = None;
        }
        if let Some((_, until)) = &self.clearing {
            if now >= *until {
                self.finish_clear(now);
            }
            return;
        }
        let Some(p) = self.piece else { return };
        if self.on_ground(p) {
            let lock_at = *self.lock_at.get_or_insert(now + LOCK);
            if now >= lock_at {
                self.lock(now);
            }
        } else if now >= self.fall_at {
            self.piece = Some(p.moved(0, 1));
            self.fall_at = now + self.gravity();
        }
    }

    fn draw(&self, c: &mut Canvas, best: u32) {
        c.clear();
        // Frame around the field (the bottom is the screen's edge).
        c.rect(FIELD_X - 1, FIELD_Y - 1, FIELD_W + 2, 1, color::FRAME);
        c.rect(
            FIELD_X - 1,
            FIELD_Y - 1,
            1,
            ROWS as i32 * CELL + 1,
            color::FRAME,
        );
        c.rect(
            FIELD_X + FIELD_W,
            FIELD_Y - 1,
            1,
            ROWS as i32 * CELL + 1,
            color::FRAME,
        );

        for (y, row) in self.board.iter().enumerate() {
            for (x, &fill) in row.iter().enumerate() {
                if fill == 0 {
                    continue;
                }
                if let Some((sx, sy)) = Self::at(x as i32, y as i32) {
                    Self::cell(c, sx, sy, fill);
                }
            }
        }
        if let Some((rows, _)) = &self.clearing {
            for &r in rows {
                if let Some((_, sy)) = Self::at(0, r as i32) {
                    c.rect(FIELD_X, sy, FIELD_W, CELL, color::WHITE);
                }
            }
        }
        if let Some(p) = self.piece {
            let ghost = self.ghost(p);
            for (x, y) in ghost.cells() {
                if !p.cells().contains(&(x, y)) {
                    if let Some((sx, sy)) = Self::at(x, y) {
                        Self::outline(c, sx, sy);
                    }
                }
            }
            for (x, y) in p.cells() {
                if let Some((sx, sy)) = Self::at(x, y) {
                    Self::cell(c, sx, sy, p.kind.color());
                }
            }
        }

        // Left: name and numbers.
        c.text(LEFT_X, 8, "GMBLOCK", 1, color::GOLD);
        Self::number(c, 24, say("SCORE", "PONTOS"), self.score);
        Self::number(c, 56, say("LEVEL", "NIVEL"), self.level);
        Self::number(c, 88, say("LINES", "LINHAS"), self.lines);

        // Right: next piece and record.
        c.text_centered(RIGHT_X, RIGHT_W, 8, say("NEXT", "PROXIMA"), 1, color::DIM);
        let cells = self.next.cells();
        let (min_x, max_x) = (
            cells.iter().map(|c| c.0).min().unwrap_or(0),
            cells.iter().map(|c| c.0).max().unwrap_or(0),
        );
        let min_y = cells.iter().map(|c| c.1).min().unwrap_or(0);
        let width = (max_x - min_x + 1) * CELL;
        let x0 = RIGHT_X + (RIGHT_W - width) / 2;
        for (x, y) in cells {
            Self::cell(
                c,
                x0 + (x - min_x) * CELL,
                20 + (y - min_y) * CELL,
                self.next.color(),
            );
        }
        c.text_centered(RIGHT_X, RIGHT_W, 52, say("BEST", "RECORDE"), 1, color::DIM);
        let record = best.max(self.score).min(999_999).to_string();
        c.text_centered(RIGHT_X, RIGHT_W, 62, &record, 2, color::WHITE);

        match self.phase {
            Phase::Ready => Self::banner(c, "ENTER", say("TO PLAY", "PARA JOGAR")),
            Phase::Paused => Self::banner(c, say("PAUSED", "PAUSA"), "ESC"),
            Phase::Over => {
                Self::banner(c, say("GAME OVER", "FIM DE JOGO"), "ENTER");
                if self.score > 0 && self.score >= best {
                    c.text_centered(RIGHT_X, RIGHT_W, 84, say("NEW", "NOVO"), 1, color::GOLD);
                }
            }
            Phase::Playing => {}
        }
    }

    fn phase(&self) -> Phase {
        self.phase
    }

    fn score(&self) -> u32 {
        self.score
    }

    fn pause(&mut self, _now: Instant) {
        if self.phase == Phase::Playing {
            self.phase = Phase::Paused;
        }
    }

    fn glow(&self, now: Instant) -> Glow {
        let dim = |c: Rgb| c.map(|v| v / 6);
        match self.phase {
            Phase::Over => Glow {
                base: dim(rgb(color::RED)),
                keys: rgb(color::RED),
            },
            _ if self.flash_until.is_some_and(|t| now < t) => Glow {
                base: [255, 255, 255],
                keys: [255, 255, 255],
            },
            Phase::Playing => {
                let level = color::BRIGHT + ((self.level - 1) % 7) as u8;
                let piece = self.piece.map_or(color::WHITE, |p| p.kind.color());
                Glow {
                    base: dim(rgb(level)),
                    keys: rgb(piece),
                }
            }
            Phase::Ready | Phase::Paused => Glow {
                base: [12, 12, 14],
                keys: rgb(color::GOLD),
            },
        }
    }

    fn next_update(&self) -> Option<Instant> {
        if self.phase != Phase::Playing {
            return None;
        }
        let mut next = [
            Some(self.fall_at),
            self.lock_at,
            self.clearing.as_ref().map(|c| c.1),
        ]
        .into_iter()
        .flatten()
        .min();
        if let Some(t) = self.flash_until {
            next = Some(next.map_or(t, |n| n.min(t)));
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> (Gmblock, Instant) {
        let t0 = Instant::now();
        let mut g = Gmblock::new(Rng::new(7));
        g.press(Button::Start, t0);
        (g, t0)
    }

    #[test]
    fn rotation_comes_back_after_four_turns() {
        for kind in KINDS {
            let p = Piece {
                kind,
                turn: 0,
                x: 3,
                y: 3,
            };
            let mut a = p.cells();
            let mut b = Piece { turn: 4, ..p }.cells();
            a.sort();
            b.sort();
            assert_eq!(a, b, "{kind:?}");
        }
    }

    #[test]
    fn every_piece_appears_once_per_bag() {
        let mut g = Gmblock::new(Rng::new(3));
        // The first piece already came out of the bag when the game was created.
        g.bag.clear();
        let mut seen: Vec<Kind> = (0..7).map(|_| g.draw_kind()).collect();
        seen.sort_by_key(|k| k.color());
        assert_eq!(seen, KINDS.to_vec());
    }

    #[test]
    fn hard_drop_lands_and_scores() {
        let (mut g, t0) = game();
        let p = g.piece.unwrap();
        g.press(Button::Drop, t0);
        let bottom = p.cells().iter().map(|c| c.1).max().unwrap();
        let fell = (TOTAL as i32 - 1) - bottom;
        assert_eq!(g.score, 2 * fell as u32);
        assert!(g.board[TOTAL - 1].iter().any(|&c| c != 0));
        assert!(g.piece.is_some(), "the next piece enters");
    }

    #[test]
    fn a_full_row_vanishes_after_the_flash() {
        let (mut g, t0) = game();
        g.board[TOTAL - 1] = [color::BRIGHT; COLS];
        g.board[TOTAL - 1][0] = 0;
        g.board[TOTAL - 2][5] = color::BRIGHT;
        // An upright piece of four, placed in the gap.
        g.piece = Some(Piece {
            kind: Kind::I,
            turn: 1,
            x: -2,
            y: 2,
        });
        assert!(g.fits(g.piece.unwrap()));
        g.press(Button::Drop, t0);
        assert_eq!(g.lines, 1);
        assert!(g.clearing.is_some());
        g.update(t0 + CLEAR);
        assert!(g.clearing.is_none());
        // What was above came down one row.
        assert_eq!(g.board[TOTAL - 1][5], color::BRIGHT);
        assert_eq!(g.board[TOTAL - 1][0], Kind::I.color());
        assert_eq!(g.board[TOTAL - 1].iter().filter(|&&c| c != 0).count(), 2);
    }

    #[test]
    fn gravity_and_lock() {
        let (mut g, t0) = game();
        let y = g.piece.unwrap().y;
        g.update(t0 + g.gravity());
        assert_eq!(g.piece.unwrap().y, y + 1);
        // Down to the floor, then it locks after the delay.
        let mut t = t0;
        for _ in 0..40 {
            t += g.gravity();
            g.update(t);
        }
        g.update(t + LOCK);
        assert!(g.board.iter().flatten().any(|&c| c != 0));
    }

    #[test]
    fn walls_stop_the_piece() {
        let (mut g, t0) = game();
        for _ in 0..20 {
            g.press(Button::Left, t0);
        }
        assert!(g.piece.unwrap().cells().iter().any(|c| c.0 == 0));
        assert!(g.piece.unwrap().cells().iter().all(|c| c.0 >= 0));
    }

    #[test]
    fn stacking_to_the_top_ends_the_game() {
        let (mut g, t0) = game();
        for _ in 0..200 {
            if g.phase == Phase::Over {
                break;
            }
            g.press(Button::Drop, t0);
            g.update(t0 + CLEAR);
        }
        assert_eq!(g.phase, Phase::Over);
        g.press(Button::Start, t0);
        assert_eq!(g.phase, Phase::Playing);
        assert_eq!(g.score, 0);
    }

    #[test]
    fn every_video_block_has_at_most_two_colors() {
        let (mut g, t0) = game();
        for i in 0..30 {
            g.press(if i % 3 == 0 { Button::Left } else { Button::Up }, t0);
            g.press(Button::Drop, t0);
            g.update(t0 + CLEAR);
        }
        for phase in [Phase::Playing, Phase::Paused, Phase::Over, Phase::Ready] {
            g.phase = phase;
            let mut c = Canvas::default();
            g.draw(&mut c, 12_345);
            for by in 0..crate::minigame::H / 4 {
                for bx in 0..crate::minigame::W / 4 {
                    let mut colors: Vec<u8> = (0..16)
                        .map(|i| c.get(bx * 4 + i % 4, by * 4 + i / 4))
                        .collect();
                    colors.sort();
                    colors.dedup();
                    assert!(
                        colors.len() <= 2,
                        "{phase:?}: block ({bx}, {by}) with {colors:?}"
                    );
                }
            }
        }
    }
}
