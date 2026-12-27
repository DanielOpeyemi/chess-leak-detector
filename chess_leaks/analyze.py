"""Find the leaks: patterns that cost points, with enough games behind them to trust.

Each detector looks at one kind of weakness, measures how many points it
cost, and only reports it when the pattern clears a significance test.
Ranking is by estimated points dropped, so the report leads with what
matters most. Everything here reads `Game` objects only; no network, no
engine, so a full report over thousands of games takes well under a second.
"""
from __future__ import annotations

import logging
import math
import os
from collections import Counter, defaultdict
from datetime import datetime, timedelta, timezone
from typing import Callable, Dict, List, Optional, Sequence, Tuple

from . import __version__
from .models import Game
from .parse import WINNING_EDGE, time_trouble_line
from .stats import benjamini_hochberg, compare, one_sample

try:
    from zoneinfo import ZoneInfo
except ImportError:  # pragma: no cover - Python < 3.9
    ZoneInfo = None  # type: ignore

log = logging.getLogger(__name__)

SESSION_GAP = timedelta(minutes=60)   # games closer than this belong to one sitting
Z_CRIT = 1.96                         # two-sided p < 0.05, for strengths
Z_HABIT = 2.326                       # one-sided p < 0.01: five habits are checked for every player,
Z_HABIT_EITHER_WAY = 2.576            # two-sided p < 0.01 (color can go either way), so about 5% in all
OPENING_FDR = 0.10                    # false-discovery rate across all openings tested
MIN_GROUP = 25                        # games needed on each side of a behavioral comparison
NATURAL_COLOR_GAP = 0.04              # White scores ~52%, Black ~48% in club-level online play
ADJUST_MIN_SHARE = 0.9                # rating-adjust comparisons when this share of games has both ratings
TIME_CLASS_ORDER = ["bullet", "blitz", "rapid", "classical", "daily"]
SEVERITY_RANK = {"high": 0, "medium": 1, "low": 2}

TERMINATION_LABELS = {
    "checkmate": "Checkmate", "resignation": "Resignation", "timeout": "On time",
    "abandonment": "Abandoned", "stalemate": "Stalemate", "repetition": "Repetition",
    "agreement": "Agreement", "insufficient": "Insufficient material", "50move": "50-move rule",
    "timeout_vs_insufficient": "Flag vs. bare king", "draw": "Draw", "other": "Other",
}


# --------------------------------------------------------------------------- helpers

def rate(games: Sequence[Game]) -> Dict:
    n = len(games)
    w = sum(1 for g in games if g.outcome == "win")
    d = sum(1 for g in games if g.outcome == "draw")
    exp = [g.expected for g in games if g.expected is not None]
    return {
        "games": n, "win": w, "draw": d, "loss": n - w - d,
        "score_pct": round(100 * (w + 0.5 * d) / n, 1) if n else None,
        "expected_pct": round(100 * sum(exp) / len(exp), 1) if exp else None,
    }


def _pct(x: float) -> str:
    return "%d%%" % round(100 * x)


def _fmt_p(p: float) -> str:
    return "p < 0.001" if p < 0.001 else "p = %.3f" % p


def _scores(games: Sequence[Game]) -> List[float]:
    return [g.score for g in games]


def _rated_enough(games: Sequence[Game]) -> bool:
    return bool(games) and sum(1 for g in games if g.expected is not None) >= ADJUST_MIN_SHARE * len(games)


def _versus(a: Sequence[Game], b: Sequence[Game]) -> Optional[Dict]:
    """Compare group `a` with group `b` after allowing for opponent strength.

    Each game is scored against the Elo prediction from both ratings: beating
    someone you were expected to beat 80% of the time is worth +0.2, losing to
    them -0.8. A group of games that simply met stronger opponents (the later
    rounds of a Swiss tournament, say) then isn't mistaken for a bad habit.
    When too many games lack ratings it falls back to plain scores.

    Returns `compare` on those per-game residuals, so `delta_pts`, `z`, `p` and
    `points_lost` are rating-adjusted, with `a_pct`/`b_pct` set back to the
    plain scores for display and `a_exp_pct`/`b_exp_pct` holding what the
    ratings predicted (None when unadjusted).
    """
    ra = [g for g in a if g.expected is not None]
    rb = [g for g in b if g.expected is not None]
    if len(ra) >= ADJUST_MIN_SHARE * len(a) and len(rb) >= ADJUST_MIN_SHARE * len(b):
        res = compare([g.score - g.expected for g in ra], [g.score - g.expected for g in rb])
        if res:
            sa, sb = rate(ra), rate(rb)
            res.update(adjusted=True, a_pct=sa["score_pct"], b_pct=sb["score_pct"],
                       a_exp_pct=sa["expected_pct"], b_exp_pct=sb["expected_pct"])
        return res
    res = compare(_scores(a), _scores(b))
    if res:
        res.update(adjusted=False, a_exp_pct=None, b_exp_pct=None)
    return res


