//! Finds the leaks: patterns that cost points, with enough games behind them
//! to trust. Each check looks at one weakness, measures the points it cost,
//! and reports it only when the pattern clears a significance test.

use crate::dates::{day_of, iso};
use crate::model::{Game, Outcome, Side};
use crate::openings::UNKNOWN;
use crate::parse::{time_trouble_line, WINNING_EDGE};
use crate::report::*;
use crate::stats::{benjamini_hochberg, compare, one_sample, r1, Compared};
use std::cmp::Reverse;

pub const SESSION_GAP_MS: i64 = 60 * 60 * 1000; // games closer than this belong to one sitting
const Z_STRENGTH: f64 = 1.96; // two-sided p < 0.05
const Z_HABIT: f64 = 2.326; // one-sided p < 0.01: five habits are checked for every player,
const Z_HABIT_EITHER_WAY: f64 = 2.576; // two-sided p < 0.01 (color can go either way): about 5% in all
const OPENING_FDR: f64 = 0.10; // false-discovery rate across all openings tested
const MIN_GROUP: usize = 25; // games needed on each side of a habit check
const NATURAL_COLOR_GAP: f64 = 0.04; // White scores about 52%, Black about 48% in online play
const ADJUST_MIN_SHARE: f64 = 0.9; // allow for ratings when this share of games has both
const TIME_CLASSES: [(&str, &str); 5] =
    [("bullet", "Bullet"), ("blitz", "Blitz"), ("rapid", "Rapid"), ("classical", "Classical"), ("daily", "Daily")];

type Games<'a> = Vec<&'a Game>;

/// (weekday with Monday = 0, hour) on the player's own clock.
pub type LocalTime<'a> = &'a dyn Fn(i64) -> (u32, u32);

// ---------------------------------------------------------------- helpers

pub fn rate(games: &[&Game]) -> Rate {
    let n = games.len();
    let count = |o| games.iter().filter(|g| g.outcome == o).count();
    let (win, draw) = (count(Outcome::Win), count(Outcome::Draw));
    let exp: Vec<f64> = games.iter().filter_map(|g| g.expected()).collect();
    Rate {
        games: n, win, draw, loss: n - win - draw,
        score_pct: (n > 0).then(|| r1(100.0 * (win as f64 + 0.5 * draw as f64) / n as f64)),
        expected_pct: (!exp.is_empty()).then(|| r1(100.0 * exp.iter().sum::<f64>() / exp.len() as f64)),
    }
}

/// A number the way people write it: 38, not 38.0.
pub fn n1(x: f64) -> String {
    let s = format!("{x:.1}");
    let s = s.strip_suffix(".0").map(str::to_string).unwrap_or(s);
    if s == "-0" { "0".into() } else { s }
}
fn whole(x: f64) -> i64 {
    x.round_ties_even() as i64
}
fn pct0(x: f64) -> String {
    format!("{}%", whole(100.0 * x))
}
pub fn commas(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}
/// A gap in percentage points, for prose.
fn pts(x: f64) -> String {
    let t = n1(x.abs());
    if t == "1" { "1 point".into() } else { format!("{t} points") }
}
fn slug(name: &str) -> String {
    name.to_lowercase().replace(' ', "-").replace('\'', "")
}
/// Counts in order of first appearance, most common first.
fn tally<K: PartialEq>(keys: impl Iterator<Item = K>) -> Vec<(K, usize)> {
    let mut out: Vec<(K, usize)> = vec![];
    for k in keys {
        match out.iter_mut().find(|(have, _)| *have == k) {
            Some((_, n)) => *n += 1,
            None => out.push((k, 1)),
        }
    }
    out.sort_by_key(|(_, n)| Reverse(*n));
    out
}
fn severity(points: f64, games: usize) -> Severity {
    let n = games as f64; // 8 points matters in 200 games, less so in 3,000
    if points >= f64::max(8.0, 0.03 * n) { Severity::High }
    else if points >= f64::max(3.0, 0.01 * n) { Severity::Medium }
    else { Severity::Low }
}
/// Rough score to expect from a material balance (0 gives 0.5, +3 about 0.84).
fn from_material(balance: i32) -> f64 {
    1.0 / (1.0 + (-0.55 * f64::from(balance)).exp())
}
fn newest<'a>(games: &[&'a Game]) -> Games<'a> {
    let mut v = games.to_vec();
    v.sort_by_key(|g| Reverse(g.end_ms));
    v.truncate(4);
    v
}
fn evidence(g: &Game, note: String) -> Evidence {
    Evidence {
        url: g.url.clone(), date: iso(day_of(g.end_ms)), opponent: g.opp_name.clone(), opp_rating: g.opp_rating,
        color: g.color, outcome: g.outcome, time_class: g.time_class.clone(), moves: g.moves(), note,
    }
}
fn rated_enough<'a>(games: impl Iterator<Item = &'a Game>) -> bool {
    let (mut n, mut rated) = (0usize, 0usize);
    for g in games {
        n += 1;
        rated += usize::from(g.expected().is_some());
    }
    n > 0 && rated as f64 >= ADJUST_MIN_SHARE * n as f64
}

/// Two groups of games compared, allowing for opponent strength.
struct Versus {
    c: Compared,
    n_a: usize,
    a_pct: f64,
    b_pct: f64,
    /// What the ratings predicted; `None` when too few games have ratings.
    a_exp: Option<f64>,
    b_exp: Option<f64>,
}

