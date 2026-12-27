"""What the CLI and the web server call: download the games, then hand off to the pipeline."""
from __future__ import annotations

import threading
import time
from typing import Dict, Tuple

from . import fetch
from .pipeline import (MAX_ANALYZED, SITES, USERNAME_RE, AnalysisError, Progress,  # noqa: F401
                       _noop, build, parse_games, validate)

REPORT_TTL = 10 * 60        # seconds an identical request reuses the last report

_cache: Dict[tuple, Tuple[float, Dict]] = {}
_cache_lock = threading.Lock()


def run(site: str, username: str, months: int = 6, tz: str = "UTC", max_games: int = 1500,
        progress: Progress = _noop, use_cache: bool = True) -> Dict:
    site, username, months = validate(site, username, months)
    key = (site, username.lower(), months, tz, max_games)
    if use_cache:
        with _cache_lock:
            hit = _cache.get(key)
        if hit and time.time() - hit[0] < REPORT_TTL:
            progress("done", "Loaded a fresh report from cache", 1.0)
            return hit[1]

    try:
        if site == "chesscom":
            raw, profile = fetch.fetch_chesscom(username, months, progress)
        else:
            raw, profile = fetch.fetch_lichess(username, months, max_games, progress)
    except fetch.FetchError as exc:
        raise AnalysisError(str(exc), exc.status_code) from exc

    report = build(raw, profile, site, username, months, tz, progress)
    with _cache_lock:
        _cache[key] = (time.time(), report)
    return report
