import json
import random

import pytest
import requests
from fastapi.testclient import TestClient

from chess_leaks import fetch, service
from chess_leaks.api import app
from chess_leaks.cache import DiskCache
from fixtures import FRENCH, QUEEN_UP_SAN, SHORT_SAN, STALEMATE_SAN, chesscom_game, lichess_game

client = TestClient(app)


def fake_archive(n: int = 160, seed: int = 4):
    """A plausible month of Chess.com games for user 'tester'."""
    rng = random.Random(seed)
    games = []
    for i in range(n):
        color = rng.choice(["white", "black"])
        kind = rng.random()
        if kind < 0.40:
            g = chesscom_game(SHORT_SAN, my_color=color, my_result="win", opp_result="resigned", game_id=i)
        elif kind < 0.62:
            g = chesscom_game(QUEEN_UP_SAN, my_color="white", my_result="timeout", opp_result="win", game_id=i)
        elif kind < 0.70:
            g = chesscom_game(STALEMATE_SAN, my_color="white", my_result="stalemate", opp_result="stalemate", game_id=i)
        else:
            g = chesscom_game(SHORT_SAN, my_color=color, my_result="resigned", opp_result="win", game_id=i,
                              eco_url=FRENCH)
        g["end_time"] = 1793000000 + i * 900
        games.append(g)
    games.append(chesscom_game(SHORT_SAN, rules="chess960", game_id=999))
    return games


@pytest.fixture(autouse=True)
def fresh_cache():
    service._cache.clear()
    yield
    service._cache.clear()


@pytest.fixture
def fake_chesscom(monkeypatch):
    def fetcher(username, months, progress=None, **kw):
        if username.lower() == "nobody":
            raise fetch.UserNotFound("Chess.com has no player with that username.")
        if username.lower() == "flaky":
            raise fetch.FetchError("Chess.com returned an error (HTTP 503). Try again in a moment.")
        if progress:
            progress("fetch", "Nov 2026: 161 games", 1.0)
        return fake_archive(), {"username": "Tester", "url": "https://www.chess.com/member/tester"}
    monkeypatch.setattr(fetch, "fetch_chesscom", fetcher)


def test_health_and_index():
    assert client.get("/api/health").json()["status"] == "ok"
    page = client.get("/")
    assert page.status_code == 200 and "Chess Leak Detector" in page.text
    assert client.get("/app.js").status_code == 200
    assert client.get("/fonts/literata.woff2").status_code == 200
    assert 'property="og:image"' in page.text and "Not affiliated" in page.text
    for path in ("/privacy.html", "/licenses.txt", "/og-image.png", "/apple-touch-icon.png"):
        assert client.get(path).status_code == 200, path


def test_lichess_rate_limits_are_not_retried_quickly():
    # Lichess asks for a full minute's wait after a 429; Chess.com retries are fine.
    assert 429 not in fetch._session(retry_rate_limits=False).adapters["https://"].max_retries.status_forcelist
    assert 429 in fetch._session().adapters["https://"].max_retries.status_forcelist


def test_demo_endpoint():
    r = client.get("/api/demo")
    assert r.status_code == 200
    body = r.json()
    assert body["meta"]["demo"] is True and body["leaks"]


def test_analyze_end_to_end(fake_chesscom):
    r = client.get("/api/analyze", params={"username": "tester", "months": 1, "tz": "America/New_York"})
    assert r.status_code == 200, r.text
    rep = r.json()
    assert rep["meta"]["username"] == "Tester" and rep["meta"]["site"] == "chesscom"
    assert rep["meta"]["skipped"] == {"variant": 1}
    assert rep["meta"]["games_analyzed"] == 160
    ids = {l["id"] for l in rep["leaks"]}
    assert "clock" in ids and "stalemate" in ids
    clock = next(l for l in rep["leaks"] if l["id"] == "clock")
    assert all(ev["url"].startswith("https://www.chess.com/game/") for ev in clock["evidence"])


def test_analyze_errors(fake_chesscom):
    r = client.get("/api/analyze", params={"username": "nobody"})
    assert r.status_code == 404 and "no player" in r.json()["error"]
    r = client.get("/api/analyze", params={"username": "flaky"})
    assert r.status_code == 502 and "HTTP 503" in r.json()["error"]
    assert client.get("/api/analyze", params={"username": "bad name!"}).status_code == 400
    assert client.get("/api/analyze", params={"username": "tester", "site": "fics"}).status_code == 400
    assert client.get("/api/analyze", params={"username": "tester", "months": 0}).status_code == 422


