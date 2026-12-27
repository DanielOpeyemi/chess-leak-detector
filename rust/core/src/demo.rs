//! A simulated player with known weaknesses, for the demo report and for
//! checking the checks: with `planted` off, every finding is a false alarm.

use crate::dates::{days_from, DAY_MS};
use crate::model::{Game, Outcome, Side};
use crate::parse::time_trouble_line;
use crate::report::Meta;

/// A small, fast, repeatable random number generator (SplitMix64).
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn chance(&mut self, p: f64) -> bool {
        self.next() < p
    }
    fn int(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next() * f64::from(hi - lo + 1)) as i32
    }
    fn gauss(&mut self, sd: f64) -> f64 {
        (-2.0 * (1.0 - self.next()).ln()).sqrt() * (std::f64::consts::TAU * self.next()).cos() * sd
    }
    fn pick<'a, T>(&mut self, items: &'a [T], weight: impl Fn(&T) -> f64) -> &'a T {
        let mut r = self.next() * items.iter().map(&weight).sum::<f64>();
        for item in items {
            r -= weight(item);
            if r <= 0.0 {
                return item;
            }
        }
        &items[items.len() - 1]
    }
}

/// (family, ECO, share of games, planted effect on the expected score)
type Line = (&'static str, &'static str, f64, f64);
const WHITE: [Line; 6] = [
    ("Italian Game", "C50", 0.32, 0.10), ("London System", "D02", 0.22, 0.0), ("Vienna Game", "C25", 0.14, 0.0),
    ("Queen's Gambit", "D06", 0.12, -0.02), ("Scotch Game", "C45", 0.10, 0.0), ("King's Pawn Opening", "C20", 0.10, 0.0),
];
const BLACK: [Line; 6] = [
    ("Sicilian Defense", "B20", 0.30, 0.0), ("French Defense", "C00", 0.20, -0.22), ("Caro-Kann Defense", "B10", 0.20, 0.07),
    ("Scandinavian Defense", "B01", 0.12, 0.0), ("Queen's Gambit Declined", "D30", 0.10, 0.0), ("King's Indian Defense", "E60", 0.08, 0.0),
];
/// (time class, base seconds, share, starting skill, daily gain, minutes per game)
const CLASSES: [(&str, i64, f64, f64, f64, f64); 3] =
    [("blitz", 180, 0.60, 1180.0, 0.45, 7.0), ("bullet", 60, 0.25, 1040.0, -0.10, 2.5), ("rapid", 600, 0.15, 1290.0, 0.20, 18.0)];

pub const SEED: u64 = 7;
/// Demo times are already on the player's clock, so "local" time is just this.
pub fn local(ms: i64) -> (u32, u32) {
    ((ms.div_euclid(DAY_MS) + 3).rem_euclid(7) as u32, (ms.rem_euclid(DAY_MS) / 3_600_000) as u32)
}

pub fn meta() -> Meta {
    Meta { username: "DemoPlayer".into(), site_label: "Simulated games".into(), months: 6, demo: true, ..Meta::default() }
}

