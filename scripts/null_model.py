"""How often does the report cry wolf? Runs the analysis on simulated players.

With nothing planted (`--clean`, the default), every finding is a false alarm,
so this measures the false-alarm rate per player. With weaknesses planted
(`--planted`), it measures how often each planted leak is found.

    python scripts/null_model.py                 # 600 clean players, about 20 seconds
    python scripts/null_model.py --players 100   # quicker
    python scripts/null_model.py --planted --players 40
"""
from __future__ import annotations

import argparse
import sys
from collections import Counter
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from chess_leaks.analyze import build_report  # noqa: E402
from chess_leaks.demo import generate  # noqa: E402

HABITS = {"tilt", "fatigue", "late-night", "lower-rated", "color"}
PLANTED = ["clock", "thrown-wins", "late-night", "tilt", "stalemate", "opening-black-french-defense", "lower-rated"]


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--players", type=int, default=600)
    ap.add_argument("--first-seed", type=int, default=1)
    ap.add_argument("--planted", action="store_true", help="plant the demo's weaknesses instead")
    args = ap.parse_args()

    habit_alarms, habit_players, opening_players = Counter(), 0, 0
    found = Counter()
    for seed in range(args.first_seed, args.first_seed + args.players):
        report = build_report(generate(seed=seed, planted=args.planted), username="sim", site="demo",
                              months=6, tz_name="America/New_York")
        ids = [leak["id"] for leak in report["leaks"]]
        if args.planted:
            found.update(k for k in PLANTED if k in ids)
            continue
        habits = [i for i in ids if i in HABITS]
        habit_alarms.update(habits)
        habit_players += bool(habits)
        opening_players += any(i.startswith("opening-") for i in ids)

    n = args.players
    if args.planted:
        print("Simulated players with weaknesses planted: %d" % n)
        for k in PLANTED:
            print("  %-30s found in %3d (%.0f%%)" % (k, found[k], 100 * found[k] / n))
        return
    print("Simulated players with nothing planted: %d" % n)
    print("  with a false alarm from the five habit checks: %d (%.1f%%)" % (habit_players, 100 * habit_players / n))
    for k in sorted(HABITS):
        print("    %-12s %d" % (k, habit_alarms[k]))
    print("  with a false opening leak: %d (%.1f%%)" % (opening_players, 100 * opening_players / n))


if __name__ == "__main__":
    main()