/// Each game is scored against the Elo prediction from both ratings: beating
/// someone you should beat 80% of the time is worth +0.2, losing to them
/// -0.8. So a run of stronger opponents (the later rounds of a tournament,
/// say) isn't mistaken for a bad habit.
fn versus(a: &[&Game], b: &[&Game]) -> Option<Versus> {
    let rated = |v: &[&Game]| v.iter().filter(|g| g.expected().is_some()).count() as f64 >= ADJUST_MIN_SHARE * v.len() as f64;
    let adjust = rated(a) && rated(b);
    let pick = |v: &[&Game]| -> (Vec<f64>, Rate) {
        if !adjust {
            return (v.iter().map(|g| g.score()).collect(), Rate { expected_pct: None, ..rate(v) });
        }
        let pairs: Vec<(&Game, f64)> = v.iter().filter_map(|g| Some((*g, g.expected()?))).collect();
        let games: Vec<&Game> = pairs.iter().map(|p| p.0).collect();
        (pairs.iter().map(|(g, e)| g.score() - e).collect(), rate(&games))
    };
    let ((xa, ra), (xb, rb)) = (pick(a), pick(b));
    Some(Versus {
        c: compare(&xa, &xb)?, n_a: xa.len(), a_pct: ra.score_pct?, b_pct: rb.score_pct?,
        a_exp: ra.expected_pct, b_exp: rb.expected_pct,
    })
}

impl Versus {
    /// Clearly and meaningfully worse: past the significance bar and by at least 4 points.
    fn is_leak(&self) -> bool {
        self.c.z <= -Z_HABIT && self.c.delta_pts <= -4.0
    }
    fn viz(&self, a: &str, b: &str) -> Option<Viz> {
        Some(Viz::Compare { items: vec![
            Bar { label: a.into(), value: self.a_pct, expected: self.a_exp, tone: Tone::Bad },
            Bar { label: b.into(), value: self.b_pct, expected: self.b_exp, tone: Tone::Neutral },
        ] })
    }
    fn vs_predicted(&self) -> String {
        self.a_exp.map_or(String::new(), |e| format!(", vs {}% predicted", n1(e)))
    }
}

// ---------------------------------------------------------------- sittings

/// Where a game falls in its sitting.
#[derive(Clone, Copy)]
pub struct Context {
    pub pos: u32,
    pub prev: Option<Outcome>,
    /// Losses in a row coming into this game.
    pub loss_run: u32,
    pub weekday: u32,
    pub hour: u32,
}

/// `games` must be sorted by time.
pub fn sittings(games: &[&Game], local: LocalTime) -> Vec<Context> {
    let mut out: Vec<Context> = Vec::with_capacity(games.len());
    for (i, g) in games.iter().enumerate() {
        let (weekday, hour) = local(g.end_ms);
        let before = i.checked_sub(1).map(|j| (games[j], out[j])).filter(|(last, _)| {
            g.time_class != "daily" && last.time_class != "daily" && g.end_ms - last.end_ms <= SESSION_GAP_MS
        });
        out.push(match before {
            Some((last, c)) => Context {
                pos: c.pos + 1, prev: Some(last.outcome),
                loss_run: if last.outcome == Outcome::Loss { c.loss_run + 1 } else { 0 }, weekday, hour,
            },
            None => Context { pos: 1, prev: None, loss_run: 0, weekday, hour },
        });
    }
    out
}

fn split<'a>(games: &[&'a Game], ctx: &[Context], f: impl Fn(&Context) -> bool) -> Games<'a> {
    games.iter().zip(ctx).filter(|(_, c)| f(c)).map(|(g, _)| *g).collect()
}

// ---------------------------------------------------------------- the checks

fn clock(games: &[&Game]) -> Option<Leak> {
    let live: Games = games.iter().copied().filter(|g| g.time_class != "daily").collect();
    let losses: Games = live.iter().copied().filter(|g| g.outcome == Outcome::Loss).collect();
    let flagged: Games = losses.iter().copied().filter(|g| g.termination == "timeout").collect();
    let share = flagged.len() as f64 / losses.len().max(1) as f64;
    if losses.len() < 12 || flagged.len() < 4 || share < 0.15 {
        return None;
    }
    let mut level: Games = flagged.iter().copied().filter(|g| g.final_material.is_some_and(|m| m >= 0)).collect();
    let points = flagged.iter().filter_map(|g| g.final_material).map(from_material).sum();
    let mut detail = format!("{} of your {} losses ({}) ended with your clock running out, not with checkmate or resignation.",
        flagged.len(), losses.len(), pct0(share));
    if !level.is_empty() {
        detail += &format!(" In {} of them you were level or ahead on material when the flag fell.", level.len());
    }
    let trouble = |yes| -> Games { live.iter().copied().filter(|g| g.time_trouble == Some(yes)).collect() };
    let (tt, calm) = (trouble(true), trouble(false));
    if let (true, Some(a), Some(b)) = (tt.len() >= 15 && calm.len() >= 15, rate(&tt).score_pct, rate(&calm).score_pct) {
        detail += &format!(" Once your clock drops into time trouble you score {}%, versus {}% when it doesn't.", n1(a), n1(b));
    }
    let by = |key: &str| losses.iter().filter(|g| g.termination == key).count();
    let (resigned, mated) = (by("resignation"), by("checkmate"));
    let items = [("On time", flagged.len(), Tone::Bad), ("Resigned", resigned, Tone::Neutral), ("Checkmated", mated, Tone::Neutral2),
        ("Other", losses.len() - flagged.len() - resigned - mated, Tone::Muted)];
    level.sort_by_key(|g| (Reverse(g.final_material), Reverse(g.end_ms)));
    level.truncate(4);
    let shown = if level.is_empty() { newest(&flagged) } else { level };
    Some(Leak {
        id: "clock".into(), severity: severity(points, games.len()), title: "Losing on the clock".into(),
        headline: pct0(share), headline_label: "of your losses were on time".into(), detail,
        advice: "Play increment time controls (3+2 instead of 3+0) and set a hard rule: under 20 seconds, stop calculating and \
                 play safe, quick moves. Premove obvious recaptures.".into(),
        points_lost: r1(points),
        evidence: shown.iter().map(|g| evidence(g, match g.final_material.unwrap_or(0) {
            m if m > 0 => format!("Flagged while up {m}"), 0 => "Flagged while level".into(), _ => "Flagged".into(),
        })).collect(),
        viz: Some(Viz::Segments { title: "How your losses ended".into(), items: items.into_iter().filter(|i| i.1 > 0)
            .map(|(label, value, tone)| Segment { label: label.into(), value, tone }).collect() }),
    })
}

