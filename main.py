"""chess-leaks command line.

Examples:
  python main.py --user your_username
  python main.py --user your_username --site lichess --months 3
  python main.py --demo                      # synthetic player, no network needed
  python main.py --user your_username --deep # + Stockfish pass (needs stockfish installed)
"""
from __future__ import annotations

import argparse
import json
import logging
import os
import sys

from chess_leaks import report as render
from chess_leaks import service
from chess_leaks.demo import demo_report


def main() -> int:
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    p = argparse.ArgumentParser(description="Find the leaks in your chess games.")
    p.add_argument("--user", help="Chess.com or Lichess username")
    p.add_argument("--site", choices=["chesscom", "lichess"], default="chesscom")
    p.add_argument("--months", type=int, default=6, help="how many recent months (default 6)")
    p.add_argument("--tz", default=os.environ.get("TZ", "UTC"), help="your time zone, e.g. America/New_York")
    p.add_argument("--outdir", default="output", help="where to write report.md and report.json")
    p.add_argument("--demo", action="store_true", help="analyze a synthetic demo player (offline)")
    p.add_argument("--deep", action="store_true", help="also run Stockfish on recent games (slow)")
    p.add_argument("--deep-games", type=int, default=30, help="games for the Stockfish pass (default 30)")
    p.add_argument("--engine", default=os.environ.get("STOCKFISH_PATH", "stockfish"))
    args = p.parse_args()
    logging.basicConfig(level=logging.WARNING)

    if not args.demo and not args.user:
        p.error("give --user USERNAME, or --demo")

    def progress(stage, message, fraction=None):
        print("  %-8s %s" % (stage, message), file=sys.stderr)

    try:
        rep = demo_report(args.tz) if args.demo else service.run(args.site, args.user, args.months,
                                                               tz=args.tz, progress=progress)
    except service.AnalysisError as exc:
        print("\nError: %s" % exc, file=sys.stderr)
        return 1

    print(render.to_text(rep))
    os.makedirs(args.outdir, exist_ok=True)
    with open(os.path.join(args.outdir, "report.md"), "w", encoding="utf-8") as fh:
        fh.write(render.to_markdown(rep))
    with open(os.path.join(args.outdir, "report.json"), "w", encoding="utf-8") as fh:
        json.dump(rep, fh, indent=2)
    print("Wrote %s/report.md and %s/report.json" % (args.outdir, args.outdir))

    if args.deep and not args.demo:
        from chess_leaks import engine, fetch, parse
        print("\nRunning Stockfish on your %d most recent games..." % args.deep_games, file=sys.stderr)
        try:
            raw, profile = (fetch.fetch_chesscom(args.user, args.months) if args.site == "chesscom"
                            else fetch.fetch_lichess(args.user, args.months))
            games, _ = service.parse_games(raw, args.site, profile.get("username") or args.user)
            games.sort(key=lambda g: g.end_time)
            deep = engine.analyze_games(games[-args.deep_games:], args.engine)
        except FileNotFoundError:
            print("Stockfish not found. Install it (brew install stockfish) or pass --engine PATH.", file=sys.stderr)
            return 1
        print(json.dumps(deep, indent=2))
        with open(os.path.join(args.outdir, "deep.json"), "w", encoding="utf-8") as fh:
            json.dump(deep, fh, indent=2)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
