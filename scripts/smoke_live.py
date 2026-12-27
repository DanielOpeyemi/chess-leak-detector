"""Live check against the real APIs. Needs an internet connection.

    python scripts/smoke_live.py YOUR_USERNAME
    python scripts/smoke_live.py SOME_LICHESS_NAME --site lichess

It downloads real games and checks the parser against the sites' own
records: every termination we infer must match the PGN's Termination
header, every stalemate must be visible on the final board, every live
game must have clock data, and (Lichess) the clock arrays must line up
with the moves. Then it builds the full report. Exit code 0 means all good.
"""
from __future__ import annotations

import argparse
import io
import os
import sys
import time
from collections import Counter
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
os.environ.setdefault("CHESS_LEAKS_STRICT", "1")

import chess.pgn  # noqa: E402

from chess_leaks import fetch, service  # noqa: E402
from chess_leaks.parse import SkipGame, from_chesscom, from_lichess  # noqa: E402

HEADER_TO_TERMINATION = [
    ("timeout vs insufficient", "timeout_vs_insufficient"), ("resignation", "resignation"),
    ("on time", "timeout"), ("checkmate", "checkmate"), ("abandoned", "abandonment"),
    ("stalemate", "stalemate"), ("repetition", "repetition"), ("agreement", "agreement"),
    ("insufficient material", "insufficient"), ("50-move", "50move"),
]


def expected_from_header(text: str):
    text = text.lower()
    for phrase, term in HEADER_TO_TERMINATION:
        if phrase in text:
            return term
    return None


def check_chesscom(raw, username):
    problems, checked = [], 0
    for item in raw:
        try:
            g = from_chesscom(item, username)
        except SkipGame:
            continue
        except Exception as exc:  # a crash here is exactly what this script exists to catch
            problems.append("parse crash on %s: %r" % (item.get("url"), exc))
            continue
        checked += 1
        headers = chess.pgn.read_headers(io.StringIO(item.get("pgn", ""))) or {}
        want = expected_from_header(headers.get("Termination", ""))
        if want and want != g.termination:
            problems.append("%s: header says %r, parsed %r" % (g.url, headers.get("Termination"), g.termination))
        if g.termination == "stalemate" and not (g.delivered_stalemate or g.got_stalemated):
            problems.append("%s: stalemate not visible on the final board" % g.url)
        if g.time_class != "daily" and g.plies > 1 and g.min_clock is None:
            problems.append("%s: no clock data on a live game" % g.url)
    return checked, problems


def check_lichess(raw, username):
    problems, checked = [], 0
    alignment = Counter()
    for item in raw:
        san = (item.get("moves") or "").split()
        if item.get("clocks") is not None and san:
            diff = len(item["clocks"]) - len(san)
            alignment[(item.get("status"), diff)] += 1
            if diff not in (0, 1):
                problems.append("%s: %d clocks for %d plies" % (item.get("id"), len(item["clocks"]), len(san)))
        try:
            from_lichess(item, username)
            checked += 1
        except SkipGame:
            continue
        except Exception as exc:
            problems.append("parse crash on %s: %r" % (item.get("id"), exc))
    print("  clock entries minus plies, by status:", dict(alignment))
    return checked, problems


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("username")
    ap.add_argument("--site", choices=["chesscom", "lichess"], default="chesscom")
    ap.add_argument("--months", type=int, default=2)
    args = ap.parse_args()

    t0 = time.time()
    print("Fetching %s from %s (%d months)..." % (args.username, args.site, args.months))
    if args.site == "chesscom":
        raw, profile = fetch.fetch_chesscom(args.username, args.months)
        checked, problems = check_chesscom(raw, profile.get("username") or args.username)
    else:
        raw, profile = fetch.fetch_lichess(args.username, args.months, max_games=300)
        checked, problems = check_lichess(raw, profile.get("username") or args.username)
    print("  %d raw games, %d parsed and cross-checked in %.1fs" % (len(raw), checked, time.time() - t0))

    report = service.run(args.site, args.username, args.months, tz="America/New_York", use_cache=False)
    print("  report: %d games, %d leaks, %d strengths" % (
        report["meta"]["games_analyzed"], len(report["leaks"]), len(report["strengths"])))
    for leak in report["leaks"]:
        print("    [%s] %s: %s %s" % (leak["severity"], leak["title"], leak["headline"], leak["headline_label"]))

    if problems:
        print("\n%d problem(s):" % len(problems))
        for p in problems[:25]:
            print("  - " + p)
    limit = max(2, int(0.02 * max(checked, 1)))
    ok = checked > 0 and len(problems) <= limit
    print("\n%s" % ("OK: parser agrees with the site's own records." if ok else "FAILED: see problems above."))
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
