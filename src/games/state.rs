//! Dispatch to the independent game engines.

use super::{russian, ugolki, Color, GameKind, Move, Position};

/// How the computer plays, apart from its level. Each game uses what applies to it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Style {
    /// Ugolki: block the way out of the opponent's home, so that pieces left there
    /// cannot get out by the deadline. The rules allow it while they can still move.
    pub block_home_exit: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            block_home_exit: true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FinishReason {
    HomeFilled,
    HomeDeadline,
    MoveLimit,
    Simultaneous,
    Repetition,
    Blocked,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Russian(russian::rules::Outcome),
    Win { winner: Color, reason: FinishReason },
    Draw(FinishReason),
}
impl Outcome {
    #[must_use]
    pub const fn winner(self) -> Option<Color> {
        match self {
            Self::Russian(outcome) => outcome.winner(),
            Self::Win { winner, .. } => Some(winner),
            Self::Draw(_) => None,
        }
    }
    #[must_use]
    pub const fn is_draw(self) -> bool {
        self.winner().is_none()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum NativeState {
    Russian(russian::rules::GameState),
    Ugolki(ugolki::State),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GameState {
    pub pos: Position,
    native: NativeState,
}
impl GameState {
    #[must_use]
    pub fn new(pos: Position) -> Self {
        let native = match pos.game {
            GameKind::RussianDraughts => NativeState::Russian(russian::rules::GameState::new(pos.draughts())),
            GameKind::Ugolki => NativeState::Ugolki(ugolki::State::new(pos)),
        };
        Self { pos, native }
    }
    #[must_use]
    pub fn legal_moves(self) -> Vec<Move> {
        match self.native {
            NativeState::Russian(state) => russian::moves::legal_moves(&state.pos)
                .into_iter()
                .map(Move::from_russian)
                .collect(),
            NativeState::Ugolki(state) => state.legal_moves(),
        }
    }
    /// Applies a move returned by this state's engine.
    ///
    /// # Panics
    /// Panics if a Russian draughts state receives a move from another engine.
    #[must_use]
    pub fn after(self, mv: &Move) -> Self {
        match self.native {
            NativeState::Russian(state) => {
                let next = state.play(&mv.russian.expect("draughts move"));
                Self {
                    pos: Position::from_russian(next.pos),
                    native: NativeState::Russian(next),
                }
            }
            NativeState::Ugolki(state) => {
                let next = state.after(mv);
                Self {
                    pos: next.pos,
                    native: NativeState::Ugolki(next),
                }
            }
        }
    }
    #[must_use]
    pub fn outcome(self, occurrences: u32) -> Option<Outcome> {
        match self.native {
            NativeState::Russian(state) => state.outcome(occurrences).map(Outcome::Russian),
            NativeState::Ugolki(state) => state.outcome(occurrences),
        }
    }
    pub(crate) const fn russian_counters(self) -> Option<russian::rules::DrawCounters> {
        match self.native {
            NativeState::Russian(state) => Some(state.counters),
            NativeState::Ugolki(_) => None,
        }
    }
    pub(crate) const fn ugolki_ply(self) -> Option<u16> {
        match self.native {
            NativeState::Russian(_) => None,
            NativeState::Ugolki(state) => Some(state.ply),
        }
    }
    pub(crate) fn from_russian_parts(pos: Position, counters: russian::rules::DrawCounters) -> Self {
        let native = russian::rules::GameState {
            pos: pos.draughts(),
            counters,
        };
        Self {
            pos,
            native: NativeState::Russian(native),
        }
    }
    pub(crate) const fn from_ugolki_parts(pos: Position, ply: u16) -> Self {
        Self {
            pos,
            native: NativeState::Ugolki(ugolki::State { pos, ply }),
        }
    }
}

#[must_use]
pub fn legal_moves(pos: &Position) -> Vec<Move> {
    GameState::new(*pos).legal_moves()
}

pub fn choose_move(
    state: GameState,
    history: &[Position],
    level: u8,
    style: Style,
    seed: u64,
    stop: &std::sync::atomic::AtomicBool,
) -> Option<Move> {
    match state.native {
        NativeState::Russian(native) => {
            let history: Vec<_> = history.iter().copied().map(Position::draughts).collect();
            russian::ai::choose_move(&native, &history, level, seed, stop)
                .map(|choice| Move::from_russian(choice.mv))
        }
        NativeState::Ugolki(native) => {
            let settings = ugolki::ai::level_settings(level);
            ugolki::ai::choose_move_with(native, history, settings, style, seed, stop)
        }
    }
}
