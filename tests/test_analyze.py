import json
from collections import Counter
from datetime import datetime, timedelta, timezone

import pytest

from chess_leaks.analyze import build_report, session_context
from chess_leaks.demo import demo_report, generate
from chess_leaks.models import Game
from chess_leaks.stats import benjamini_hochberg, compare

BEHAVIORAL = {"tilt", "fatigue", "late-night", "lower-rated", "color"}


def test_demo_report_finds_what_was_planted():
    report = demo_report()
    ids = {leak["id"] for leak in report["leaks"]}
    assert {"clock", "thrown-wins", "late-night", "tilt", "stalemate"} <= ids
    assert "opening-black-french-defense" in ids
    assert "color" not in ids  # the French explains the Black gap; it isn't reported twice
    assert any(s["id"].startswith("opening-strength-italian") for s in report["strengths"])


def test_no_false_alarms_on_a_player_with_nothing_planted():
    behavioral, openings = Counter(), 0
    for seed in range(1, 13):
        report = build_report(generate(seed=seed, planted=False), username="x", site="demo",
                              months=6, tz_name="America/New_York")
        for leak in report["leaks"]:
            if leak["id"] in BEHAVIORAL:
                behavioral[leak["id"]] += 1
            if leak["id"].startswith("opening-"):
                openings += 1
    assert sum(behavioral.values()) == 0, behavioral
    assert openings <= 1


def test_report_shape_and_ordering():
    report = demo_report()
    json.dumps(report)  # fully JSON-serializable
    rank = {"high": 0, "medium": 1, "low": 2}
    keys = [(rank[l["severity"]], -l["points_lost"]) for l in report["leaks"]]
    assert keys == sorted(keys)
    for leak in report["leaks"]:
        assert set(leak) >= {"id", "severity", "title", "headline", "headline_label", "detail",
                             "advice", "points_lost", "evidence", "viz"}
        assert leak["points_lost"] >= 0
    charts = report["charts"]
    for key in ("rating", "by_color", "by_time_class", "terminations", "openings", "after_result",
                "session_position", "time_of_day", "opponents", "by_length", "clock"):
        assert key in charts, key
    s = report["summary"]
    assert s["win"] + s["draw"] + s["loss"] == s["games"] == report["meta"]["games_analyzed"]


def _game(minute: int, outcome: str, tc: str = "blitz") -> Game:
    return Game(site="demo", game_id=str(minute), url="", color="white", outcome=outcome,
                termination="resignation", time_class=tc, time_control="180", base_seconds=180,
                increment=0, rated=True,
                end_time=datetime(2026, 11, 1, 22, 0, tzinfo=timezone.utc) + timedelta(minutes=minute),
                player_rating=1200, opp_rating=1200, opp_name="o", eco="C50", opening="Italian Game",
                opening_full="Italian Game", plies=60)


def test_sessions_split_on_long_gaps_and_track_losing_runs():
    games = [_game(0, "loss"), _game(8, "loss"), _game(16, "win"), _game(200, "loss"), _game(210, "draw")]
    ctx = session_context(games, timezone.utc)
    assert [c["pos"] for c in ctx] == [1, 2, 3, 1, 2]
    assert [c["prev"] for c in ctx] == [None, "loss", "loss", None, "loss"]
    assert [c["loss_run"] for c in ctx] == [0, 1, 2, 0, 1]
    assert ctx[0]["hour"] == 22


def test_compare_and_fdr():
    res = compare([0.0] * 30 + [1.0] * 10, [1.0] * 30 + [0.0] * 10)
    assert res["delta_pts"] == -50.0 and res["z"] < -4 and res["points_lost"] == 20.0
    assert benjamini_hochberg([0.001, 0.2, 0.03, 0.5], q=0.10) == [True, False, True, False]
    assert benjamini_hochberg([0.01, 0.02, 0.03, 0.04], q=0.10) == [True, True, True, True]


