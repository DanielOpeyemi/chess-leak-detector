//! The checks find what was planted, stay quiet when nothing was, and don't
//! mistake strong opponents for bad habits.
use chess_leaks_core::demo::{self, Rng};
use chess_leaks_core::model::{Game, Outcome, Side};
use chess_leaks_core::report::{Meta, Report};
use chess_leaks_core::analyze;

const HABITS: [&str; 5] = ["tilt", "fatigue", "late-night", "lower-rated", "color"];

fn report(games: &[Game]) -> Report {
    analyze::build(games, Meta::default(), &demo::local).expect("games to analyze")
}
fn ids(r: &Report) -> Vec<&str> {
    r.leaks.iter().map(|l| l.id.as_str()).collect()
}

#[test]
fn finds_what_was_planted() {
    let r = report(&demo::generate(demo::SEED, 182, true));
    for id in ["clock", "thrown-wins", "tilt", "late-night", "stalemate", "opening-black-french-defense"] {
        assert!(ids(&r).contains(&id), "{id} missing from {:?}", ids(&r));
    }
    assert!(r.leaks.windows(2).all(|w| (w[0].severity, -w[0].points_lost) <= (w[1].severity, -w[1].points_lost)));
}

#[test]
fn rarely_cries_wolf() {
    let alarms = (1..=400).filter(|&seed| ids(&report(&demo::generate(seed, 182, false))).iter().any(|i| HABITS.contains(i))).count();
    assert!(alarms <= 32, "{alarms} of 400 clean players got a false habit alarm"); // the 1% bar aims at about 20
}

/// Sixty sittings of twelve games shaped like a tournament day: easy pairings
/// first, equals from game 7 on. `late` moves the late results by that much.
fn tournaments(late: f64) -> Vec<Game> {
    let mut rng = Rng(11);
    let template = demo::generate(1, 30, false).remove(0);
    (0..720).map(|i| {
        let (day, k) = (i / 12, i % 12);
        let gap = if k < 3 { -400 } else if k < 6 { -200 } else { 0 };
        let p = 1.0 / (1.0 + 10f64.powf(gap as f64 / 400.0)) + if k >= 6 { late } else { 0.0 };
        let u = rng.next();
        Game {
            outcome: if u < p - 0.03 { Outcome::Win } else if u < p + 0.03 { Outcome::Draw } else { Outcome::Loss },
            color: if i % 2 == 0 { Side::White } else { Side::Black }, termination: "resignation".into(), time_class: "blitz".into(),
            end_ms: 1_790_000_000_000 + day * 86_400_000 + k * 480_000, player_rating: Some(2000), opp_rating: Some(2000 + gap),
            opening: "Italian Game".into(), time_trouble: Some(false), delivered_stalemate: false, reached_winning: false, ..template.clone()
        }
    }).collect()
}

#[test]
fn stronger_late_opponents_are_not_fatigue_but_real_fatigue_is() {
    let plain = report(&tournaments(0.0));
    let rows = &plain.charts.session_position;
    assert!(rows[0].rate.score_pct > rows[2].rate.score_pct.map(|s| s + 20.0)); // the scores do drop a lot
    assert!(!ids(&plain).contains(&"fatigue"));
    assert!(ids(&report(&tournaments(-0.16))).contains(&"fatigue"));
}
