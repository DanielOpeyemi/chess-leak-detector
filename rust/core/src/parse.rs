//! Raw Chess.com and Lichess payloads into `Game`s.
//!
//! Both sites go through `replay`, one pass over the moves that tracks the
//! material balance and the player's clock. That is what makes "you were a
//! piece up and didn't win" visible without a chess engine.

use crate::model::{Game, Outcome, Side};
use crate::openings;
use serde::Deserialize;
use serde_json::value::RawValue;
use shakmaty::{san::SanPlus, Chess, Color, Position, Role};

pub const WINNING_EDGE: i32 = 3; // a minor piece
const SUSTAIN_PLIES: usize = 4; // held for two full moves, so trades in progress don't count
const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

/// Why a game was left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Skip(pub &'static str);

fn value(role: Role) -> i32 {
    match role {
        Role::Pawn => 1, Role::Knight | Role::Bishop => 3, Role::Rook => 5, Role::Queen => 9, Role::King => 0,
    }
}

/// Seconds under which a player is in time trouble: 10% of the starting
/// time, at least 10 seconds.
pub fn time_trouble_line(base: Option<i64>) -> Option<f64> {
    base.filter(|&b| b != 0 && b <= 3 * 3600).map(|b| (0.1 * b as f64).max(10.0))
}

#[derive(Debug, Default, PartialEq)]
pub struct Replay {
    pub plies: u32,
    pub max_adv: i32,
    pub final_material: i32,
    pub delivered_stalemate: bool,
    pub min_clock: Option<f64>,
    pub taken: Vec<(u8, u8)>,
}

/// Plays `moves` (SAN) from the usual start. `clocks[i]` belongs to whoever
/// moved at ply i.
pub fn replay<'a>(moves: impl Iterator<Item = &'a str>, me: Side, clocks: &[Option<f64>]) -> Replay {
    let my_color = if me == Side::White { Color::White } else { Color::Black };
    let mut pos = Chess::default();
    let mut out = Replay::default();
    let mut balance = 0i32; // my material minus theirs, kept up to date move by move
    let mut window = [0i32; SUSTAIN_PLIES];
    for text in moves {
        let Ok(san) = text.parse::<SanPlus>() else { break };
        let Ok(mv) = san.san.to_move(&pos) else { break }; // corrupt or cut short: keep what we have
        let mine = pos.turn() == my_color;
        let sign = if mine { 1 } else { -1 };
        if let Some(role) = mv.capture() {
            balance += sign * value(role);
            if !mine {
                out.taken.push((mv.to() as u8, value(role) as u8));
            }
        }
        if let Some(role) = mv.promotion() {
            balance += sign * (value(role) - 1);
        }
        pos.play_unchecked(mv);
        window[out.plies as usize % SUSTAIN_PLIES] = balance;
        out.plies += 1;
        if out.plies as usize >= SUSTAIN_PLIES {
            out.max_adv = out.max_adv.max(*window.iter().min().unwrap_or(&0));
        }
    }
    out.final_material = balance;
    out.delivered_stalemate = pos.is_stalemate() && pos.turn() != my_color;
    let parity = usize::from(me == Side::Black);
    out.min_clock = clocks.iter().enumerate().filter(|(i, _)| i % 2 == parity).filter_map(|(_, c)| *c).reduce(f64::min);
    out
}

fn finish(mut game: Game, r: Replay) -> Game {
    game.plies = r.plies;
    game.max_adv = r.max_adv;
    game.reached_winning = r.max_adv >= WINNING_EDGE;
    game.final_material = Some(r.final_material);
    game.delivered_stalemate = r.delivered_stalemate;
    game.taken = r.taken;
    game.min_clock = r.min_clock;
    if game.outcome == Outcome::Loss && game.termination == "timeout" {
        game.min_clock = Some(0.0); // the flag fell; the last clock isn't recorded
    }
    if let (Some(line), Some(low)) = (time_trouble_line(game.base_seconds), game.min_clock) {
        game.time_trouble = Some(low < line);
    }
    game
}

// ---------------------------------------------------------------- PGN

/// One header's value: `[ECO "C50"]`.
fn header<'a>(pgn: &'a str, name: &str) -> Option<&'a str> {
    pgn.lines().take_while(|l| l.starts_with('[') || l.trim().is_empty()).find_map(|l| {
        l.strip_prefix('[')?.strip_prefix(name)?.strip_prefix(" \"")?.split('"').next()
    })
}