def test_stream_sends_progress_then_result(fake_chesscom):
    with client.stream("GET", "/api/analyze/stream", params={"username": "tester", "months": 1}) as r:
        assert r.headers["content-type"].startswith("text/event-stream")
        text = "".join(r.iter_text())
    events = [block.split("\n")[0][len("event: "):] for block in text.split("\n\n") if block.startswith("event: ")]
    assert events[0] == "progress" and events[-1] == "result"
    assert {"progress", "result"} == set(events)
    result = [b for b in text.split("\n\n") if b.startswith("event: result")][0]
    assert json.loads(result.split("data: ", 1)[1])["meta"]["games_analyzed"] == 160


def test_stream_reports_failures(fake_chesscom):
    with client.stream("GET", "/api/analyze/stream", params={"username": "nobody"}) as r:
        text = "".join(r.iter_text())
    assert "event: failure" in text and "no player" in text


# ------------------------------------------------------------------ fetch layer, no network

class FakeResponse:
    def __init__(self, status=200, payload=None, lines=None):
        self.status_code = status
        self._payload = payload
        self._lines = lines or []

    def json(self):
        return self._payload

    def iter_lines(self):
        return iter(self._lines)

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return False


class FakeSession:
    def __init__(self, routes):
        self.routes = routes
        self.calls = []

    def get(self, url, params=None, **kw):
        self.calls.append(url)
        for key, value in self.routes.items():
            if key in url:
                if isinstance(value, Exception):
                    raise value
                return value
        return FakeResponse(404)


def test_fetch_chesscom_picks_months_in_window(tmp_path, monkeypatch):
    from datetime import datetime, timezone
    now = datetime.now(timezone.utc)
    this_month = "%d/%02d" % (now.year, now.month)
    base = "https://api.chess.com/pub/player/tester/games/"
    session = FakeSession({
        "/games/archives": FakeResponse(payload={"archives": [base + "2001/01", base + this_month]}),
        "/games/" + this_month: FakeResponse(payload={"games": [{"a": 1}, {"b": 2}]}),
        "/player/tester": FakeResponse(payload={"username": "Tester", "avatar": "https://x/a.png"}),
    })
    seen = []
    games, profile = fetch.fetch_chesscom("tester", months=1, progress=lambda *a: seen.append(a),
                                          cache=DiskCache(tmp_path, enabled=False), session=session)
    assert len(games) == 2 and profile["username"] == "Tester"
    assert not any("2001/01" in c for c in session.calls)
    assert seen[-1][2] == 1.0


def test_fetch_falls_back_to_cache_when_offline(tmp_path, monkeypatch):
    monkeypatch.delenv("CHESS_LEAKS_NO_CACHE", raising=False)
    cache = DiskCache(tmp_path, enabled=True)
    url = "https://api.chess.com/pub/player/tester/games/archives"
    cache.put(url, {"archives": []})
    offline = FakeSession({"api.chess.com": requests.ConnectionError("down")})
    data = fetch._get_json(offline, cache, url, ttl=0, site="Chess.com")
    assert data == {"archives": []}
    with pytest.raises(fetch.FetchError):
        fetch._get_json(offline, DiskCache(tmp_path / "empty", enabled=True), url, ttl=0, site="Chess.com")


def test_fetch_lichess_streams_ndjson(tmp_path):
    rows = [json.dumps(lichess_game(SHORT_SAN, game_id="g%d" % i)).encode() for i in range(3)]
    session = FakeSession({
        "/games/user/": FakeResponse(lines=rows + [b"", b"not json"]),
        "/user/": FakeResponse(payload={"username": "Tester", "title": None}),
    })
    games, profile = fetch.fetch_lichess("Tester", months=1, cache=DiskCache(tmp_path, enabled=False), session=session)
    assert [g["id"] for g in games] == ["g0", "g1", "g2"] and profile["username"] == "Tester"
    missing = FakeSession({"/games/user/": FakeResponse(status=404)})
    with pytest.raises(fetch.UserNotFound):
        fetch.fetch_lichess("ghost", months=1, cache=DiskCache(tmp_path, enabled=False), session=missing)
