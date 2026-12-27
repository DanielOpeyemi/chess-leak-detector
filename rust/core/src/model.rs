//! The one data model everything else works on: a game seen from the
//! analyzed player's side.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    White,
    Black,
}

impl Side {
    pub const BOTH: [Side; 2] = [Side::White, Side::Black];
    pub fn title(self) -> &'static str {
        match self { Side::White => "White", Side::Black => "Black" }
    }
    pub fn lower(self) -> &'static str {
        match self { Side::White => "white", Side::Black => "black" }
    }
    pub fn other(self) -> Side {
        match self { Side::White => Side::Black, Side::Black => Side::White }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Win,
    Draw,
    Loss,
}

impl Outcome {
    pub fn score(self) -> f64 {
        match self { Outcome::Win => 1.0, Outcome::Draw => 0.5, Outcome::Loss => 0.0 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Game {
    pub url: String,
    pub color: Side,
    pub outcome: Outcome,
    /// checkmate, resignation, timeout, abandonment, stalemate, repetition,
    /// agreement, insufficient, 50move, timeout_vs_insufficient, draw, other
    pub termination: String,
    /// bullet, blitz, rapid, classical or daily
    pub time_class: String,
    pub base_seconds: Option<i64>,
    /// Milliseconds since 1970, UTC.
    pub end_ms: i64,
    pub player_rating: Option<i64>,
    pub opp_rating: Option<i64>,
    pub opp_name: String,
    pub eco: String,
    pub opening: String,
    pub plies: u32,
    pub accuracy: Option<f64>,
    pub min_clock: Option<f64>,
    pub time_trouble: Option<bool>,
    /// Biggest material edge held for two full moves.
    pub max_adv: i32,
    pub reached_winning: bool,
    /// Material balance at the end, from the player's side.
    pub final_material: Option<i32>,
    pub delivered_stalemate: bool,
    /// (square 0-63, piece value) of every piece the opponent took.
    #[serde(default)]
    pub taken: Vec<(u8, u8)>,
}

impl Game {
    pub fn score(&self) -> f64 {
        self.outcome.score()
    }
    pub fn moves(&self) -> u32 {
        self.plies.div_ceil(2)
    }
    /// Opponent's rating minus the player's.
    pub fn gap(&self) -> Option<i64> {
        Some(self.opp_rating? - self.player_rating?)
    }
    /// The score the Elo formula predicts against this opponent.
    pub fn expected(&self) -> Option<f64> {
        self.gap().map(|gap| 1.0 / (1.0 + 10f64.powf(gap as f64 / 400.0)))
    }
}