/// "0:02:58.7" to seconds.
fn clock_seconds(comment: &str) -> Option<f64> {
    let text = comment.split("[%clk ").nth(1)?.split(']').next()?;
    text.trim().split(':').try_fold(0.0, |acc, part| part.parse::<f64>().ok().map(|v| acc * 60.0 + v))
}

/// The main line's moves, each with the clock written after it.
fn movetext(pgn: &str) -> Vec<(&str, Option<f64>)> {
    // The moves start after the last header line.
    let mut body = pgn;
    while let Some(rest) = body.trim_start().strip_prefix('[') {
        body = rest.split_once('\n').map_or("", |(_, tail)| tail);
    }
    let mut out: Vec<(&str, Option<f64>)> = Vec::with_capacity(96);
    let mut depth = 0;
    let mut rest = body;
    while let Some(c) = rest.chars().next() {
        match c {
            '{' => {
                let (comment, tail) = rest[1..].split_once('}').unwrap_or((&rest[1..], ""));
                if let (0, Some(last)) = (depth, out.last_mut()) {
                    last.1 = clock_seconds(comment).or(last.1);
                }
                rest = tail;
            }
            '(' => { depth += 1; rest = &rest[1..]; }
            ')' => { depth -= 1; rest = &rest[1..]; }
            c if c.is_whitespace() => rest = &rest[c.len_utf8()..],
            _ => {
                let end = rest.find(|c: char| c.is_whitespace() || "{}()".contains(c)).unwrap_or(rest.len()).max(1);
                let (token, tail) = rest.split_at(rest.char_indices().map(|(i, _)| i).chain([rest.len()]).find(|&i| i >= end).unwrap_or(rest.len()));
                rest = tail;
                if matches!(token, "1-0" | "0-1" | "1/2-1/2" | "*") && depth == 0 {
                    break;
                }
                // "12." and "12...Nf6" carry the move number in front
                let castles = token.starts_with("0-0");
                let mv = if castles { token } else { token.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start_matches('.') };
                if depth == 0 && !mv.is_empty() && !mv.starts_with('$') {
                    out.push((mv, None));
                }
            }
        }
    }
    out
}

fn base_time(tc: &str) -> Option<i64> {
    let tc = tc.trim();
    if tc.is_empty() || tc.contains('/') {
        return None;
    }
    let (base, inc) = tc.split_once('+').unwrap_or((tc, "0"));
    inc.parse::<i64>().ok()?;
    base.parse().ok()
}

// ---------------------------------------------------------------- Chess.com

#[derive(Deserialize)]
struct ChesscomPlayer {
    username: Option<String>,
    rating: Option<i64>,
    result: Option<String>,
}
#[derive(Deserialize, Default)]
struct Accuracies {
    white: Option<f64>,
    black: Option<f64>,
}
#[derive(Deserialize)]
struct ChesscomGame {
    rules: Option<String>,
    initial_setup: Option<String>,
    white: Option<ChesscomPlayer>,
    black: Option<ChesscomPlayer>,
    pgn: Option<String>,
    eco: Option<String>,
    url: Option<String>,
    end_time: Option<i64>,
    time_class: Option<String>,
    time_control: Option<String>,
    accuracies: Option<Accuracies>,
}

fn chesscom_loss(code: &str) -> &'static str {
    match code {
        "checkmated" => "checkmate", "resigned" => "resignation", "timeout" => "timeout", "abandoned" => "abandonment",
        _ => "other",
    }
}
fn chesscom_draw(code: &str) -> Option<&'static str> {
    Some(match code {
        "stalemate" => "stalemate", "agreed" => "agreement", "repetition" => "repetition",
        "insufficient" => "insufficient", "50move" => "50move", "timevsinsufficient" => "timeout_vs_insufficient",
        _ => return None,
    })
}