fn stalemates(games: &[&Game]) -> Option<Leak> {
    let st: Games = games.iter().copied().filter(|g| g.delivered_stalemate).collect();
    if st.len() < 2 {
        return None;
    }
    let up = st.iter().map(|g| f64::from(g.final_material.unwrap_or(0))).sum::<f64>() / st.len() as f64;
    Some(Leak {
        id: "stalemate".into(),
        severity: match st.len() { 5.. => Severity::High, 3..=4 => Severity::Medium, _ => Severity::Low },
        title: "Stalemating winning positions".into(),
        headline: st.len().to_string(), headline_label: "won positions you stalemated into draws".into(),
        detail: format!("You delivered stalemate {} times. Each was a game you were winning (on average you had {} more points of \
                         material on the board) that ended as a draw instead of a win.", st.len(), whole(up)),
        advice: "Before every move in a winning endgame, ask: after this, does their king have a legal move? If not, and it isn't \
                 check, it's stalemate. Shrink the king's box a knight's move away with your queen, then bring your own king up to help mate.".into(),
        points_lost: 0.5 * st.len() as f64,
        evidence: newest(&st).iter().map(|g| evidence(g, format!("Stalemate, up {}", g.final_material.unwrap_or(0)))).collect(),
        viz: None,
    })
}

fn winning<'a>(games: &[&'a Game]) -> Games<'a> {
    games.iter().copied().filter(|g| g.reached_winning && !g.delivered_stalemate).collect()
}

fn thrown_wins(games: &[&Game]) -> Option<Leak> {
    let reached = winning(games);
    let r = rate(&reached);
    let mut failed: Games = reached.iter().copied().filter(|g| g.outcome != Outcome::Win).collect();
    if reached.len() < 10 || failed.len() < 4 || (failed.len() as f64) / (reached.len() as f64) < 0.15 {
        return None;
    }
    let points: f64 = failed.iter().map(|g| 1.0 - g.score()).sum();
    failed.sort_by_key(|g| (Reverse(g.max_adv), Reverse(g.end_ms)));
    failed.truncate(4);
    Some(Leak {
        id: "thrown-wins".into(), severity: severity(points, games.len()), title: "Letting winning positions slip".into(),
        headline: pct0(r.win as f64 / reached.len() as f64), headline_label: "conversion rate when up a piece or more".into(),
        detail: format!("You held a lead of {WINNING_EDGE}+ points of material (a piece or more) for at least two full moves in {} games, \
                         and won {} of them. You drew {} and lost {} games you were winning.", reached.len(), r.win, r.draw, r.loss),
        advice: "Up material, simplify: trade pieces (not pawns), bring your king into the game, and slow down. Most collapses come \
                 from one quick, careless move: before each move, look at every check and capture your opponent could answer with.".into(),
        points_lost: r1(points),
        evidence: failed.iter().map(|g| evidence(g, format!("Was up {}, {}", g.max_adv, if g.outcome == Outcome::Draw { "drew" } else { "lost" }))).collect(),
        viz: Some(Viz::Segments { title: "Games where you were up a piece or more".into(), items: vec![
            Segment { label: "Won".into(), value: r.win, tone: Tone::Good },
            Segment { label: "Drew".into(), value: r.draw, tone: Tone::Neutral },
            Segment { label: "Lost".into(), value: r.loss, tone: Tone::Bad },
        ] }),
    })
}

struct OpeningTest<'a> {
    side: Side,
    name: &'a str,
    games: Games<'a>,
    v: Versus,
    finding: bool,
}

impl OpeningTest<'_> {
    fn weak(&self) -> bool {
        self.finding && self.v.c.z < 0.0 && self.v.c.points_lost >= 2.0
    }
    fn strong(&self) -> bool {
        self.finding && self.v.c.z > 0.0 && self.v.c.delta_pts >= 6.0
    }
}

/// Each opening against the player's other games with that color.
fn opening_tests<'a>(games: &[&'a Game]) -> Vec<OpeningTest<'a>> {
    let mut tests = vec![];
    for side in Side::BOTH {
        let of: Games = games.iter().copied().filter(|g| g.color == side).collect();
        if of.len() < 30 {
            continue;
        }
        let min_n = 8.max((0.03 * of.len() as f64) as usize);
        for (name, n) in tally(of.iter().map(|g| g.opening.as_str())) {
            let (inside, rest): (Games, Games) = of.iter().copied().partition(|g| g.opening == name);
            if n < min_n || name == UNKNOWN || rest.len() < 10 {
                continue;
            }
            if let Some(v) = versus(&inside, &rest) {
                tests.push(OpeningTest { side, name, games: inside, v, finding: false });
            }
        }
    }
    let p: Vec<f64> = tests.iter().map(|t| t.v.c.p).collect();
    for (t, keep) in tests.iter_mut().zip(benjamini_hochberg(&p, OPENING_FDR)) {
        t.finding = keep;
    }
    tests
}

