"""Entry point for the static site, where this package runs in the visitor's
browser inside Pyodide (CPython compiled to WebAssembly), in a Web Worker.

The worker downloads the games with the browser's own fetch (both sites
allow cross-origin requests), passes them here as JSON, and gets the
finished report back as JSON. Same parser, same detectors, same tests as
the server version.
"""
from __future__ import annotations

import json
from typing import Callable, Optional

from .pipeline import AnalysisError, build, validate

BROWSER_MAX_GAMES = 3000  # keeps very heavy accounts quick on a phone


def analyze(raw_json: str, site: str, username: str, months: int, tz: str = "UTC",
            profile_json: str = "{}", progress: Optional[Callable] = None,
            max_games: int = BROWSER_MAX_GAMES) -> str:
    """Return JSON: {"report": {...}} on success or {"error": "...", "status": n}."""
    def emit(stage: str, message: str, fraction: Optional[float] = None) -> None:
        if progress is not None:
            progress(stage, message, fraction)

    try:
        site, username, months = validate(site, username, months)
        raw = json.loads(raw_json or "[]")
        profile = json.loads(profile_json or "{}")
        report = build(raw, profile, site, username, int(months), tz or "UTC", emit, max_analyzed=max_games)
    except AnalysisError as exc:
        return json.dumps({"error": str(exc), "status": exc.status_code})
    return json.dumps({"report": report})