pub fn from_chesscom(raw: &RawValue, username: &str) -> Result<Game, Skip> {
    let raw: ChesscomGame = serde_json::from_str(raw.get()).map_err(|_| Skip("unreadable"))?;
    if raw.rules.as_deref() != Some("chess") {
        return Err(Skip("variant"));
    }
    if raw.initial_setup.as_deref().is_some_and(|s| !s.is_empty() && s != START_FEN) {
        return Err(Skip("custom start"));
    }
    let is_me = |p: &Option<ChesscomPlayer>| p.as_ref().and_then(|p| p.username.as_deref()).is_some_and(|u| u.eq_ignore_ascii_case(username));
    let color = if is_me(&raw.white) { Side::White } else if is_me(&raw.black) { Side::Black } else { return Err(Skip("not this player")) };
    let (me, opp) = if color == Side::White { (raw.white, raw.black) } else { (raw.black, raw.white) };
    let me = me.ok_or(Skip("not this player"))?;
    let theirs = opp.as_ref().and_then(|o| o.result.as_deref()).unwrap_or("");
    let mine = me.result.as_deref().unwrap_or("");
    let (outcome, termination) = if mine == "win" {
        (Outcome::Win, chesscom_loss(theirs))
    } else if let Some(how) = chesscom_draw(mine) {
        (Outcome::Draw, how)
    } else {
        (Outcome::Loss, chesscom_loss(mine))
    };
    let pgn = raw.pgn.filter(|p| !p.trim().is_empty()).ok_or(Skip("unreadable"))?;
    let line = movetext(&pgn);
    let time_class = raw.time_class.unwrap_or_else(|| "unknown".into());
    // daily-game clocks count days per move, not a running clock
    let clocks: Vec<Option<f64>> = if time_class == "daily" { vec![] } else { line.iter().map(|m| m.1).collect() };
    let eco_url = header(&pgn, "ECOUrl").filter(|s| !s.is_empty()).or(raw.eco.as_deref()).unwrap_or("");
    let game = Game {
        url: raw.url.or_else(|| header(&pgn, "Link").map(Into::into)).unwrap_or_default(),
        color,
        outcome,
        termination: termination.into(),
        base_seconds: base_time(raw.time_control.as_deref().unwrap_or("")),
        time_class,
        end_ms: raw.end_time.ok_or(Skip("unreadable"))? * 1000,
        player_rating: me.rating,
        opp_rating: opp.as_ref().and_then(|o| o.rating),
        opp_name: opp.and_then(|o| o.username).unwrap_or_else(|| "Unknown".into()),
        eco: header(&pgn, "ECO").unwrap_or("?").into(),
        opening: openings::from_chesscom_url(eco_url),
        plies: 0,
        accuracy: raw.accuracies.and_then(|a| if color == Side::White { a.white } else { a.black }),
        min_clock: None,
        time_trouble: None,
        max_adv: 0,
        reached_winning: false,
        final_material: None,
        delivered_stalemate: false,
        taken: vec![],
    };
    Ok(finish(game, replay(line.iter().map(|m| m.0), color, &clocks)))
}

// ---------------------------------------------------------------- Lichess