fn weak_openings(games: &[&Game], tests: &[OpeningTest]) -> Vec<Leak> {
    let mut weak: Vec<&OpeningTest> = tests.iter().filter(|t| t.weak()).collect();
    weak.sort_by(|a, b| b.v.c.points_lost.total_cmp(&a.v.c.points_lost));
    weak.into_iter().take(2).map(|t| {
        let (r, v, side) = (rate(&t.games), &t.v, t.side);
        let p = if v.c.p < 0.001 { "p < 0.001".into() } else { format!("p = {:.3}", v.c.p) };
        let record = format!("You went {}-{}-{} with the {} as {}", r.win, r.draw, r.loss, t.name, side.title());
        let verdict = format!("too big a gap to be bad luck ({p}, after correcting for the {} openings tested)", tests.len());
        let detail = match v.a_exp {
            Some(e) => format!("{record}, scoring {}% where your opponents' ratings predict {}%. Allowing for who you played, that's {} \
                                worse than your other {} openings, {verdict}.", n1(v.a_pct), n1(e), pts(v.c.delta_pts), side.lower()),
            None => format!("{record}. That's {} below your other {} openings ({}%), {verdict}.", pts(v.c.delta_pts), side.lower(), n1(v.b_pct)),
        };
        let losses: Games = t.games.iter().copied().filter(|g| g.outcome == Outcome::Loss).collect();
        Leak {
            id: format!("opening-{}-{}", side.lower(), slug(t.name)), severity: severity(v.c.points_lost, games.len()),
            title: format!("The {} as {}", t.name, side.title()),
            headline: format!("{}%", n1(v.a_pct)), headline_label: format!("score over {} games", r.games), detail,
            advice: "Pull up your last five losses in this line and find the move where each went wrong. It's usually the same plan \
                     failing. If it keeps happening, switch to a line you already score well with.".into(),
            points_lost: v.c.points_lost.max(0.0),
            evidence: newest(&losses).iter().map(|g| evidence(g, format!("Lost in {} moves", g.moves()))).collect(),
            viz: v.viz(&format!("{} as {}", t.name, side.title()), &format!("Your other {} openings", side.lower())),
        }
    }).collect()
}

/// A gap between the colors beyond White's natural edge. Openings already
/// flagged are left out, so one bad line isn't reported twice.
fn color(games: &[&Game], tests: &[OpeningTest]) -> Option<Leak> {
    let of = |side| -> Games {
        games.iter().copied().filter(|g| g.color == side
            && !tests.iter().any(|t| (t.weak() || t.strong()) && t.side == side && t.name == g.opening)).collect()
    };
    let (w, b) = (of(Side::White), of(Side::Black));
    if w.len() < 40 || b.len() < 40 {
        return None;
    }
    let v = versus(&w, &b)?;
    let gap = v.c.delta_pts / 100.0; // how much better White does than Black
    let beyond = gap - NATURAL_COLOR_GAP; // above 0, Black lags; below 0, White does
    let weak = if beyond > 0.0 { Side::Black } else { Side::White };
    let excess = beyond.abs();
    if excess / v.c.se < Z_HABIT_EITHER_WAY || excess < 0.05 {
        return None;
    }
    let allowing = if v.a_exp.is_some() { " Allowing for your opponents' ratings," } else { "" };
    let (natural, left) = (whole(100.0 * NATURAL_COLOR_GAP), whole(100.0 * excess));
    let scores = format!("You score {}% with White and {}% with Black.{allowing}", n1(v.a_pct), n1(v.b_pct));
    let gap_text = pts(v.c.delta_pts);
    let detail = if weak == Side::Black {
        format!("{scores} White does {gap_text} better. White's first-move edge explains about {natural} of those; the other {left} are yours to win back.")
    } else {
        let how = match v.c.delta_pts {
            d if d > 0.0 => format!("does {gap_text} better than Black"),
            d if d < 0.0 => format!("does {gap_text} worse than Black"),
            _ => "does no better than Black".into(),
        };
        format!("{scores} White {how}, when White's first-move edge is usually worth about {natural}. That leaves about {left} points to win back with White.")
    };
    let (weak_pct, other_pct, n) = if weak == Side::Black { (v.b_pct, v.a_pct, b.len()) } else { (v.a_pct, v.b_pct, w.len()) };
    let points = excess * n as f64;
    let tone = |s| if s == weak { Tone::Bad } else { Tone::Neutral };
    Some(Leak {
        id: "color".into(), severity: severity(points, games.len()), title: format!("Weaker with {}", weak.title()),
        headline: format!("{}%", n1(weak_pct)),
        headline_label: format!("score with {}, vs {}% with {}", weak.title(), n1(other_pct), weak.other().title()), detail,
        advice: format!("Build a simpler repertoire for {}: one reply to 1.e4 and one to 1.d4 that you know to move 10, with clear plans after that.", weak.title()),
        points_lost: r1(points), evidence: vec![],
        viz: Some(Viz::Compare { items: vec![
            Bar { label: "With White".into(), value: v.a_pct, expected: v.a_exp, tone: tone(Side::White) },
            Bar { label: "With Black".into(), value: v.b_pct, expected: v.b_exp, tone: tone(Side::Black) },
        ] }),
    })
}

