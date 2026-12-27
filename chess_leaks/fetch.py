"""Download a player's games from the Chess.com and Lichess public APIs.

Neither API needs a key. Chess.com serves one JSON archive per month;
Lichess streams newline-delimited JSON. Both fetchers report progress
through a callback so the web UI can show what's happening live.
"""
from __future__ import annotations

import json
import logging
import os
from datetime import datetime, timezone
from typing import Callable, Dict, List, Optional, Tuple

import requests
from requests.adapters import HTTPAdapter
from urllib3.util.retry import Retry

from . import __version__
from .cache import DiskCache

log = logging.getLogger(__name__)

USER_AGENT = os.environ.get(
    "CHESS_LEAKS_USER_AGENT",
    "chess-leaks/%s (open-source game analytics; python-requests)" % __version__,
)
CHESSCOM_API = "https://api.chess.com/pub"
LICHESS_API = "https://lichess.org/api"
LIVE_TTL = 10 * 60          # seconds to reuse data that can still change
PROFILE_TTL = 24 * 3600

Progress = Callable[[str, str, Optional[float]], None]


def _noop(stage: str, message: str, fraction: Optional[float] = None) -> None:
    pass


class FetchError(Exception):
    """An upstream problem we can explain to the user."""

    status_code = 502

    def __init__(self, message: str, status_code: Optional[int] = None):
        super().__init__(message)
        if status_code:
            self.status_code = status_code


class UserNotFound(FetchError):
    status_code = 404


def _session(retry_rate_limits: bool = True) -> requests.Session:
    # Lichess asks clients to wait a full minute after a 429, so its session doesn't retry them.
    statuses = (429, 500, 502, 503, 504) if retry_rate_limits else (500, 502, 503, 504)
    retry = Retry(total=3, backoff_factor=0.8, status_forcelist=statuses,
                  allowed_methods=("GET",), respect_retry_after_header=True, raise_on_status=False)
    s = requests.Session()
    s.mount("https://", HTTPAdapter(max_retries=retry))
    s.headers.update({"User-Agent": USER_AGENT})
    return s


def window_start(months: int, now: Optional[datetime] = None) -> Tuple[int, int]:
    """(year, month) of the first month in a window that ends this month."""
    now = now or datetime.now(timezone.utc)
    index = now.year * 12 + (now.month - 1) - (months - 1)
    return index // 12, index % 12 + 1


def _get_json(session: requests.Session, cache: DiskCache, url: str, ttl: Optional[float],
              site: str, params: Optional[dict] = None) -> dict:
    key = url + ("?" + json.dumps(params, sort_keys=True) if params else "")
    hit = cache.get(key)
    if hit and (ttl is None or hit[1] < ttl):
        return hit[0]
    try:
        resp = session.get(url, params=params, timeout=(10, 30))
    except requests.RequestException as exc:
        if hit:
            log.warning("network error on %s, using cached copy", url)
            return hit[0]
        raise FetchError("Couldn't reach %s. Check your internet connection and try again." % site) from exc
    if resp.status_code == 404:
        raise UserNotFound("%s has no player with that username." % site)
    if resp.status_code != 200:
        if hit:
            return hit[0]
        if resp.status_code == 429:
            raise FetchError("%s is rate-limiting requests right now. Wait a minute and try again." % site, 429)
        raise FetchError("%s returned an error (HTTP %d). Try again in a moment." % (site, resp.status_code))
    try:
        data = resp.json()
    except ValueError as exc:
        raise FetchError("%s sent a response we couldn't read." % site) from exc
    cache.put(key, data)
    return data