#[derive(Deserialize, Default)]
struct LichessUser {
    id: Option<String>,
    name: Option<String>,
}
#[derive(Deserialize, Default)]
struct LichessAnalysis {
    accuracy: Option<f64>,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct LichessPlayer {
    user: Option<LichessUser>,
    rating: Option<i64>,
    ai_level: Option<i64>,
    analysis: Option<LichessAnalysis>,
}
#[derive(Deserialize, Default)]
struct LichessPlayers {
    #[serde(default)]
    white: LichessPlayer,
    #[serde(default)]
    black: LichessPlayer,
}
#[derive(Deserialize)]
struct LichessClock {
    initial: Option<i64>,
}
#[derive(Deserialize, Default)]
struct LichessOpening {
    eco: Option<String>,
    name: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LichessGame {
    id: Option<String>,
    variant: Option<String>,
    status: Option<String>,
    initial_fen: Option<String>,
    #[serde(default)]
    players: LichessPlayers,
    winner: Option<Side>,
    clock: Option<LichessClock>,
    speed: Option<String>,
    clocks: Option<Vec<f64>>,
    moves: Option<String>,
    opening: Option<LichessOpening>,
    last_move_at: Option<i64>,
    created_at: Option<i64>,
}

fn lichess_name(p: &LichessPlayer) -> String {
    if let Some(u) = &p.user {
        return u.name.clone().or_else(|| u.id.clone()).unwrap_or_else(|| "Unknown".into());
    }
    p.ai_level.filter(|&l| l != 0).map_or("Anonymous".into(), |l| format!("Stockfish level {l}"))
}

pub fn from_lichess(raw: &RawValue, username: &str) -> Result<Game, Skip> {
    let raw: LichessGame = serde_json::from_str(raw.get()).map_err(|_| Skip("unreadable"))?;
    if raw.variant.as_deref().unwrap_or("standard") != "standard" {
        return Err(Skip("variant"));
    }
    let status = raw.status.as_deref().unwrap_or("");
    if matches!(status, "created" | "started" | "aborted" | "noStart" | "unknownFinish" | "cheat" | "variantEnd") {
        return Err(Skip("unfinished"));
    }
    if raw.initial_fen.as_deref().is_some_and(|s| !s.is_empty() && s != START_FEN) {
        return Err(Skip("custom start"));
    }
    let is_me = |p: &LichessPlayer| p.user.as_ref().is_some_and(|u| {
        [&u.id, &u.name].iter().any(|n| n.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(username)))
    });
    let LichessPlayers { white, black } = raw.players;
    let color = if is_me(&white) { Side::White } else if is_me(&black) { Side::Black } else { return Err(Skip("not this player")) };
    let (me, opp) = if color == Side::White { (white, black) } else { (black, white) };
    let outcome = match raw.winner {
        None => Outcome::Draw,
        Some(w) if w == color => Outcome::Win,
        Some(_) => Outcome::Loss,
    };
    let termination = match status {
        "mate" => "checkmate", "resign" => "resignation",
        "outoftime" if outcome == Outcome::Draw => "timeout_vs_insufficient",
        "outoftime" => "timeout", "timeout" => "abandonment", "stalemate" => "stalemate", "draw" => "draw",
        "insufficientMaterialClaim" => "insufficient", _ => "other",
    };
    let speed = raw.speed.unwrap_or_else(|| "unknown".into());
    let time_class = match speed.as_str() { "ultraBullet" => "bullet".into(), "correspondence" => "daily".into(), _ => speed };
    let clocks: Vec<Option<f64>> = if time_class == "daily" { vec![] } else {
        raw.clocks.unwrap_or_default().into_iter().map(|c| Some(c / 100.0)).collect()
    };
    let opening = raw.opening.unwrap_or_default();
    let id = raw.id.unwrap_or_default();
    let game = Game {
        url: format!("https://lichess.org/{id}{}", if color == Side::Black { "/black" } else { "" }),
        color,
        outcome,
        termination: termination.into(),
        time_class,
        base_seconds: raw.clock.and_then(|c| c.initial),
        end_ms: raw.last_move_at.or(raw.created_at).ok_or(Skip("unreadable"))?,
        player_rating: me.rating,
        opp_rating: opp.rating,
        opp_name: lichess_name(&opp),
        eco: opening.eco.unwrap_or_else(|| "?".into()),
        opening: openings::from_lichess_name(opening.name.as_deref().unwrap_or("")),
        plies: 0,
        accuracy: me.analysis.and_then(|a| a.accuracy),
        min_clock: None,
        time_trouble: None,
        max_adv: 0,
        reached_winning: false,
        final_material: None,
        delivered_stalemate: false,
        taken: vec![],
    };
    let moves = raw.moves.unwrap_or_default();
    Ok(finish(game, replay(moves.split_whitespace(), color, &clocks)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stalemate_and_sustained_edge() {
        // Sam Loyd's ten-move stalemate: White stalemates Black.
        let loyd = "e3 a5 Qh5 Ra6 Qxa5 h5 h4 Rah6 Qxc7 f6 Qxd7+ Kf7 Qxb7 Qd3 Qxb8 Qh7 Qxc8 Kg6 Qe6";
        let r = replay(loyd.split(' '), Side::White, &[]);
        assert!(r.delivered_stalemate && r.plies == 19 && r.max_adv >= 3);
        assert!(!replay(loyd.split(' '), Side::Black, &[]).delivered_stalemate);
        // an even trade is not a winning edge
        let trade = "e4 e5 Nf3 Nc6 Bb5 a6 Bxc6 dxc6 O-O Nf6";
        assert_eq!(replay(trade.split(' '), Side::White, &[]).max_adv, 0);
    }

    #[test]
    fn reads_chesscom_movetext() {
        let pgn = "[Event \"Live Chess\"]\n[ECO \"C50\"]\n[Link \"x\"]\n\n1. e4 {[%clk 0:02:58.7]} 1... e5 {[%clk 0:02:59]} 2. Nf3 {[%clk 0:00:09.1]} 1-0\n";
        assert_eq!(movetext(pgn), [("e4", Some(178.7)), ("e5", Some(179.0)), ("Nf3", Some(9.1))]);
        assert_eq!(header(pgn, "ECO"), Some("C50"));
        assert_eq!(movetext("1.e4 (1.d4 {no} d5) 1...e5 $1 2.O-O *").iter().map(|m| m.0).collect::<Vec<_>>(), ["e4", "e5", "O-O"]);
    }
}