def _pair_viz(res: Dict, a_label: str, b_label: str) -> Dict:
    """Two bars, actual score for each group, with a marker at what the ratings predicted."""
    return {"type": "compare", "unit": "%", "items": [
        {"label": a_label, "value": res["a_pct"], "expected": res.get("a_exp_pct"), "tone": "bad"},
        {"label": b_label, "value": res["b_pct"], "expected": res.get("b_exp_pct"), "tone": "neutral"},
    ]}


def _vs_predicted(res: Dict) -> str:
    """', vs 84.6% predicted' for a headline label, when the comparison is rating-adjusted."""
    return ", vs %s%% predicted" % res["a_exp_pct"] if res.get("a_exp_pct") is not None else ""


def _pts(x: float) -> str:
    """A gap in percentage points, for prose: 3.8 -> '3.8 points', 1 -> '1 point'."""
    x = round(abs(x), 1)
    text = ("%d" % x) if x == int(x) else ("%s" % x)
    return text + (" point" if text == "1" else " points")


def severity(points_lost: float, n_games: int) -> str:
    """Scale with sample size: 8 points matters in 200 games, less so in 3,000."""
    if points_lost >= max(8.0, 0.03 * n_games):
        return "high"
    if points_lost >= max(3.0, 0.01 * n_games):
        return "medium"
    return "low"


def _material_expectation(balance: int) -> float:
    """Rough expected score from a material balance (0 -> 0.5, +3 -> ~0.84)."""
    return 1.0 / (1.0 + math.exp(-0.55 * balance))


def _tz(name: str):
    if ZoneInfo is None:
        return timezone.utc
    try:
        return ZoneInfo(name or "UTC")
    except Exception:
        return timezone.utc


def _leak(id: str, category: str, title: str, headline: str, headline_label: str, detail: str,
          advice: str, points_lost: float, n_games: int, evidence: Sequence[Game] = (),
          evidence_note: Callable[[Game], str] = lambda g: "", viz: Optional[Dict] = None,
          stats: Optional[Dict] = None, level: Optional[str] = None) -> Dict:
    return {
        "id": id,
        "category": category,
        "severity": level or severity(points_lost, n_games),
        "title": title,
        "headline": headline,
        "headline_label": headline_label,
        "detail": detail,
        "advice": advice,
        "points_lost": round(max(points_lost, 0.0), 1),
        "evidence": [g.evidence(evidence_note(g)) for g in evidence],
        "viz": viz,
        "stats": stats or {},
    }


def _recent(games: Sequence[Game], k: int = 4) -> List[Game]:
    return sorted(games, key=lambda g: g.end_time, reverse=True)[:k]


# --------------------------------------------------------------------------- session context

def session_context(games: Sequence[Game], tz) -> List[Dict]:
    """For each game (sorted by time): position in its sitting, the previous
    result in that sitting, the losing streak coming into it, local hour."""
    out: List[Dict] = []
    last: Optional[Game] = None
    pos, loss_run = 0, 0
    for g in games:
        same = (last is not None and "daily" not in (g.time_class, last.time_class)
                and g.end_time - last.end_time <= SESSION_GAP)
        if same:
            pos += 1
            loss_run = loss_run + 1 if last.outcome == "loss" else 0
            prev = last.outcome
        else:
            pos, loss_run, prev = 1, 0, None
        out.append({"pos": pos, "prev": prev, "loss_run": loss_run, "hour": g.end_time.astimezone(tz).hour})
        last = g
    return out


# --------------------------------------------------------------------------- detectors

def detect_clock(games: List[Game], ctx: List[Dict]) -> Optional[Dict]:
    live = [g for g in games if g.time_class != "daily"]
    losses = [g for g in live if g.outcome == "loss"]
    flagged = [g for g in losses if g.termination == "timeout"]
    if len(losses) < 12 or len(flagged) < 4:
        return None
    share = len(flagged) / len(losses)
    if share < 0.15:
        return None
    level = [g for g in flagged if g.final_material is not None and g.final_material >= 0]
    points = sum(_material_expectation(g.final_material) for g in flagged if g.final_material is not None)

    detail = ("%d of your %d losses (%s) ended with your clock running out, not with checkmate "
              "or resignation." % (len(flagged), len(losses), _pct(share)))
    if level:
        detail += " In %d of them you were level or ahead on material when the flag fell." % len(level)
    tt = [g for g in live if g.time_trouble is True]
    calm = [g for g in live if g.time_trouble is False]
    if len(tt) >= 15 and len(calm) >= 15:
        detail += (" Once your clock drops into time trouble you score %s%%, versus %s%% when it doesn't."
                   % (rate(tt)["score_pct"], rate(calm)["score_pct"]))

    by_end = Counter(g.termination for g in losses)
    segments = [{"label": "On time", "value": by_end.pop("timeout", 0), "tone": "bad"}]
    for key, label, tone in (("resignation", "Resigned", "neutral"), ("checkmate", "Checkmated", "neutral2")):
        segments.append({"label": label, "value": by_end.pop(key, 0), "tone": tone})
    segments.append({"label": "Other", "value": sum(by_end.values()), "tone": "muted"})

    shown = sorted(level, key=lambda g: (-(g.final_material or 0), -g.end_time.timestamp()))[:4] or _recent(flagged)
    return _leak(
        "clock", "Clock", "Losing on the clock",
        _pct(share), "of your losses were on time",
        detail,
        "Play increment time controls (3+2 instead of 3+0) and set a hard rule: under 20 seconds, "
        "stop calculating and play safe, quick moves. Premove obvious recaptures.",
        points, len(games), shown,
        lambda g: "Flagged %s" % ("while up %d" % g.final_material if (g.final_material or 0) > 0 else "while level"),
        viz={"type": "segments", "title": "How your losses ended", "items": [s for s in segments if s["value"]]},
        stats={"losses": len(losses), "timeouts": len(flagged), "level_or_ahead": len(level),
               "time_trouble_games": len(tt)},
    )


