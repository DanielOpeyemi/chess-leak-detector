"""A synthetic player for the demo button and the test suite.

Nothing here is a real person or a real game. The generator simulates six
months of sittings for a fictional club player and plants a handful of
known weaknesses (clock trouble, a bad Black opening, tilt, late-night
play...). That gives the UI something realistic to show offline, and gives
the tests a ground truth: the detectors should find what was planted, and
should stay quiet on a version with nothing planted.
"""
from __future__ import annotations

import math
import random
from datetime import date, datetime, timedelta, timezone
from typing import List, Optional, Tuple

from .models import Game
from .parse import WINNING_EDGE, time_trouble_line

try:
    from zoneinfo import ZoneInfo
    _LOCAL = ZoneInfo("America/New_York")
except Exception:  # pragma: no cover
    _LOCAL = timezone.utc

# (family, ECO, share of games, planted effect on expected score)
WHITE_BOOK = [("Italian Game", "C50", 0.32, 0.10), ("London System", "D02", 0.22, 0.0),
              ("Vienna Game", "C25", 0.14, 0.0), ("Queen's Gambit", "D06", 0.12, -0.02),
              ("Scotch Game", "C45", 0.10, 0.0), ("King's Pawn Opening", "C20", 0.10, 0.0)]
BLACK_BOOK = [("Sicilian Defense", "B20", 0.30, 0.0), ("French Defense", "C00", 0.20, -0.22),
              ("Caro-Kann Defense", "B10", 0.20, 0.07), ("Scandinavian Defense", "B01", 0.12, 0.0),
              ("Queen's Gambit Declined", "D30", 0.10, 0.0), ("King's Indian Defense", "E60", 0.08, 0.0)]
TIME_CLASSES = [("blitz", 180, 0.60, 1180, 0.45), ("bullet", 60, 0.25, 1040, -0.10), ("rapid", 600, 0.15, 1290, 0.20)]
DURATION_MIN = {"bullet": 2.5, "blitz": 7.0, "rapid": 18.0}


def _elo(a: float, b: float) -> float:
    return 1.0 / (1.0 + 10 ** ((b - a) / 400.0))


def _pick(rng: random.Random, items, weight_index: int):
    r, acc = rng.random() * sum(i[weight_index] for i in items), 0.0
    for item in items:
        acc += item[weight_index]
        if r <= acc:
            return item
    return items[-1]


def _choice(rng: random.Random, weighted: List[Tuple[str, float]]) -> str:
    r, acc = rng.random() * sum(w for _, w in weighted), 0.0
    for key, w in weighted:
        acc += w
        if r <= acc:
            return key
    return weighted[-1][0]


