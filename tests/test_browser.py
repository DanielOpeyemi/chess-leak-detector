"""The code path the static site runs inside Pyodide."""
import json
import subprocess
import sys
from pathlib import Path

from chess_leaks import browser
from test_api import fake_archive

ROOT = Path(__file__).resolve().parent.parent


def test_browser_entry_builds_a_report():
    progress = []
    out = json.loads(browser.analyze(json.dumps(fake_archive()), "chesscom", "tester", 1, "America/New_York",
                                     json.dumps({"username": "Tester"}), lambda *a: progress.append(a)))
    report = out["report"]
    assert report["meta"]["games_analyzed"] == 160 and report["meta"]["username"] == "Tester"
    assert {"clock", "stalemate"} <= {l["id"] for l in report["leaks"]}
    assert progress[0][0] == "parse" and progress[-1][0] == "done"


def test_browser_entry_returns_errors_as_json():
    assert json.loads(browser.analyze("[]", "chesscom", "tester", 1))["status"] == 404
    assert "valid username" in json.loads(browser.analyze("[]", "chesscom", "bad name", 1))["error"]


def test_browser_modules_need_no_server_dependencies():
    # Pyodide has no requests or fastapi: importing the browser entry must not need them.
    code = ("import sys; sys.modules['requests'] = None; sys.modules['fastapi'] = None; "
            "sys.modules['uvicorn'] = None; import chess_leaks.browser")
    subprocess.run([sys.executable, "-c", code], cwd=str(ROOT), check=True)


def test_build_script_ships_exactly_the_browser_modules():
    text = (ROOT / "scripts" / "build_static.py").read_text()
    for name in ("models", "openings", "parse", "stats", "analyze", "pipeline", "browser"):
        assert '"%s"' % name in text
    for server_only in ("fetch", "service", "api", "cache"):
        assert '"%s"' % server_only not in text.split("BROWSER_MODULES")[1].split("\n")[0]