pub fn generate(seed: u64, days: i64, planted: bool) -> Vec<Game> {
    let mut rng = Rng(seed.wrapping_mul(0xD134_2543_DE82_EF95) ^ 0x5DEE_CE66);
    let mut games: Vec<Game> = vec![];
    let start = days_from(2026, 12, 1) - days;
    let mut rating: Vec<f64> = CLASSES.iter().map(|c| c.3).collect();
    for d in 0..days {
        let sittings = [0, 1, 2][if rng.chance(0.32) { 0 } else if rng.chance(0.75) { 1 } else { 2 }];
        let mut hours: Vec<f64> = (0..sittings).map(|_| {
            let evening = rng.chance(0.62);
            if evening { 18.0 + 5.5 * rng.next() } else if rng.chance(0.45) { 24.0 + 2.5 * rng.next() } else { 9.0 + 8.0 * rng.next() }
        }).collect();
        hours.sort_by(f64::total_cmp);
        for hour in hours {
            let mut t = ((start + d) as f64 * 24.0 + hour) * 3_600_000.0;
            let ci = (0..3).collect::<Vec<_>>();
            let c = *rng.pick(&ci, |&i| CLASSES[i].2);
            let (time_class, base, _, skill0, slope, minutes) = CLASSES[c];
            let skill = skill0 + slope * d as f64;
            let (mut prev, mut run) = (Outcome::Win, 0);
            for _ in 0..rng.int(2, 11) {
                t += minutes * 60_000.0 * (0.6 + 0.8 * rng.next());
                let at_hour = ((t / 3_600_000.0) as i64).rem_euclid(24);
                let color = if rng.chance(0.5) { Side::White } else { Side::Black };
                let &(opening, eco, _, effect) = rng.pick(if color == Side::White { &WHITE } else { &BLACK }, |l| l.2);
                let opp = rating[c] + rng.gauss(75.0);
                let trouble = rng.chance([0.30, 0.45, 0.15][c]);
                let mut p = 1.0 / (1.0 + 10f64.powf((opp - skill) / 400.0)) + if color == Side::White { 0.02 } else { -0.02 };
                if planted {
                    p += effect;
                    if prev == Outcome::Loss { p -= if run >= 2 { 0.15 } else { 0.10 } }
                    if at_hour < 6 { p -= 0.10 }
                    if opp <= rating[c] - 100.0 { p -= 0.08 }
                    if trouble { p -= 0.06 }
                }
                let p = p.clamp(0.03, 0.97);
                let u = rng.next();
                let outcome = if u < p - 0.035 { Outcome::Win } else if u < p + 0.035 { Outcome::Draw } else { Outcome::Loss };
                let flag = if !planted { 0.10 } else if time_class == "bullet" { 0.42 } else { 0.30 };
                let ways: &[(&str, f64)] = match outcome {
                    Outcome::Win => &[("resignation", 0.55), ("checkmate", 0.27), ("timeout", 0.15), ("abandonment", 0.03)],
                    Outcome::Loss => &[("timeout", flag), ("resignation", 0.45), ("checkmate", 0.22), ("abandonment", 0.03)],
                    Outcome::Draw => &[("repetition", 0.30), ("agreement", 0.15), ("insufficient", 0.20), ("timeout_vs_insufficient", 0.12),
                        ("stalemate", 0.18), ("50move", 0.05)],
                };
                let how = rng.pick(ways, |w| w.1).0;
                let stalemated = how == "stalemate" && rng.chance(if planted { 0.6 } else { 0.1 });
                let (mut reached, material) = match (outcome, how) {
                    (Outcome::Win, "resignation") => (rng.chance(0.88), rng.int(3, 9)),
                    (Outcome::Win, _) => (rng.chance(0.88), rng.int(-1, 8)),
                    (Outcome::Loss, _) => (rng.chance(if planted { 0.14 } else { 0.05 }), match how {
                        "timeout" if rng.chance(if planted { 0.55 } else { 0.25 }) => rng.int(-1, 4),
                        "timeout" => rng.int(-6, -1),
                        "resignation" => rng.int(-9, -3),
                        _ => rng.int(-4, 3),
                    }),
                    _ if stalemated => (true, rng.int(4, 9)),
                    _ => (rng.chance(if planted { 0.30 } else { 0.12 }), rng.int(-2, 2)),
                };
                reached |= stalemated;
                let flagged = outcome == Outcome::Loss && how == "timeout";
                let plies = (62.0 + rng.gauss(24.0)).clamp(14.0, 170.0) as u32;
                let line = time_trouble_line(Some(base)).unwrap_or(10.0);
                rating[c] += 10.0 * (outcome.score() - 1.0 / (1.0 + 10f64.powf((opp - rating[c]) / 400.0)));
                games.push(Game {
                    url: String::new(), color, outcome, termination: how.into(), time_class: time_class.into(), base_seconds: Some(base),
                    end_ms: t as i64, player_rating: Some(rating[c].round() as i64), opp_rating: Some(opp.round() as i64),
                    opp_name: format!("Opponent {}", rng.int(1000, 9999)), eco: eco.into(), opening: opening.into(), plies,
                    accuracy: rng.chance(0.4).then(|| (74.0 + rng.gauss(7.0) + 6.0 * (outcome.score() - 0.5)).clamp(40.0, 98.0)),
                    min_clock: Some(if flagged { 0.0 } else if trouble { 0.5 * line } else { 2.0 * line }), time_trouble: Some(trouble || flagged),
                    max_adv: if reached { rng.int(3, 10) } else { rng.int(0, 2) }, reached_winning: reached,
                    final_material: Some(material), delivered_stalemate: stalemated, taken: taken(&mut rng, color, plies),
                });
                run = if outcome == Outcome::Loss { run + 1 } else { 0 };
                prev = outcome;
            }
        }
    }
    games.sort_by_key(|g| g.end_ms);
    games
}

/// Made-up losses of material: mostly the center and the squares around a
/// castled king, which is where pieces do come off the board.
fn taken(rng: &mut Rng, color: Side, plies: u32) -> Vec<(u8, u8)> {
    const HOT: [(u8, f64); 14] = [(27, 1.0), (28, 1.4), (35, 1.2), (36, 1.1), (21, 0.8), (18, 0.6), (45, 0.5), (42, 0.5), (13, 0.7),
        (15, 0.45), (30, 0.5), (39, 0.25), (5, 0.35), (11, 0.4)];
    (0..(plies / 7).min(14)).map(|_| {
        let mut sq = if rng.chance(0.62) { rng.pick(&HOT, |h| h.1).0 } else { rng.int(8, 55) as u8 };
        if color == Side::Black {
            sq ^= 56; // the same place seen from the other side
        }
        const WORTH: [(u8, f64); 4] = [(1, 0.55), (3, 0.32), (5, 0.09), (9, 0.04)];
        (sq, rng.pick(&WORTH, |w| w.1).0)
    }).collect()
}