def fetch_chesscom(username: str, months: int = 6, progress: Progress = _noop,
                   cache: Optional[DiskCache] = None,
                   session: Optional[requests.Session] = None) -> Tuple[List[dict], Dict]:
    """Return (raw game dicts, profile) for the last `months` calendar months."""
    cache = cache or DiskCache()
    session = session or _session()
    user = username.strip().lower()
    progress("fetch", "Looking up %s on Chess.com" % username, 0.0)
    archives = _get_json(session, cache, "%s/player/%s/games/archives" % (CHESSCOM_API, user),
                         LIVE_TTL, "Chess.com").get("archives", [])

    first = window_start(months)
    now = datetime.now(timezone.utc)
    current = (now.year, now.month)
    wanted = []
    for url in archives:
        try:
            year, month = int(url.rstrip("/").split("/")[-2]), int(url.rstrip("/").split("/")[-1])
        except (ValueError, IndexError):
            continue
        if (year, month) >= first:
            wanted.append((year, month, url))

    games: List[dict] = []
    for i, (year, month, url) in enumerate(wanted):
        ttl = LIVE_TTL if (year, month) == current else None
        data = _get_json(session, cache, url, ttl, "Chess.com")
        batch = data.get("games", [])
        games.extend(batch)
        label = datetime(year, month, 1).strftime("%b %Y")
        progress("fetch", "%s: %d games" % (label, len(batch)), (i + 1) / max(len(wanted), 1))

    profile: Dict = {}
    try:
        p = _get_json(session, cache, "%s/player/%s" % (CHESSCOM_API, user), PROFILE_TTL, "Chess.com")
        profile = {
            "username": p.get("username") or username,
            "name": p.get("name"),
            "avatar": p.get("avatar"),
            "url": p.get("url") or "https://www.chess.com/member/%s" % user,
            "title": p.get("title"),
        }
    except FetchError:
        profile = {"username": username, "url": "https://www.chess.com/member/%s" % user}
    return games, profile


def fetch_lichess(username: str, months: int = 6, max_games: int = 1500, progress: Progress = _noop,
                  cache: Optional[DiskCache] = None,
                  session: Optional[requests.Session] = None) -> Tuple[List[dict], Dict]:
    """Return (raw game dicts, profile) from the Lichess game export stream."""
    cache = cache or DiskCache()
    session = session or _session(retry_rate_limits=False)
    user = username.strip()
    year, month = window_start(months)
    since_ms = int(datetime(year, month, 1, tzinfo=timezone.utc).timestamp() * 1000)
    url = "%s/games/user/%s" % (LICHESS_API, user)
    params = {"since": since_ms, "max": max_games, "clocks": "true", "opening": "true",
              "accuracy": "true", "moves": "true", "finished": "true"}
    key = url + "?" + json.dumps(params, sort_keys=True)

    hit = cache.get(key)
    if hit and hit[1] < LIVE_TTL:
        games = hit[0]
        progress("fetch", "Loaded %d games from cache" % len(games), 1.0)
    else:
        progress("fetch", "Streaming games from Lichess", 0.0)
        games = []
        try:
            with session.get(url, params=params, headers={"Accept": "application/x-ndjson"},
                             stream=True, timeout=(10, 90)) as resp:
                if resp.status_code == 404:
                    raise UserNotFound("Lichess has no player with that username.")
                if resp.status_code == 429:
                    raise FetchError("Lichess is rate-limiting requests right now. Wait a minute and try again.", 429)
                if resp.status_code != 200:
                    raise FetchError("Lichess returned an error (HTTP %d). Try again in a moment." % resp.status_code)
                for line in resp.iter_lines():
                    if not line:
                        continue
                    try:
                        games.append(json.loads(line))
                    except ValueError:
                        continue
                    if len(games) % 50 == 0:
                        progress("fetch", "%d games so far" % len(games), min(len(games) / max_games, 0.99))
        except UserNotFound:
            raise
        except (requests.RequestException, FetchError) as exc:
            if hit:
                games = hit[0]
                progress("fetch", "Lichess unavailable, using cached games", 1.0)
            elif isinstance(exc, FetchError):
                raise
            else:
                raise FetchError("Couldn't reach Lichess. Check your internet connection and try again.") from exc
        else:
            cache.put(key, games)
            progress("fetch", "%d games downloaded" % len(games), 1.0)

    profile: Dict = {"username": user, "url": "https://lichess.org/@/%s" % user}
    try:
        p = _get_json(session, cache, "%s/user/%s" % (LICHESS_API, user), PROFILE_TTL, "Lichess")
        profile.update({"username": p.get("username") or user, "title": p.get("title")})
    except FetchError:
        pass
    return games, profile
