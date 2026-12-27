"""The network-free part of an analysis: validate the request, parse raw games,
build the report.

Both front doors use it: the FastAPI server (service.py, which downloads the
games itself) and the static site, where this package runs inside Pyodide in
the visitor's browser and the browser downloads the games (browser.py).
Nothing here may import requests, fastapi or anything else Pyodide lacks.
"""
from __future__ import annotations

import logging
import re
from collections import Counter
from typing import Callable, Dict, List, Optional, Tuple

from . import analyze
from .models import Game
from .parse import SkipGame, from_chesscom, from_lichess

log = logging.getLogger(__name__)

SITES = {"chesscom": "Chess.com", "lichess": "Lichess"}
USERNAME_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9_-]{1,39}$")
MAX_ANALYZED = 4000         # most recent games kept; plenty for stable statistics

Progress = Callable[[str, str, Optional[float]], None]


class AnalysisError(Exception):
    """A problem with the request we can explain to the user."""

    def __init__(self, message: str, status_code: int = 400):
        super().__init__(message)
        self.status_code = status_code


def _noop(stage: str, message: str, fraction: Optional[float] = None) -> None:
    pass


def validate(site: str, username: str, months: int) -> Tuple[str, str, int]:
    site = (site or "").strip().lower().replace(".", "")
    if site not in SITES:
        raise AnalysisError("Pick Chess.com or Lichess.")
    username = (username or "").strip().lstrip("@")
    if not USERNAME_RE.match(username):
        raise AnalysisError("That doesn't look like a valid username.")
    try:
        months = int(months)
    except (TypeError, ValueError):
        raise AnalysisError("Months must be a number.")
    if not 1 <= months <= 24:
        raise AnalysisError("Pick between 1 and 24 months.")
    return site, username, months


def parse_games(raw: List[dict], site: str, username: str,
                progress: Progress = _noop) -> Tuple[List[Game], Dict[str, int]]:
    parser = from_chesscom if site == "chesscom" else from_lichess
    games: List[Game] = []
    skipped: Counter = Counter()
    total = len(raw)
    for i, item in enumerate(raw):
        try:
            games.append(parser(item, username))
        except SkipGame as s:
            skipped[s.reason] += 1
        except Exception:  # one odd game must never sink the whole report
            log.exception("could not parse a %s game", site)
            skipped["unreadable"] += 1
        if i % 150 == 0 or i == total - 1:
            progress("parse", "Replayed %d of %d games" % (i + 1, total), (i + 1) / max(total, 1))
    return games, dict(skipped)


def build(raw: List[dict], profile: Dict, site: str, username: str, months: int, tz: str = "UTC",
          progress: Progress = _noop, max_analyzed: int = MAX_ANALYZED) -> Dict:
    """Raw API games in, finished report out."""
    if not raw:
        raise AnalysisError("No games found for %s on %s in the last %d month%s. Try a longer period."
                            % (username, SITES[site], months, "" if months == 1 else "s"), 404)
    games, skipped = parse_games(raw, site, profile.get("username") or username, progress)
    if not games:
        raise AnalysisError("Found %d games, but none were standard chess we can analyze." % len(raw), 422)
    games.sort(key=lambda g: g.end_time)
    if len(games) > max_analyzed:
        skipped["older than the newest %d" % max_analyzed] = len(games) - max_analyzed
        games = games[-max_analyzed:]

    progress("analyze", "Looking for leaks in %d games" % len(games), None)
    report = analyze.build_report(games, username=username, site=site, months=months, tz_name=tz,
                                  profile=profile, fetched=len(raw), skipped=skipped)
    progress("done", "Report ready", 1.0)
    return report