fn after_loss<'a>(games: &[&'a Game], ctx: &[Context]) -> (Games<'a>, Games<'a>) {
    (split(games, ctx, |c| c.prev == Some(Outcome::Loss)), split(games, ctx, |c| c.prev.is_some_and(|p| p != Outcome::Loss)))
}

/// The shared shape of the three "in these games you do worse" checks.
fn habit(id: &str, title: &str, label: &str, bars: (&str, &str), v: &Versus, n: usize, detail: String, advice: &str) -> Leak {
    Leak {
        id: id.into(), severity: severity(v.c.points_lost, n), title: title.into(), headline: format!("{}%", n1(v.a_pct)),
        headline_label: format!("{label}{}", v.vs_predicted()), detail, advice: advice.into(),
        points_lost: v.c.points_lost.max(0.0), evidence: vec![], viz: v.viz(bars.0, bars.1),
    }
}

fn tilt(games: &[&Game], ctx: &[Context]) -> Option<Leak> {
    let (after, other) = after_loss(games, ctx);
    if after.len() < MIN_GROUP || other.len() < MIN_GROUP {
        return None;
    }
    let v = versus(&after, &other).filter(Versus::is_leak)?;
    let mut detail = match (v.a_exp, v.b_exp) {
        (Some(a), Some(b)) => format!("Within the same sitting, you score {}% in the game right after a loss, where your opponents' ratings \
            predict {}%. After a win or draw you score {}% against {}% predicted. Allowing for who you played, a loss costs you {} in the next game.",
            n1(v.a_pct), n1(a), n1(v.b_pct), n1(b), pts(v.c.delta_pts)),
        _ => format!("Within the same sitting, you score {}% in the game right after a loss and {}% after a win or draw.", n1(v.a_pct), n1(v.b_pct)),
    };
    let streak = split(games, ctx, |c| c.loss_run >= 2);
    if streak.len() >= 15 {
        let r = rate(&streak);
        let predicted = r.expected_pct.filter(|_| v.a_exp.is_some()).map_or(String::new(), |e| format!(" ({}% predicted)", n1(e)));
        detail += &format!(" After two or more losses in a row you score {}%{predicted}.", n1(r.score_pct.unwrap_or(0.0)));
    }
    let longest = games.iter().zip(ctx).filter(|(g, _)| g.outcome == Outcome::Loss).map(|(_, c)| c.loss_run + 1).max().unwrap_or(0);
    if longest >= 5 {
        detail += &format!(" Your longest losing run in one sitting was {longest} games.");
    }
    Some(habit("tilt", "Tilting after losses", "score in the next game after a loss", ("Right after a loss", "After a win or draw"), &v, games.len(), detail,
        "After a loss, stand up for five minutes before queuing again. After two in a row, end the session. The rating you protect is worth more than one more game."))
}

fn fatigue(games: &[&Game], ctx: &[Context]) -> Option<Leak> {
    let (early, late) = (split(games, ctx, |c| c.pos <= 3), split(games, ctx, |c| c.pos >= 7));
    if late.len() < MIN_GROUP || early.len() < MIN_GROUP {
        return None;
    }
    let v = versus(&late, &early).filter(Versus::is_leak)?;
    let n = commas(v.n_a);
    let detail = match (v.a_exp, v.b_exp) {
        (Some(a), Some(b)) => format!("From the seventh game of a sitting on ({n} games) you score {}%, where your opponents' ratings predict {}%. \
            In the first three games you score {}% against {}% predicted. Allowing for who you played, you're {} worse late in a sitting.",
            n1(v.a_pct), n1(a), n1(v.b_pct), n1(b), pts(v.c.delta_pts)),
        _ => format!("You score {}% in the first three games of a sitting and {}% from the seventh game on ({n} games). Long sessions are costing you.",
            n1(v.b_pct), n1(v.a_pct)),
    };
    Some(habit("fatigue", "Fading in long sessions", "score from game 7 of a sitting onward", ("Games 7+ of a sitting", "Games 1-3"), &v, games.len(), detail,
        "Cap sittings at six games. If you want to keep playing, switch to puzzles or review the games you just played instead."))
}

fn late_night(games: &[&Game], ctx: &[Context]) -> Option<Leak> {
    let (night, rest) = (split(games, ctx, |c| c.hour < 6), split(games, ctx, |c| c.hour >= 6));
    if night.len() < MIN_GROUP || rest.len() < MIN_GROUP {
        return None;
    }
    let v = versus(&night, &rest).filter(Versus::is_leak)?;
    let n = commas(night.len());
    let detail = match (v.a_exp, v.b_exp) {
        (Some(a), Some(b)) => format!("You played {n} games between midnight and 6 am and scored {}%, where your opponents' ratings predict {}%. \
            The rest of the day you score {}% against {}% predicted. Allowing for who you played, late nights cost you {}.",
            n1(v.a_pct), n1(a), n1(v.b_pct), n1(b), pts(v.c.delta_pts)),
        _ => format!("You played {n} games between midnight and 6 am and scored {}%, against {}% the rest of the day.", n1(v.a_pct), n1(v.b_pct)),
    };
    Some(habit("late-night", "Late-night games cost you", "score between midnight and 6 am", ("Midnight to 6 am", "Rest of the day"), &v, games.len(), detail,
        "Set a cutoff time and stick to it. Tired calculation is where the one-move blunders come from."))
}