def detect_stalemates(games: List[Game], ctx: List[Dict]) -> Optional[Dict]:
    st = [g for g in games if g.delivered_stalemate]
    if len(st) < 2:
        return None
    avg_up = sum(g.final_material or 0 for g in st) / len(st)
    return _leak(
        "stalemate", "Endgame", "Stalemating winning positions",
        str(len(st)), "won positions you stalemated into draws",
        "You delivered stalemate %d times. Each was a game you were winning (on average you had %d "
        "more points of material on the board) that ended as a draw instead of a win."
        % (len(st), round(avg_up)),
        "Before every move in a winning endgame, ask: after this, does their king have a legal move? "
        "If not, and it isn't check, it's stalemate. Shrink the king's box a knight's move away with "
        "your queen, then bring your own king up to help mate.",
        0.5 * len(st), len(games), _recent(st),
        lambda g: "Stalemate, up %d" % (g.final_material or 0),
        stats={"stalemates": len(st)},
        level="high" if len(st) >= 5 else "medium" if len(st) >= 3 else "low",
    )


def detect_thrown_wins(games: List[Game], ctx: List[Dict]) -> Optional[Dict]:
    reached = [g for g in games if g.reached_winning and not g.delivered_stalemate]
    if len(reached) < 10:
        return None
    won = [g for g in reached if g.outcome == "win"]
    drew = [g for g in reached if g.outcome == "draw"]
    lost = [g for g in reached if g.outcome == "loss"]
    failed = drew + lost
    if len(failed) < 4 or len(failed) / len(reached) < 0.15:
        return None
    points = sum(1 - g.score for g in failed)
    return _leak(
        "thrown-wins", "Conversion", "Letting winning positions slip",
        _pct(len(won) / len(reached)), "conversion rate when up a piece or more",
        "You held a lead of %d+ points of material (a piece or more) for at least two full moves in "
        "%d games, and won %d of them. You drew %d and lost %d games you were winning."
        % (WINNING_EDGE, len(reached), len(won), len(drew), len(lost)),
        "Up material, simplify: trade pieces (not pawns), bring your king into the game, and slow "
        "down. Most collapses come from one quick, careless move: before each move, look at every "
        "check and capture your opponent could answer with.",
        points, len(games), sorted(failed, key=lambda g: (-g.max_adv, -g.end_time.timestamp()))[:4],
        lambda g: "Was up %d, %s" % (g.max_adv, "drew" if g.outcome == "draw" else "lost"),
        viz={"type": "segments", "title": "Games where you were up a piece or more", "items": [
            {"label": "Won", "value": len(won), "tone": "good"},
            {"label": "Drew", "value": len(drew), "tone": "neutral"},
            {"label": "Lost", "value": len(lost), "tone": "bad"},
        ]},
        stats={"reached": len(reached), "won": len(won), "drew": len(drew), "lost": len(lost)},
    )


def opening_tests(games: List[Game]) -> List[Tuple]:
    """Compare each opening (per color) with the rest of that color's games.

    Returns (color, family, games, result) tuples; result["discovery"] says
    whether the difference survives the false-discovery-rate correction.
    """
    tests = []
    for color in ("white", "black"):
        cg = [g for g in games if g.color == color]
        if len(cg) < 30:
            continue
        min_n = max(8, int(0.03 * len(cg)))
        for fam, n in Counter(g.opening for g in cg).items():
            if n < min_n or fam.startswith("Unknown"):
                continue
            inside = [g for g in cg if g.opening == fam]
            rest = [g for g in cg if g.opening != fam]
            if len(rest) < 10:
                continue
            res = _versus(inside, rest)
            if res:
                tests.append((color, fam, inside, res))
    for t, keep in zip(tests, benjamini_hochberg([t[3]["p"] for t in tests], OPENING_FDR)):
        t[3]["discovery"] = keep
    return tests


def _weak_opening(res: Dict) -> bool:
    return res.get("discovery", False) and res["z"] < 0 and res["points_lost"] >= 2.0


def _strong_opening(res: Dict) -> bool:
    return res.get("discovery", False) and res["z"] > 0 and res["delta_pts"] >= 6


