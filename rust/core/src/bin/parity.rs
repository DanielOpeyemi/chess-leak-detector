//! Command-line side door to the analysis, used by scripts/parity.py to
//! compare it with the Python version, and to measure false alarms.
//!
//!     parity report < input.json     one JSON case per line in, one report per line out
//!     parity clean 600               how often clean simulated players get a false alarm
//!     parity planted 40              how often each planted weakness is found
//!     parity demo                    the demo report as JSON

use chess_leaks_core::{analyze, demo, model::Game, parse, report::{Meta, Report}};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::collections::BTreeMap;
use std::io::BufRead;

#[derive(Deserialize)]
struct Case<'a> {
    site: Option<String>,
    #[serde(default)]
    username: String,
    #[serde(borrow, default)]
    raw: Vec<&'a RawValue>,
    #[serde(default)]
    games: Vec<Game>,
}

fn players(n: u64, planted: bool) -> impl Iterator<Item = Report> {
    (1..=n).filter_map(move |seed| analyze::build(&demo::generate(seed, 182, planted), demo::meta(), &demo::local))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let n = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(600);
    let habits = ["tilt", "fatigue", "late-night", "lower-rated", "color"];
    match args.get(1).map(String::as_str) {
        Some("report") => for line in std::io::stdin().lock().lines() {
            let line = line.expect("readable input");
            let case: Case = serde_json::from_str(&line).expect("a case per line");
            let mut skipped: BTreeMap<&str, usize> = BTreeMap::new();
            let mut games = case.games;
            for raw in &case.raw {
                let parsed = if case.site.as_deref() == Some("lichess") { parse::from_lichess(raw, &case.username) } else { parse::from_chesscom(raw, &case.username) };
                match parsed {
                    Ok(g) => games.push(g),
                    Err(s) => *skipped.entry(s.0).or_default() += 1,
                }
            }
            let report = analyze::build(&games, Meta::default(), &demo::local);
            println!("{}", serde_json::json!({ "skipped": skipped, "games": if case.raw.is_empty() { vec![] } else { games }, "report": report }));
        },
        Some("clean") => {
            let mut seen: BTreeMap<String, usize> = BTreeMap::new();
            let (mut habit, mut opening) = (0, 0);
            for r in players(n, false) {
                let ids: Vec<&str> = r.leaks.iter().map(|l| l.id.as_str()).collect();
                habit += usize::from(ids.iter().any(|i| habits.contains(i)));
                opening += usize::from(ids.iter().any(|i| i.starts_with("opening-")));
                for id in ids { *seen.entry(id.split("-white").next().unwrap_or(id).split("-black").next().unwrap_or(id).into()).or_default() += 1; }
            }
            println!("{n} players with nothing planted: {:.1}% get a false habit alarm, {:.1}% a false opening leak {seen:?}",
                100.0 * habit as f64 / n as f64, 100.0 * opening as f64 / n as f64);
        }
        Some("planted") => {
            let mut seen: BTreeMap<String, usize> = BTreeMap::new();
            for r in players(n, true) { for l in r.leaks { *seen.entry(l.id).or_default() += 1; } }
            println!("{n} players with weaknesses planted: {seen:?}");
        }
        Some("demo") => println!("{}", serde_json::to_string_pretty(&analyze::build(&demo::generate(demo::SEED, 182, true), demo::meta(), &demo::local)).unwrap_or_default()),
        _ => eprintln!("usage: parity report|clean N|planted N|demo"),
    }
}
