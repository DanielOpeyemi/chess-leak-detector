"""The live smoke script's cross-checks, run on fixture data (no network)."""
import importlib.util
from pathlib import Path

from fixtures import SHORT_SAN, chesscom_game
from test_api import fake_archive

spec = importlib.util.spec_from_file_location(
    "smoke_live", Path(__file__).resolve().parent.parent / "scripts" / "smoke_live.py")
smoke = importlib.util.module_from_spec(spec)
spec.loader.exec_module(smoke)


def test_cross_check_passes_on_consistent_games():
    checked, problems = smoke.check_chesscom(fake_archive(), "tester")
    assert checked == 160 and problems == []


def test_cross_check_catches_a_mismatch():
    bad = chesscom_game(SHORT_SAN, my_result="win", opp_result="resigned")
    bad["pgn"] = bad["pgn"].replace("won by resignation", "won on time")
    checked, problems = smoke.check_chesscom([bad], "tester")
    assert checked == 1 and len(problems) == 1 and "header says" in problems[0]