def detect_openings(games: List[Game], ctx: List[Dict], tests=None) -> List[Dict]:
    if tests is None:
        tests = opening_tests(games)
    weak = [t for t in tests if _weak_opening(t[3])]
    weak.sort(key=lambda t: -t[3]["points_lost"])
    out = []
    for color, fam, inside, res in weak[:2]:
        r = rate(inside)
        side = color.title()
        losses = [g for g in inside if g.outcome == "loss"]
        record = "You went %d-%d-%d with the %s as %s" % (r["win"], r["draw"], r["loss"], fam, side)
        verdict = "too big a gap to be bad luck (%s, after correcting for the %d openings tested)" % (
            _fmt_p(res["p"]), len(tests))
        if res["adjusted"]:
            detail = ("%s, scoring %s%% where your opponents' ratings predict %s%%. Allowing for who "
                      "you played, that's %s worse than your other %s openings, %s."
                      % (record, res["a_pct"], res["a_exp_pct"], _pts(res["delta_pts"]), color, verdict))
        else:
            detail = ("%s. That's %s below your other %s openings (%s%%), %s."
                      % (record, _pts(res["delta_pts"]), color, res["b_pct"], verdict))
        out.append(_leak(
            "opening-%s-%s" % (color, fam.lower().replace(" ", "-").replace("'", "")),
            "Opening", "The %s as %s" % (fam, side),
            "%s%%" % res["a_pct"], "score over %d games" % r["games"],
            detail,
            "Pull up your last five losses in this line and find the move where each went wrong. "
            "It's usually the same plan failing. If it keeps happening, switch to a line you "
            "already score well with.",
            res["points_lost"], len(games), _recent(losses),
            lambda g: "Lost in %d moves" % g.moves,
            viz=_pair_viz(res, "%s as %s" % (fam, side), "Your other %s openings" % color),
            stats=res,
        ))
    return out


def detect_color(games: List[Game], ctx: List[Dict], explained=()) -> Optional[Dict]:
    """Color gap beyond White's natural edge. Openings already flagged (good or
    bad) are left out first, so one opening isn't reported as a color problem."""
    skip = set(explained)
    w = [g for g in games if g.color == "white" and ("white", g.opening) not in skip]
    b = [g for g in games if g.color == "black" and ("black", g.opening) not in skip]
    if len(w) < 40 or len(b) < 40:
        return None
    res = _versus(w, b)
    if not res:
        return None
    gap = res["delta_pts"] / 100.0          # how much better White does than Black
    excess = gap - NATURAL_COLOR_GAP        # > 0: Black lags beyond White's usual edge; < 0: White lags
    weak, weak_games = ("Black", b) if excess > 0 else ("White", w)
    excess = abs(excess)
    if excess / (res["se"] or 1.0) < Z_HABIT_EITHER_WAY or excess < 0.05:
        return None
    natural = round(100 * NATURAL_COLOR_GAP)
    scores = "You score %s%% with White and %s%% with Black." % (res["a_pct"], res["b_pct"])
    allowing = " Allowing for your opponents' ratings," if res["adjusted"] else ""
    if weak == "Black":
        detail = ("%s%s White does %s better. White's first-move edge explains about %d of those; "
                  "the other %d are yours to win back." % (scores, allowing, _pts(100 * gap), natural, round(100 * excess)))
    else:
        rel = ("does %s better than Black" % _pts(100 * gap) if round(100 * gap, 1) > 0 else
               "does %s worse than Black" % _pts(100 * gap) if round(100 * gap, 1) < 0 else "does no better than Black")
        detail = ("%s%s White %s, when White's first-move edge is usually worth about %d. That leaves "
                  "about %d points to win back with White." % (scores, allowing, rel, natural, round(100 * excess)))
    weak_pct, other_pct = (res["b_pct"], res["a_pct"]) if weak == "Black" else (res["a_pct"], res["b_pct"])
    return _leak(
        "color", "Openings", "Weaker with %s" % weak,
        "%s%%" % weak_pct, "score with %s, vs %s%% with %s" % (weak, other_pct, "White" if weak == "Black" else "Black"),
        detail,
        "Build a simpler repertoire for %s: one reply to 1.e4 and one to 1.d4 that you know to "
        "move 10, with clear plans after that." % weak,
        excess * len(weak_games), len(games),
        viz={"type": "compare", "unit": "%", "items": [
            {"label": "With White", "value": res["a_pct"], "expected": res["a_exp_pct"],
             "tone": "bad" if weak == "White" else "neutral"},
            {"label": "With Black", "value": res["b_pct"], "expected": res["b_exp_pct"],
             "tone": "bad" if weak == "Black" else "neutral"},
        ]},
        stats=res,
    )