fn lower_rated(games: &[&Game]) -> Option<Leak> {
    let (lower, others): (Games, Games) = games.iter().copied().filter(|g| g.gap().is_some()).partition(|g| g.gap() <= Some(-100));
    if lower.len() < MIN_GROUP || others.len() < MIN_GROUP {
        return None;
    }
    let resid = |v: &[&Game]| -> Vec<f64> { v.iter().filter_map(|g| Some(g.score() - g.expected()?)).collect() };
    let c = compare(&resid(&lower), &resid(&others))?;
    let n = lower.len() as f64;
    let actual = lower.iter().map(|g| g.score()).sum::<f64>() / n;
    let expected = lower.iter().filter_map(|g| g.expected()).sum::<f64>() / n;
    if c.z > -Z_HABIT || actual - expected > -0.04 {
        return None;
    }
    let (a, e, points) = (n1(100.0 * actual), n1(100.0 * expected), (expected - actual) * n);
    let mut losses: Games = lower.iter().copied().filter(|g| g.outcome == Outcome::Loss).collect();
    losses.sort_by_key(|g| g.gap());
    losses.truncate(4);
    Some(Leak {
        id: "lower-rated".into(), severity: severity(points, games.len()), title: "Dropping points to lower-rated players".into(),
        headline: format!("{a}%"), headline_label: format!("vs {e}% expected against lower-rated opponents"),
        detail: format!("Against opponents rated 100+ below you ({} games), the rating gap says you should score {e}%. You score {a}%, so you're \
                         giving away {} points per 10 games to weaker players.", lower.len(), n1(10.0 * (expected - actual))),
        advice: "Weaker opponents win when the game gets wild. Keep it simple, don't force attacks, and wait for their mistakes. They'll come.".into(),
        points_lost: r1(points),
        evidence: losses.iter().map(|g| evidence(g, format!("Lost to a player {} below you", -g.gap().unwrap_or(0)))).collect(),
        viz: Some(Viz::Compare { items: vec![
            Bar { label: "Your actual score".into(), value: r1(100.0 * actual), expected: None, tone: Tone::Bad },
            Bar { label: "Expected from ratings".into(), value: r1(100.0 * expected), expected: None, tone: Tone::Neutral },
        ] }),
    })
}

// ---------------------------------------------------------------- strengths

fn strengths(games: &[&Game], ctx: &[Context], tests: &[OpeningTest], leaks: &[Leak]) -> Vec<Strength> {
    let has = |id: &str| leaks.iter().any(|l| l.id == id);
    let mut out = vec![];
    let mut good: Vec<&OpeningTest> = tests.iter().filter(|t| t.strong()).collect();
    good.sort_by(|a, b| a.v.c.points_lost.total_cmp(&b.v.c.points_lost)); // most points gained first
    for t in good.into_iter().take(2) {
        let (r, v) = (rate(&t.games), &t.v);
        let record = format!("{}-{}-{}", r.win, r.draw, r.loss);
        out.push(Strength {
            id: format!("opening-strength-{}", slug(t.name)), title: format!("The {} as {}", t.name, t.side.title()),
            headline: format!("{}%", n1(v.a_pct)), headline_label: format!("over {} games", r.games),
            detail: match v.a_exp {
                Some(e) => format!("{record}, scoring {}% where your opponents' ratings predict {}%. Allowing for who you played, that's {} better \
                                    than your other {} openings. Keep playing it.", n1(v.a_pct), n1(e), pts(v.c.delta_pts), t.side.lower()),
                None => format!("{record}, which is {} above your other {} openings. Keep playing it.", pts(v.c.delta_pts), t.side.lower()),
            },
        });
    }
    let reached = winning(games);
    if !has("thrown-wins") && reached.len() >= 15 {
        let conv = rate(&reached).win as f64 / reached.len() as f64;
        if conv >= 0.85 {
            out.push(Strength { id: "conversion".into(), title: "You close out won games".into(), headline: pct0(conv),
                headline_label: "conversion when up a piece".into(),
                detail: "When you get a piece ahead you almost always finish the job. That's a skill many players at every level lack.".into() });
        }
    }
    let losses: Games = games.iter().copied().filter(|g| g.outcome == Outcome::Loss && g.time_class != "daily").collect();
    if !has("clock") && losses.len() >= 20 {
        let share = losses.iter().filter(|g| g.termination == "timeout").count() as f64 / losses.len() as f64;
        if share <= 0.08 {
            out.push(Strength { id: "clock-strength".into(), title: "Your clock is under control".into(), headline: pct0(share),
                headline_label: "of losses on time".into(),
                detail: "You rarely lose on time. Your losses come from the board, not the clock, so you can study positions rather than speed.".into() });
        }
    }
    let higher: Games = games.iter().copied().filter(|g| g.gap().is_some_and(|d| d >= 100)).collect();
    if higher.len() >= 20 {
        let resid: Vec<f64> = higher.iter().filter_map(|g| Some(g.score() - g.expected()?)).collect();
        if let Some((mean, _)) = one_sample(&resid).filter(|&(m, z)| z >= Z_STRENGTH && m >= 0.04) {
            let r = rate(&higher);
            out.push(Strength { id: "giant-killer".into(), title: "You beat stronger players".into(), headline: format!("+{} pts", whole(100.0 * mean)),
                headline_label: "above expectation vs higher-rated opponents".into(),
                detail: format!("Against players rated 100+ above you, you score {}% when ratings predict {}%.",
                    n1(r.score_pct.unwrap_or(0.0)), n1(r.expected_pct.unwrap_or(0.0))) });
        }
    }
    if !has("tilt") {
        let (after, other) = after_loss(games, ctx);
        if let Some(v) = versus(&after, &other).filter(|v| after.len() >= 40 && v.c.delta_pts >= -1.0) {
            out.push(Strength { id: "no-tilt".into(), title: "Losses don't rattle you".into(), headline: format!("{}%", n1(v.a_pct)),
                headline_label: format!("score right after a loss{}", v.vs_predicted()),
                detail: if v.a_exp.is_some() {
                    "Allowing for your opponents' ratings, you do as well right after a loss as after a win or draw. Bouncing back like that is rarer than it sounds.".into()
                } else {
                    format!("You play as well after a loss as after a win ({}%). Bouncing back like that is rarer than it sounds.", n1(v.b_pct))
                } });
        }
    }
    out.truncate(4);
    out
}