def generate(seed: int = 7, days: int = 182, planted: bool = True,
             today: Optional[date] = None) -> List[Game]:
    rng = random.Random(seed)
    today = today or datetime.now(timezone.utc).date()
    start_day = today - timedelta(days=days)
    skill = {tc: base for tc, _, _, base, _ in TIME_CLASSES}
    rating = dict(skill)
    games: List[Game] = []
    serial = 0
    cursor: Optional[datetime] = None  # sittings never overlap

    for d in range(days):
        day = start_day + timedelta(days=d)
        n_sessions = _choice(rng, [("0", 0.28), ("1", 0.52), ("2", 0.20)])
        for _ in range(int(n_sessions)):
            hour = int(_choice(rng, [("16", 0.10), ("18", 0.12), ("20", 0.24), ("21", 0.16),
                                     ("22", 0.12), ("0", 0.14), ("1", 0.12)]))
            local = datetime(day.year, day.month, day.day, hour, rng.randint(0, 59), tzinfo=_LOCAL)
            if hour < 6:
                local += timedelta(days=1)  # "late night" belongs to the night after this day
            if cursor and local < cursor + timedelta(minutes=65):
                local = cursor + timedelta(minutes=65)
            clock_time = local
            tc, base, _, _, _ = _pick(rng, TIME_CLASSES, 2)
            length = min(14, 1 + int(rng.expovariate(1 / 4.0)))
            prev, loss_run = None, 0
            for pos in range(1, length + 1):
                serial += 1
                for k, _, _, b0, slope in TIME_CLASSES:  # slow, steady improvement in skill
                    skill[k] = b0 + slope * d + rng.gauss(0, 4)
                color = "white" if rng.random() < 0.5 else "black"
                fam, eco, _, effect = _pick(rng, WHITE_BOOK if color == "white" else BLACK_BOOK, 2)
                opp = int(rating[tc] + rng.gauss(0, 75))
                line = time_trouble_line(base)
                tt = rng.random() < {"bullet": 0.45, "blitz": 0.30, "rapid": 0.15}[tc]

                p = _elo(skill[tc], opp) + (0.02 if color == "white" else -0.02)
                if planted:
                    p += effect
                    if prev == "loss":
                        p -= 0.15 if loss_run >= 2 else 0.10
                    if local.hour < 6:
                        p -= 0.10
                    if opp <= rating[tc] - 100:
                        p -= 0.08
                    if tt:
                        p -= 0.06
                p = min(max(p, 0.03), 0.97)
                u = rng.random()
                outcome = "win" if u < p - 0.035 else "draw" if u < p + 0.035 else "loss"

                if outcome == "win":
                    term = _choice(rng, [("resignation", 0.55), ("checkmate", 0.27), ("timeout", 0.15), ("abandonment", 0.03)])
                elif outcome == "loss":
                    flag = (0.42 if tc == "bullet" else 0.30) if planted else 0.10
                    term = _choice(rng, [("timeout", flag), ("resignation", 0.45), ("checkmate", 0.22), ("abandonment", 0.03)])
                else:
                    term = _choice(rng, [("repetition", 0.30), ("agreement", 0.15), ("insufficient", 0.20),
                                         ("timeout_vs_insufficient", 0.12), ("stalemate", 0.18), ("50move", 0.05)])

                delivered = term == "stalemate" and rng.random() < (0.6 if planted else 0.1)
                if outcome == "win":
                    reached = rng.random() < 0.88
                    final = rng.randint(3, 9) if term == "resignation" else rng.randint(-1, 8)
                elif outcome == "loss":
                    reached = rng.random() < (0.14 if planted else 0.05)
                    if term == "timeout":
                        final = rng.randint(-1, 4) if rng.random() < (0.55 if planted else 0.25) else rng.randint(-6, -1)
                    elif term == "resignation":
                        final = rng.randint(-9, -3)
                    else:
                        final = rng.randint(-4, 3)
                else:
                    reached = delivered or rng.random() < (0.30 if planted else 0.12)
                    final = rng.randint(5, 9) if delivered else rng.randint(-1, 1)
                max_adv = rng.randint(WINNING_EDGE, 9) if reached else rng.randint(0, WINNING_EDGE - 1)

                plies = {"timeout": rng.randint(70, 150), "checkmate": rng.randint(30, 90),
                         "resignation": rng.randint(40, 100)}.get(term, rng.randint(55, 150))
                if term == "timeout" and outcome == "loss":
                    min_clock = 0.0
                elif tt:
                    min_clock = round(rng.uniform(0.5, line * 0.95), 1)
                else:
                    min_clock = round(rng.uniform(line * 1.05, base * 0.6), 1)

                clock_time += timedelta(minutes=DURATION_MIN[tc] + rng.uniform(0.3, 1.5))
                end_local = cursor = clock_time
                acc = None
                if rng.random() < 0.7:
                    mu = {"win": 76, "draw": 70, "loss": 61}[outcome]
                    acc = round(min(99.0, max(20.0, rng.gauss(mu, 9))), 1)

                games.append(Game(
                    site="demo", game_id="demo-%05d" % serial, url="", color=color, outcome=outcome,
                    termination=term, time_class=tc, time_control=str(base), base_seconds=base,
                    increment=0, rated=True, end_time=end_local.astimezone(timezone.utc),
                    player_rating=int(round(rating[tc])), opp_rating=opp,
                    opp_name="Opponent #%04d" % rng.randint(1, 9999), eco=eco, opening=fam,
                    opening_full=fam, plies=plies, accuracy=acc, min_clock=min_clock,
                    end_clock=min_clock, time_trouble=min_clock < line, max_adv=max_adv,
                    reached_winning=reached, final_material=final,
                    delivered_stalemate=delivered, got_stalemated=term == "stalemate" and not delivered,
                ))
                score = {"win": 1.0, "draw": 0.5, "loss": 0.0}[outcome]
                rating[tc] += 10 * (score - _elo(rating[tc], opp))
                loss_run = loss_run + 1 if outcome == "loss" else 0
                prev = outcome
    games.sort(key=lambda g: g.end_time)
    return games


DEMO_TODAY = date(2026, 12, 1)  # fixed, so the demo reads the same on every run


def demo_report(tz_name: str = "America/New_York") -> dict:
    from .analyze import build_report
    games = generate(today=DEMO_TODAY)
    return build_report(
        games, username="demo-player", site="demo", months=6, tz_name=tz_name,
        profile={"username": "demo-player"}, demo=True,
    )