def detect_tilt(games: List[Game], ctx: List[Dict]) -> Optional[Dict]:
    after_loss = [g for g, c in zip(games, ctx) if c["prev"] == "loss"]
    after_other = [g for g, c in zip(games, ctx) if c["prev"] in ("win", "draw")]
    if len(after_loss) < MIN_GROUP or len(after_other) < MIN_GROUP:
        return None
    res = _versus(after_loss, after_other)
    if not res or res["z"] > -Z_HABIT or res["delta_pts"] > -4:
        return None
    if res["adjusted"]:
        detail = ("Within the same sitting, you score %s%% in the game right after a loss, where your "
                  "opponents' ratings predict %s%%. After a win or draw you score %s%% against %s%% "
                  "predicted. Allowing for who you played, a loss costs you %s in the next game."
                  % (res["a_pct"], res["a_exp_pct"], res["b_pct"], res["b_exp_pct"], _pts(res["delta_pts"])))
    else:
        detail = ("Within the same sitting, you score %s%% in the game right after a loss and %s%% "
                  "after a win or draw." % (res["a_pct"], res["b_pct"]))
    streak = [g for g, c in zip(games, ctx) if c["loss_run"] >= 2]
    if len(streak) >= 15:
        sr = rate(streak)
        detail += " After two or more losses in a row you score %s%%%s." % (
            sr["score_pct"], " (%s%% predicted)" % sr["expected_pct"]
            if res["adjusted"] and sr["expected_pct"] is not None else "")
    longest = run = 0
    for g, c in zip(games, ctx):
        run = (run if c["pos"] > 1 else 0) + 1 if g.outcome == "loss" else 0
        longest = max(longest, run)
    if longest >= 5:
        detail += " Your longest losing run in one sitting was %d games." % longest
    return _leak(
        "tilt", "Mindset", "Tilting after losses",
        "%s%%" % res["a_pct"], "score in the next game after a loss" + _vs_predicted(res),
        detail,
        "After a loss, stand up for five minutes before queuing again. After two in a row, end the "
        "session. The rating you protect is worth more than one more game.",
        res["points_lost"], len(games),
        viz=_pair_viz(res, "Right after a loss", "After a win or draw"),
        stats=res,
    )


def detect_fatigue(games: List[Game], ctx: List[Dict]) -> Optional[Dict]:
    early = [g for g, c in zip(games, ctx) if c["pos"] <= 3]
    late = [g for g, c in zip(games, ctx) if c["pos"] >= 7]
    if len(late) < MIN_GROUP or len(early) < MIN_GROUP:
        return None
    res = _versus(late, early)
    if not res or res["z"] > -Z_HABIT or res["delta_pts"] > -4:
        return None
    if res["adjusted"]:
        detail = ("From the seventh game of a sitting on (%s games) you score %s%%, where your "
                  "opponents' ratings predict %s%%. In the first three games you score %s%% against "
                  "%s%% predicted. Allowing for who you played, you're %s worse late in a sitting."
                  % (format(res["n_a"], ","), res["a_pct"], res["a_exp_pct"], res["b_pct"],
                     res["b_exp_pct"], _pts(res["delta_pts"])))
    else:
        detail = ("You score %s%% in the first three games of a sitting and %s%% from the seventh game "
                  "on (%s games). Long sessions are costing you."
                  % (res["b_pct"], res["a_pct"], format(len(late), ",")))
    return _leak(
        "fatigue", "Mindset", "Fading in long sessions",
        "%s%%" % res["a_pct"], "score from game 7 of a sitting onward" + _vs_predicted(res),
        detail,
        "Cap sittings at six games. If you want to keep playing, switch to puzzles or review the "
        "games you just played instead.",
        res["points_lost"], len(games),
        viz=_pair_viz(res, "Games 7+ of a sitting", "Games 1-3"),
        stats=res,
    )


def detect_late_night(games: List[Game], ctx: List[Dict]) -> Optional[Dict]:
    night = [g for g, c in zip(games, ctx) if 0 <= c["hour"] < 6]
    rest = [g for g, c in zip(games, ctx) if c["hour"] >= 6]
    if len(night) < MIN_GROUP or len(rest) < MIN_GROUP:
        return None
    res = _versus(night, rest)
    if not res or res["z"] > -Z_HABIT or res["delta_pts"] > -4:
        return None
    if res["adjusted"]:
        detail = ("You played %s games between midnight and 6 am and scored %s%%, where your "
                  "opponents' ratings predict %s%%. The rest of the day you score %s%% against %s%% "
                  "predicted. Allowing for who you played, late nights cost you %s."
                  % (format(len(night), ","), res["a_pct"], res["a_exp_pct"], res["b_pct"],
                     res["b_exp_pct"], _pts(res["delta_pts"])))
    else:
        detail = ("You played %s games between midnight and 6 am and scored %s%%, against %s%% the "
                  "rest of the day." % (format(len(night), ","), res["a_pct"], res["b_pct"]))
    return _leak(
        "late-night", "Mindset", "Late-night games cost you",
        "%s%%" % res["a_pct"], "score between midnight and 6 am" + _vs_predicted(res),
        detail,
        "Set a cutoff time and stick to it. Tired calculation is where the one-move blunders "
        "come from.",
        res["points_lost"], len(games),
        viz=_pair_viz(res, "Midnight to 6 am", "Rest of the day"),
        stats=res,
    )


