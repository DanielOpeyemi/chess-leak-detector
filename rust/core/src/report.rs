//! The finished report: plain data that the dashboard draws.

use crate::model::{Outcome, Side};
use serde::Serialize;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Rate {
    pub games: usize,
    pub win: usize,
    pub draw: usize,
    pub loss: usize,
    pub score_pct: Option<f64>,
    /// What both players' ratings predicted.
    pub expected_pct: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    pub key: String,
    pub label: String,
    #[serde(flatten)]
    pub rate: Rate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    High,
    Medium,
    Low,
}

impl Severity {
    /// The mark a chess book would put beside the move.
    pub fn glyph(self) -> &'static str {
        match self { Severity::High => "??", Severity::Medium => "?", Severity::Low => "?!" }
    }
    pub fn name(self) -> &'static str {
        match self { Severity::High => "Serious", Severity::Medium => "Clear", Severity::Low => "Worth watching" }
    }
    pub fn class(self) -> &'static str {
        match self { Severity::High => "high", Severity::Medium => "medium", Severity::Low => "low" }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    Bad,
    Good,
    Neutral,
    Neutral2,
    Muted,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Segment {
    pub label: String,
    pub value: usize,
    pub tone: Tone,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Bar {
    pub label: String,
    pub value: f64,
    pub expected: Option<f64>,
    pub tone: Tone,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Viz {
    Segments { title: String, items: Vec<Segment> },
    Compare { items: Vec<Bar> },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Evidence {
    pub url: String,
    pub date: String,
    pub opponent: String,
    pub opp_rating: Option<i64>,
    pub color: Side,
    pub outcome: Outcome,
    pub time_class: String,
    pub moves: u32,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Leak {
    pub id: String,
    pub severity: Severity,
    pub title: String,
    pub headline: String,
    pub headline_label: String,
    pub detail: String,
    pub advice: String,
    pub points_lost: f64,
    pub evidence: Vec<Evidence>,
    pub viz: Option<Viz>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Strength {
    pub id: String,
    pub title: String,
    pub headline: String,
    pub headline_label: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TimeClass {
    #[serde(flatten)]
    pub row: Row,
    pub rating_start: Option<i64>,
    pub rating_end: Option<i64>,
    pub rating_peak: Option<i64>,
    pub rating_change: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Summary {
    #[serde(flatten)]
    pub rate: Rate,
    pub time_classes: Vec<TimeClass>,
    pub avg_accuracy: Option<f64>,
    pub vs_expected_pts: Option<f64>,
    /// Day numbers since 1970, UTC.
    pub first_day: i64,
    pub last_day: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RatingSeries {
    pub key: String,
    pub label: String,
    pub games: usize,
    /// (day number, rating at the end of that day)
    pub points: Vec<(i64, i64)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mark {
    Leak,
    Strength,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OpeningRow {
    pub name: String,
    pub eco: String,
    #[serde(flatten)]
    pub rate: Rate,
    pub delta_pts: f64,
    pub mark: Option<Mark>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Ending {
    pub key: String,
    pub label: String,
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ClockRow {
    pub key: String,
    pub label: String,
    pub games: usize,
    pub line_seconds: Option<i64>,
    pub time_trouble_pct: f64,
    pub score_time_trouble: Option<f64>,
    pub score_calm: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Endings {
    pub wins: Vec<Ending>,
    pub losses: Vec<Ending>,
    pub draws: Vec<Ending>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Week {
    /// Day number of the week's first day.
    pub day: i64,
    pub games: usize,
    pub score_pct: f64,
}

/// One hour of the week on the "when you play" map.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Cell {
    pub games: u32,
    pub points: f64,
    pub expected: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Charts {
    pub rating: Vec<RatingSeries>,
    pub by_color: Vec<Row>,
    pub by_time_class: Vec<Row>,
    pub by_length: Vec<Row>,
    pub terminations: Endings,
    pub openings_white: Vec<OpeningRow>,
    pub openings_black: Vec<OpeningRow>,
    pub after_result: Vec<Row>,
    pub session_position: Vec<Row>,
    pub time_of_day: Vec<Row>,
    pub opponents: Vec<Row>,
    pub clock: Vec<ClockRow>,
    // new with the Rust version
    pub weeks: Vec<Week>,
    /// Seven days (Monday first) by 24 hours.
    pub hours: Vec<Vec<Cell>>,
    /// Material taken from the player on each square, as White and as Black.
    pub taken_white: Vec<u32>,
    pub taken_black: Vec<u32>,
    /// The newest results, oldest first.
    pub recent: Vec<Outcome>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Meta {
    pub username: String,
    pub site_label: String,
    pub profile_url: Option<String>,
    pub avatar: Option<String>,
    pub title: Option<String>,
    pub months: u32,
    pub games_analyzed: usize,
    pub skipped: Vec<(String, usize)>,
    pub demo: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Report {
    pub meta: Meta,
    pub summary: Summary,
    pub leaks: Vec<Leak>,
    pub strengths: Vec<Strength>,
    pub charts: Charts,
    pub opening_tests: usize,
    pub rating_adjusted: bool,
}