// ---------------------------------------------------------------- charts

fn row(key: &str, label: &str, games: &[&Game]) -> Option<Row> {
    (!games.is_empty()).then(|| Row { key: key.into(), label: label.into(), rate: rate(games) })
}

fn buckets(games: &[&Game], ctx: &[Context], labels: &[&str], f: impl Fn(&Game, &Context) -> Option<usize>) -> Vec<Row> {
    let mut groups: Vec<Games> = vec![vec![]; labels.len()];
    for (g, c) in games.iter().zip(ctx) {
        if let Some(k) = f(g, c) {
            groups[k].push(g);
        }
    }
    labels.iter().zip(&groups).filter_map(|(label, v)| row(label, label, v)).collect()
}

fn ending_label(key: &str) -> String {
    match key {
        "checkmate" => "Checkmate", "resignation" => "Resignation", "timeout" => "On time", "abandonment" => "Abandoned",
        "stalemate" => "Stalemate", "repetition" => "Repetition", "agreement" => "Agreement", "insufficient" => "Insufficient material",
        "50move" => "50-move rule", "timeout_vs_insufficient" => "Flag vs. bare king", "draw" => "Draw", _ => "Other",
    }.into()
}

fn endings(games: &[&Game], outcome: Outcome) -> Vec<Ending> {
    tally(games.iter().filter(|g| g.outcome == outcome).map(|g| g.termination.as_str())).into_iter()
        .map(|(key, count)| Ending { key: key.into(), label: ending_label(key), count }).collect()
}

fn opening_rows(games: &[&Game], side: Side, tests: &[OpeningTest]) -> Vec<OpeningRow> {
    let of: Games = games.iter().copied().filter(|g| g.color == side).collect();
    let adjust = rated_enough(of.iter().copied());
    let edge = |r: &Rate| r.score_pct.unwrap_or(0.0) - r.expected_pct.filter(|_| adjust).unwrap_or(0.0);
    let base = edge(&rate(&of));
    tally(of.iter().map(|g| g.opening.as_str())).into_iter().take(10).filter(|(_, n)| *n >= 3).map(|(name, _)| {
        let inside: Games = of.iter().copied().filter(|g| g.opening == name).collect();
        let r = rate(&inside);
        let test = tests.iter().find(|t| t.side == side && t.name == name);
        OpeningRow {
            name: name.into(), eco: tally(inside.iter().map(|g| g.eco.as_str()))[0].0.into(), delta_pts: r1(edge(&r) - base),
            mark: test.and_then(|t| if t.weak() { Some(Mark::Leak) } else { t.strong().then_some(Mark::Strength) }), rate: r,
        }
    }).collect()
}

fn of_class<'a>(games: &[&'a Game], key: &str) -> Games<'a> {
    games.iter().copied().filter(|g| g.time_class == key).collect()
}