def detect_lower_rated(games: List[Game], ctx: List[Dict]) -> Optional[Dict]:
    rated = [g for g in games if g.expected is not None]
    lower = [g for g in rated if g.rating_gap <= -100]
    others = [g for g in rated if g.rating_gap > -100]
    if len(lower) < MIN_GROUP or len(others) < MIN_GROUP:
        return None
    res = compare([g.score - g.expected for g in lower], [g.score - g.expected for g in others])
    actual = sum(g.score for g in lower) / len(lower)
    expected = sum(g.expected for g in lower) / len(lower)
    if not res or res["z"] > -Z_HABIT or actual - expected > -0.04:
        return None
    losses = sorted([g for g in lower if g.outcome == "loss"], key=lambda g: g.rating_gap)[:4]
    return _leak(
        "lower-rated", "Mindset", "Dropping points to lower-rated players",
        "%s%%" % round(100 * actual, 1), "vs %s%% expected against lower-rated opponents" % round(100 * expected, 1),
        "Against opponents rated 100+ below you (%d games), the rating gap says you should score "
        "%s%%. You score %s%%, so you're giving away %s points per 10 games to weaker players."
        % (len(lower), round(100 * expected, 1), round(100 * actual, 1), round(10 * (expected - actual), 1)),
        "Weaker opponents win when the game gets wild. Keep it simple, don't force attacks, and "
        "wait for their mistakes. They'll come.",
        (expected - actual) * len(lower), len(games), losses,
        lambda g: "Lost to a player %d below you" % -g.rating_gap,
        viz={"type": "compare", "unit": "%", "items": [
            {"label": "Your actual score", "value": round(100 * actual, 1), "tone": "bad"},
            {"label": "Expected from ratings", "value": round(100 * expected, 1), "tone": "neutral"},
        ]},
        stats=res,
    )


DETECTORS = [detect_clock, detect_stalemates, detect_thrown_wins,
             detect_tilt, detect_fatigue, detect_late_night, detect_lower_rated]


# --------------------------------------------------------------------------- strengths

def find_strengths(games: List[Game], ctx: List[Dict], tests, leak_ids) -> List[Dict]:
    out: List[Dict] = []
    good = [t for t in tests if _strong_opening(t[3])]
    good.sort(key=lambda t: t[3]["points_lost"])  # most points gained first
    for color, fam, inside, res in good[:2]:
        r = rate(inside)
        if res["adjusted"]:
            detail = ("%d-%d-%d, scoring %s%% where your opponents' ratings predict %s%%. Allowing for "
                      "who you played, that's %s better than your other %s openings. Keep playing it."
                      % (r["win"], r["draw"], r["loss"], res["a_pct"], res["a_exp_pct"],
                         _pts(res["delta_pts"]), color))
        else:
            detail = ("%d-%d-%d, which is %s above your other %s openings. Keep playing it."
                      % (r["win"], r["draw"], r["loss"], _pts(res["delta_pts"]), color))
        out.append({
            "id": "opening-strength-%s" % fam.lower().replace(" ", "-").replace("'", ""),
            "title": "The %s as %s" % (fam, color.title()),
            "headline": "%s%%" % res["a_pct"],
            "headline_label": "over %d games" % r["games"],
            "detail": detail,
        })

    reached = [g for g in games if g.reached_winning and not g.delivered_stalemate]
    if "thrown-wins" not in leak_ids and len(reached) >= 15:
        conv = sum(1 for g in reached if g.outcome == "win") / len(reached)
        if conv >= 0.85:
            out.append({"id": "conversion", "title": "You close out won games",
                        "headline": _pct(conv), "headline_label": "conversion when up a piece",
                        "detail": "When you get a piece ahead you almost always finish the job. "
                                  "That's a skill many players at every level lack."})

    losses = [g for g in games if g.outcome == "loss" and g.time_class != "daily"]
    if "clock" not in leak_ids and len(losses) >= 20:
        share = sum(1 for g in losses if g.termination == "timeout") / len(losses)
        if share <= 0.08:
            out.append({"id": "clock-strength", "title": "Your clock is under control",
                        "headline": _pct(share), "headline_label": "of losses on time",
                        "detail": "You rarely lose on time. Your losses come from the board, not "
                                  "the clock, so you can study positions rather than speed."})

    rated = [g for g in games if g.expected is not None]
    higher = [g for g in rated if g.rating_gap >= 100]
    if len(higher) >= 20:
        res = one_sample([g.score - g.expected for g in higher])
        if res and res["z"] >= Z_CRIT and res["mean"] >= 0.04:
            r = rate(higher)
            out.append({"id": "giant-killer", "title": "You beat stronger players",
                        "headline": "+%d pts" % round(100 * res["mean"]),
                        "headline_label": "above expectation vs higher-rated opponents",
                        "detail": "Against players rated 100+ above you, you score %s%% when ratings "
                                  "predict %s%%." % (r["score_pct"], r["expected_pct"])})

    if "tilt" not in leak_ids:
        after_loss = [g for g, c in zip(games, ctx) if c["prev"] == "loss"]
        after_other = [g for g, c in zip(games, ctx) if c["prev"] in ("win", "draw")]
        res = _versus(after_loss, after_other)
        if res and len(after_loss) >= 40 and res["delta_pts"] >= -1:
            detail = ("Allowing for your opponents' ratings, you do as well right after a loss as after a "
                      "win or draw. Bouncing back like that is rarer than it sounds." if res["adjusted"] else
                      "You play as well after a loss as after a win (%s%%). Bouncing back like that is "
                      "rarer than it sounds." % res["b_pct"])
            out.append({"id": "no-tilt", "title": "Losses don't rattle you",
                        "headline": "%s%%" % res["a_pct"],
                        "headline_label": "score right after a loss" + _vs_predicted(res),
                        "detail": detail})
    return out[:4]