def test_small_samples_raise_a_warning_not_findings():
    games = generate(seed=3, days=10)
    report = build_report(games, username="x", site="demo", months=1)
    assert report["meta"]["warnings"]
    assert not any(l["id"] in BEHAVIORAL for l in report["leaks"])


def test_empty_input_is_rejected():
    with pytest.raises(ValueError):
        build_report([], username="x", site="demo", months=1)


def _rated_game(i: int, start: datetime, opp_gap: int, rng, opening: str = "Italian Game",
                p_shift: float = 0.0) -> Game:
    """A blitz game against an opponent `opp_gap` points away, its result drawn
    from the Elo prediction (moved by `p_shift` to plant a real effect)."""
    me = 2000
    p = 1.0 / (1.0 + 10 ** (opp_gap / 400.0)) + p_shift
    u = rng.random()
    outcome = "win" if u < p - 0.03 else "draw" if u < p + 0.03 else "loss"
    return Game(site="demo", game_id=str(i), url="", color="white", outcome=outcome,
                termination="resignation", time_class="blitz", time_control="180", base_seconds=180,
                increment=0, rated=True, end_time=start, player_rating=me, opp_rating=me + opp_gap,
                opp_name="o", eco="C50", opening=opening, opening_full=opening, plies=60)


def _tournament_days(late_shift: float, seed: int = 11):
    """Sittings shaped like a Swiss event: easy pairings first, then stronger
    opponents from game 7 on, which is what tournament players actually face."""
    import random
    rng = random.Random(seed)
    games = []
    for day in range(60):
        start = datetime(2026, 9, 1, 15, 0, tzinfo=timezone.utc) + timedelta(days=day)
        for k in range(12):
            gap = -400 if k < 3 else -200 if k < 6 else 0
            games.append(_rated_game(len(games), start + timedelta(minutes=8 * k), gap, rng,
                                     p_shift=late_shift if k >= 6 else 0.0))
    return games


def test_stronger_late_opponents_are_not_mistaken_for_fatigue():
    games = _tournament_days(late_shift=0.0)
    late = [g for i, g in enumerate(games) if i % 12 >= 6]
    early = [g for i, g in enumerate(games) if i % 12 < 3]
    raw = compare([g.score for g in late], [g.score for g in early])
    assert raw["delta_pts"] < -20 and raw["z"] < -5  # a plain score comparison would cry fatigue
    ids = {l["id"] for l in build_report(games, username="x", site="demo", months=3)["leaks"]}
    assert "fatigue" not in ids


def test_real_fatigue_is_still_found_against_the_same_opponents():
    games = _tournament_days(late_shift=-0.15)
    report = build_report(games, username="x", site="demo", months=3)
    leak = next(l for l in report["leaks"] if l["id"] == "fatigue")
    assert leak["stats"]["adjusted"] and "predicted" in leak["headline_label"]
    assert [it["expected"] is not None for it in leak["viz"]["items"]] == [True, True]


def test_an_opening_saved_for_weaker_opponents_is_not_a_strength():
    import random
    rng = random.Random(5)
    start = datetime(2026, 9, 1, 15, 0, tzinfo=timezone.utc)
    games = [_rated_game(i, start + timedelta(hours=3 * i), -350 if i % 3 == 0 else 0, rng,
                         opening="Bird Opening" if i % 3 == 0 else "Italian Game")
             for i in range(450)]
    report = build_report(games, username="x", site="demo", months=6)
    assert not any("bird" in s["id"] for s in report["strengths"])
    bird = next(r for r in report["charts"]["openings"]["white"] if r["name"] == "Bird Opening")
    overall = report["charts"]["by_color"][0]["score_pct"]
    assert bird["score_pct"] - overall > 15  # a big edge in plain score...
    assert abs(bird["delta_pts"]) < 8        # ...that mostly disappears once opponents are allowed for
    assert report["method"]["rating_adjusted"] is True