fn charts(games: &[&Game], ctx: &[Context], tests: &[OpeningTest]) -> Charts {
    let mut rating: Vec<RatingSeries> = TIME_CLASSES.iter().filter_map(|(key, label)| {
        let rated: Vec<(i64, i64)> = of_class(games, key).iter().filter_map(|g| Some((day_of(g.end_ms), g.player_rating?))).collect();
        let mut points: Vec<(i64, i64)> = vec![];
        for &(day, r) in &rated { // the last game each day wins
            match points.last_mut() {
                Some(p) if p.0 == day => p.1 = r,
                _ => points.push((day, r)),
            }
        }
        (rated.len() >= 2).then(|| RatingSeries { key: key.to_string(), label: label.to_string(), games: rated.len(), points })
    }).collect();
    rating.sort_by_key(|s| Reverse(s.games));

    let mut hours = vec![vec![Cell::default(); 24]; 7];
    for (g, c) in games.iter().zip(ctx) {
        let cell = &mut hours[c.weekday as usize % 7][c.hour as usize % 24];
        cell.games += 1;
        cell.points += g.score();
        cell.expected += g.expected().unwrap_or(0.5);
    }
    let taken = |side| {
        let mut sq = vec![0u32; 64];
        for (s, v) in games.iter().filter(|g| g.color == side).flat_map(|g| &g.taken) {
            sq[*s as usize] += u32::from(*v);
        }
        sq
    };
    let first = day_of(games[0].end_ms);
    let mut weeks: Vec<Week> = vec![];
    let mut at = 0;
    while at < games.len() {
        let week = (day_of(games[at].end_ms) - first) / 7;
        let end = at + games[at..].iter().take_while(|g| (day_of(g.end_ms) - first) / 7 == week).count();
        weeks.push(Week { day: first + 7 * week, games: end - at, score_pct: rate(&games[at..end]).score_pct.unwrap_or(0.0) });
        at = end;
    }

    Charts {
        rating,
        by_color: Side::BOTH.iter().map(|s| Row { key: s.lower().into(), label: s.title().into(),
            rate: rate(&games.iter().copied().filter(|g| g.color == *s).collect::<Vec<_>>()) }).collect(),
        by_time_class: TIME_CLASSES.iter().filter_map(|(k, l)| row(k, l, &of_class(games, k))).collect(),
        by_length: buckets(games, ctx, &["Under 25 moves", "25-39 moves", "40-59 moves", "60+ moves"],
            |g, _| Some(match g.moves() { 0..=24 => 0, 25..=39 => 1, 40..=59 => 2, _ => 3 })),
        terminations: Endings { wins: endings(games, Outcome::Win), losses: endings(games, Outcome::Loss), draws: endings(games, Outcome::Draw) },
        openings_white: opening_rows(games, Side::White, tests),
        openings_black: opening_rows(games, Side::Black, tests),
        after_result: buckets(games, ctx, &["First game of a sitting", "After a win", "After a draw", "After one loss", "After 2+ losses in a row"],
            |_, c| Some(match c.prev { None => 0, _ if c.loss_run >= 2 => 4, Some(Outcome::Win) => 1, Some(Outcome::Draw) => 2, Some(Outcome::Loss) => 3 })),
        session_position: buckets(games, ctx, &["Games 1-3", "Games 4-6", "Games 7-10", "Game 11+"],
            |_, c| Some(match c.pos { 0..=3 => 0, 4..=6 => 1, 7..=10 => 2, _ => 3 })),
        time_of_day: buckets(games, ctx, &["Midnight-6 am", "6 am-noon", "Noon-6 pm", "6 pm-midnight"], |_, c| Some((c.hour / 6) as usize)),
        opponents: buckets(games, ctx, &["Rated 100+ below you", "Within 100 of you", "Rated 100+ above you"],
            |g, _| g.gap().map(|d| if d <= -100 { 0 } else if d >= 100 { 2 } else { 1 })),
        clock: TIME_CLASSES.iter().filter_map(|(key, label)| {
            let of: Games = of_class(games, key).into_iter().filter(|g| g.time_trouble.is_some()).collect();
            let (tt, calm): (Games, Games) = of.iter().copied().partition(|g| g.time_trouble == Some(true));
            (of.len() >= 10).then(|| ClockRow {
                key: key.to_string(), label: label.to_string(), games: of.len(),
                line_seconds: time_trouble_line(of[of.len() - 1].base_seconds).map(whole),
                time_trouble_pct: r1(100.0 * tt.len() as f64 / of.len() as f64),
                score_time_trouble: rate(&tt).score_pct, score_calm: rate(&calm).score_pct,
            })
        }).collect(),
        weeks,
        hours,
        taken_white: taken(Side::White),
        taken_black: taken(Side::Black),
        recent: games[games.len().saturating_sub(40)..].iter().map(|g| g.outcome).collect(),
    }
}

// ---------------------------------------------------------------- report

fn summary(games: &[&Game]) -> Summary {
    let mut time_classes: Vec<TimeClass> = TIME_CLASSES.iter().filter_map(|(k, l)| {
        let of = of_class(games, k);
        let r: Vec<i64> = of.iter().filter_map(|g| g.player_rating).filter(|&r| r != 0).collect();
        Some(TimeClass { row: row(k, l, &of)?, rating_start: r.first().copied(), rating_end: r.last().copied(),
            rating_peak: r.iter().max().copied(), rating_change: r.last().unwrap_or(&0) - r.first().unwrap_or(&0) })
    }).collect();
    time_classes.sort_by_key(|c| Reverse(c.row.rate.games));
    let acc: Vec<f64> = games.iter().filter_map(|g| g.accuracy).collect();
    let resid: Vec<f64> = games.iter().filter_map(|g| Some(g.score() - g.expected()?)).collect();
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    Summary {
        rate: rate(games), time_classes,
        avg_accuracy: (acc.len() >= 10).then(|| r1(mean(&acc))),
        vs_expected_pts: (!resid.is_empty()).then(|| r1(100.0 * mean(&resid))),
        first_day: day_of(games[0].end_ms), last_day: day_of(games[games.len() - 1].end_ms),
    }
}

/// The whole analysis. `None` when there are no games.
pub fn build(games: &[Game], mut meta: Meta, local: LocalTime) -> Option<Report> {
    let mut games: Games = games.iter().collect();
    games.sort_by_key(|g| g.end_ms);
    if games.is_empty() {
        return None;
    }
    let ctx = sittings(&games, local);
    let tests = opening_tests(&games);
    let mut leaks: Vec<Leak> = [clock(&games), stalemates(&games), thrown_wins(&games), tilt(&games, &ctx), fatigue(&games, &ctx),
        late_night(&games, &ctx), lower_rated(&games)].into_iter().flatten().collect();
    leaks.extend(weak_openings(&games, &tests));
    leaks.extend(color(&games, &tests));
    leaks.sort_by(|a, b| a.severity.cmp(&b.severity).then(b.points_lost.total_cmp(&a.points_lost)));
    meta.games_analyzed = games.len();
    Some(Report {
        strengths: strengths(&games, &ctx, &tests, &leaks), summary: summary(&games), charts: charts(&games, &ctx, &tests),
        opening_tests: tests.len(), rating_adjusted: rated_enough(games.iter().copied()), leaks, meta,
    })
}