# --------------------------------------------------------------------------- charts

def _rating_series(games: List[Game]) -> List[Dict]:
    series = []
    for tc in TIME_CLASS_ORDER:
        tg = [g for g in games if g.time_class == tc and g.player_rating]
        if len(tg) < 2:
            continue
        daily: Dict[str, int] = {}
        for g in tg:  # games are sorted by time, so the last one each day wins
            daily[g.end_time.date().isoformat()] = g.player_rating
        series.append({"key": tc, "label": tc.title(), "games": len(tg),
                       "points": [[d, r] for d, r in daily.items()]})
    series.sort(key=lambda s: -s["games"])
    return series


def _bucket(games, ctx, key_fn, order):
    groups = defaultdict(list)
    for g, c in zip(games, ctx):
        k = key_fn(g, c)
        if k is not None:
            groups[k].append(g)
    return [{"key": k, "label": label, **rate(groups[k])} for k, label in order if groups.get(k)]


def build_charts(games: List[Game], ctx: List[Dict], tests) -> Dict:
    charts: Dict = {}
    charts["rating"] = _rating_series(games)
    charts["by_color"] = [{"key": c, "label": c.title(), **rate([g for g in games if g.color == c])}
                          for c in ("white", "black")]
    charts["by_time_class"] = [{"key": tc, "label": tc.title(), **rate([g for g in games if g.time_class == tc])}
                               for tc in TIME_CLASS_ORDER if any(g.time_class == tc for g in games)]

    def length_key(g, c):
        m = g.moves
        return "a" if m < 25 else "b" if m < 40 else "c" if m < 60 else "d"
    charts["by_length"] = _bucket(games, ctx, length_key, [
        ("a", "Under 25 moves"), ("b", "25-39 moves"), ("c", "40-59 moves"), ("d", "60+ moves")])

    ends: Dict[str, List[Dict]] = {}
    for outcome, label in (("win", "wins"), ("loss", "losses"), ("draw", "draws")):
        cnt = Counter(g.termination for g in games if g.outcome == outcome)
        ends[label] = [{"key": k, "label": TERMINATION_LABELS.get(k, k.title()), "count": v}
                       for k, v in cnt.most_common()]
    charts["terminations"] = ends

    flagged = {(t[0], t[1]): t[3] for t in tests}
    openings: Dict[str, List[Dict]] = {}
    for color in ("white", "black"):
        cg = [g for g in games if g.color == color]
        adjust = _rated_enough(cg)
        base = None
        if cg:
            b = rate(cg)
            base = b["score_pct"] - (b["expected_pct"] if adjust and b["expected_pct"] is not None else 0)
        rows = []
        for fam, n in Counter(g.opening for g in cg).most_common(10):
            if n < 3:
                continue
            fg = [g for g in cg if g.opening == fam]
            r = rate(fg)
            own = r["score_pct"] - (r["expected_pct"] if adjust and r["expected_pct"] is not None else 0)
            t = flagged.get((color, fam))
            mark = None
            if t and _weak_opening(t):
                mark = "leak"
            elif t and _strong_opening(t):
                mark = "strength"
            eco = Counter(g.eco for g in fg).most_common(1)[0][0]
            rows.append({"name": fam, "eco": eco, **r,
                         "delta_pts": round(own - base, 1) if base is not None else None,
                         "mark": mark})
        openings[color] = rows
    charts["openings"] = openings
    charts["openings_adjusted"] = _rated_enough(games)

    def session_key(g, c):
        if c["prev"] is None:
            return "first"
        if c["loss_run"] >= 2:
            return "loss2"
        return {"win": "win", "draw": "draw", "loss": "loss"}[c["prev"]]
    charts["after_result"] = _bucket(games, ctx, session_key, [
        ("first", "First game of a sitting"), ("win", "After a win"), ("draw", "After a draw"),
        ("loss", "After one loss"), ("loss2", "After 2+ losses in a row")])

    def pos_key(g, c):
        p = c["pos"]
        return "a" if p <= 3 else "b" if p <= 6 else "c" if p <= 10 else "d"
    charts["session_position"] = _bucket(games, ctx, pos_key, [
        ("a", "Games 1-3"), ("b", "Games 4-6"), ("c", "Games 7-10"), ("d", "Game 11+")])

    def hour_key(g, c):
        h = c["hour"]
        return "a" if h < 6 else "b" if h < 12 else "c" if h < 18 else "d"
    charts["time_of_day"] = _bucket(games, ctx, hour_key, [
        ("a", "Midnight-6 am"), ("b", "6 am-noon"), ("c", "Noon-6 pm"), ("d", "6 pm-midnight")])

    def opp_key(g, c):
        gap = g.rating_gap
        if gap is None:
            return None
        return "a" if gap <= -100 else "c" if gap >= 100 else "b"
    charts["opponents"] = _bucket(games, ctx, opp_key, [
        ("a", "Rated 100+ below you"), ("b", "Within 100 of you"), ("c", "Rated 100+ above you")])

    clock_rows = []
    for tc in TIME_CLASS_ORDER:
        tg = [g for g in games if g.time_class == tc and g.time_trouble is not None]
        if len(tg) < 10:
            continue
        tt = [g for g in tg if g.time_trouble]
        calm = [g for g in tg if not g.time_trouble]
        line = time_trouble_line(tg[-1].base_seconds)
        clock_rows.append({
            "key": tc, "label": tc.title(), "games": len(tg),
            "line_seconds": round(line) if line else None,
            "time_trouble_pct": round(100 * len(tt) / len(tg), 1),
            "score_time_trouble": rate(tt)["score_pct"],
            "score_calm": rate(calm)["score_pct"],
        })
    charts["clock"] = clock_rows
    return charts


# --------------------------------------------------------------------------- report

def _summary(games: List[Game]) -> Dict:
    s = rate(games)
    classes = []
    for tc in TIME_CLASS_ORDER:
        tg = [g for g in games if g.time_class == tc]
        if not tg:
            continue
        ratings = [g.player_rating for g in tg if g.player_rating]
        classes.append({
            "key": tc, "label": tc.title(), **rate(tg),
            "rating_start": ratings[0] if ratings else None,
            "rating_end": ratings[-1] if ratings else None,
            "rating_peak": max(ratings) if ratings else None,
            "rating_change": ratings[-1] - ratings[0] if len(ratings) > 1 else 0,
        })
    classes.sort(key=lambda c: -c["games"])
    acc = [g.accuracy for g in games if g.accuracy is not None]
    resid = [g.score - g.expected for g in games if g.expected is not None]
    s.update({
        "time_classes": classes,
        "main_time_class": classes[0]["key"] if classes else None,
        "avg_accuracy": round(sum(acc) / len(acc), 1) if len(acc) >= 10 else None,
        "accuracy_games": len(acc),
        "vs_expected_pts": round(100 * sum(resid) / len(resid), 1) if resid else None,
        "first_date": games[0].end_time.date().isoformat(),
        "last_date": games[-1].end_time.date().isoformat(),
    })
    return s


def _safe(fn, *args):
    try:
        return fn(*args)
    except Exception:
        if os.environ.get("CHESS_LEAKS_STRICT") == "1":
            raise
        log.exception("detector %s failed; skipping it", getattr(fn, "__name__", fn))
        return None


def build_report(games: List[Game], *, username: str, site: str, months: int, tz_name: str = "UTC",
                 profile: Optional[Dict] = None, fetched: Optional[int] = None,
                 skipped: Optional[Dict[str, int]] = None, demo: bool = False) -> Dict:
    if not games:
        raise ValueError("no games to analyze")
    games = sorted(games, key=lambda g: g.end_time)
    tz = _tz(tz_name)
    ctx = session_context(games, tz)
    tests = opening_tests(games)

    leaks: List[Dict] = []
    for fn in DETECTORS:
        found = _safe(fn, games, ctx)
        if found:
            leaks.append(found)
    opening_leaks = _safe(detect_openings, games, ctx, tests) or []
    leaks.extend(opening_leaks)
    explained = [(t[0], t[1]) for t in tests if _weak_opening(t[3]) or _strong_opening(t[3])]
    color = _safe(detect_color, games, ctx, explained)
    if color:
        leaks.append(color)
    leaks.sort(key=lambda l: (SEVERITY_RANK[l["severity"]], -l["points_lost"]))
    strengths = _safe(find_strengths, games, ctx, tests, {l["id"] for l in leaks}) or []

    warnings = []
    if len(games) < 60:
        warnings.append("Only %d games in this period. Patterns need more games to be trusted; "
                        "try a longer period." % len(games))
    profile = profile or {}
    return {
        "meta": {
            "username": profile.get("username") or username,
            "site": site,
            "site_label": {"chesscom": "Chess.com", "lichess": "Lichess", "demo": "Demo"}.get(site, site),
            "profile_url": profile.get("url"),
            "avatar": profile.get("avatar"),
            "title": profile.get("title"),
            "months": months,
            "tz": tz_name,
            "generated_at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
            "games_fetched": fetched if fetched is not None else len(games),
            "games_analyzed": len(games),
            "skipped": skipped or {},
            "demo": demo,
            "warnings": warnings,
            "version": __version__,
        },
        "summary": _summary(games),
        "leaks": leaks,
        "strengths": strengths,
        "charts": _safe(build_charts, games, ctx, tests) or {},
        "method": {
            "winning_edge": WINNING_EDGE,
            "session_gap_minutes": int(SESSION_GAP.total_seconds() // 60),
            "z_crit": Z_HABIT,
            "opening_tests": len(tests),
            "opening_fdr": OPENING_FDR,
            "min_group": MIN_GROUP,
            "rating_adjusted": _rated_enough(games),
        },
    }
