"""Runs the same games through the Python and the Rust analysis and compares
the two reports field by field.

    cargo build --release -p chess-leaks-core && python parity.py
"""
from __future__ import annotations

import json
import random
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE.parent), str(HERE.parent / "tests")]

import chess  # noqa: E402
import fixtures  # noqa: E402
from chess_leaks import analyze, openings  # noqa: E402
from chess_leaks.demo import generate  # noqa: E402
from chess_leaks.pipeline import parse_games  # noqa: E402

ECO = ["Italian-Game-Two-Knights-4...h6", "French-Defense-Knight-Variation-3...Nf6", "Queens-Gambit-Declined-3.Nc3",
       "Caro-Kann-Defense-Advance", "Sicilian-Defense-Closed-2...Nc6", "Kings-Pawn-Opening-1...e5", "1...e5", "Nimzo-Indian-Defense"]


def trimmed(text):
    """Python prints 38.0%, Rust 38%; same number."""
    return re.sub(r"(\d)\.0(?=\D|$)", r"\1", text)


def game_json(g):
    keep = ("url", "color", "outcome", "termination", "time_class", "base_seconds", "player_rating", "opp_rating", "opp_name",
            "eco", "opening", "plies", "accuracy", "min_clock", "time_trouble", "max_adv", "reached_winning", "final_material",
            "delivered_stalemate")
    return dict({k: getattr(g, k) for k in keep}, end_ms=int(round(g.end_time.timestamp() * 1000)))


def random_san(rng, plies):
    board, out = chess.Board(), []
    while len(out) < plies and not board.is_game_over():
        moves = list(board.legal_moves)
        takes = [m for m in moves if board.is_capture(m) or m.promotion]
        move = rng.choice(takes if takes and rng.random() < 0.5 else moves)
        out.append(board.san(move))
        board.push(move)
    return out


def raw_case(site, seed, n):
    rng, raw, t = random.Random(seed), [], 1_790_000_000
    for i in range(n):
        t += rng.choice([300, 400, 700, 5000, 40000])
        san = random_san(rng, rng.randint(1, 130))
        color = rng.choice(["white", "black"])
        clock = rng.choice([("180", "blitz"), ("60", "bullet"), ("600+5", "rapid"), ("1/86400", "daily")])
        me, opp = rng.randint(900, 1500), rng.randint(900, 1500)
        if site == "chesscom":
            mine, theirs = rng.choice([("win", "resigned"), ("win", "timeout"), ("win", "checkmated"), ("resigned", "win"), ("timeout", "win"),
                                       ("checkmated", "win"), ("abandoned", "win"), ("stalemate", "stalemate"), ("repetition", "repetition"),
                                       ("agreed", "agreed"), ("insufficient", "insufficient"), ("timevsinsufficient", "timevsinsufficient"), ("50move", "50move")])
            g = fixtures.chesscom_game(san, my_color=color, my_result=mine, opp_result=theirs, end_time=t, time_class=clock[1],
                                       time_control=clock[0], eco_url="https://www.chess.com/openings/" + rng.choice(ECO), game_id=i,
                                       my_rating=me, opp_rating=opp, rules="chess960" if rng.random() < 0.03 else "chess")
            if rng.random() < 0.3:
                g["accuracies"] = {"white": 80.5, "black": 71.25}
        else:
            g = fixtures.lichess_game(san, my_color=color, winner=rng.choice(["white", "black", None]))
            g.update(id="g%d" % i, lastMoveAt=t * 1000 + rng.randint(0, 999),
                     status=rng.choice(["mate", "resign", "outoftime", "timeout", "draw", "stalemate", "aborted", "insufficientMaterialClaim"]))
            g["players"][color]["rating"], g["players"]["black" if color == "white" else "white"]["rating"] = me, opp
            if rng.random() < 0.05:
                g["variant"] = "atomic"
            if g.get("winner") is None:
                g.pop("winner", None)
        raw.append(g)
    return raw


def run_rust(cases):
    exe = HERE / "target/release/parity"
    out = subprocess.run([str(exe), "report"], input="\n".join(json.dumps(c) for c in cases), capture_output=True, text=True, check=True)
    return [json.loads(line) for line in out.stdout.splitlines()]


class Differ:
    def __init__(self):
        self.checked, self.bad = 0, []

    def same(self, where, a, b):
        self.checked += 1
        if isinstance(a, bool) or isinstance(b, bool) or a is None or b is None:
            ok = a == b
        elif isinstance(a, (int, float)) and isinstance(b, (int, float)):
            ok = abs(a - b) < 1e-6
        elif isinstance(a, str) and isinstance(b, str):
            ok = trimmed(a) == trimmed(b)
        else:
            ok = a == b
        if not ok:
            self.bad.append((where, a, b))


RATE = ("games", "win", "draw", "loss", "score_pct", "expected_pct")


def diff_report(d, name, py, rs):
    for k in RATE + ("avg_accuracy", "vs_expected_pts"):
        d.same("%s summary.%s" % (name, k), py["summary"].get(k), rs["summary"].get(k))
    d.same(name + " leak ids", [l["id"] for l in py["leaks"]], [l["id"] for l in rs["leaks"]])
    for a, b in zip(py["leaks"], rs["leaks"]):
        for k in ("severity", "title", "headline", "headline_label", "detail", "advice", "points_lost"):
            d.same("%s leak %s.%s" % (name, a["id"], k), a[k], b[k])
        d.same("%s leak %s evidence" % (name, a["id"]), [(e["url"], e["date"]) for e in a["evidence"]], [(e["url"], e["date"]) for e in b["evidence"]])
        if a["viz"] or b["viz"]:
            for x, y in zip(a["viz"]["items"], b["viz"]["items"]):
                for k in ("label", "value", "tone", "expected"):
                    d.same("%s leak %s viz.%s" % (name, a["id"], k), x.get(k), y.get(k))
    d.same(name + " strength ids", [s["id"] for s in py["strengths"]], [s["id"] for s in rs["strengths"]])
    for a, b in zip(py["strengths"], rs["strengths"]):
        for k in ("title", "headline", "headline_label", "detail"):
            d.same("%s strength %s.%s" % (name, a["id"], k), a[k], b[k])
    pc, rc = py["charts"], rs["charts"]
    for chart in ("by_color", "by_time_class", "by_length", "after_result", "session_position", "time_of_day", "opponents"):
        d.same("%s %s rows" % (name, chart), [r["label"] for r in pc[chart]], [r["label"] for r in rc[chart]])
        for a, b in zip(pc[chart], rc[chart]):
            for k in RATE:
                d.same("%s %s %s.%s" % (name, chart, a["label"], k), a[k], b[k])
    for color in ("white", "black"):
        d.same("%s openings %s" % (name, color), [o["name"] for o in pc["openings"][color]], [o["name"] for o in rc["openings_" + color]])
        for a, b in zip(pc["openings"][color], rc["openings_" + color]):
            for k in RATE + ("eco", "delta_pts", "mark"):
                d.same("%s openings %s %s.%s" % (name, color, a["name"], k), a[k], b[k])
    for a, b in zip(pc["clock"], rc["clock"]):
        for k in ("key", "games", "line_seconds", "time_trouble_pct", "score_time_trouble", "score_calm"):
            d.same("%s clock %s" % (name, k), a[k], b[k])
    for end in ("wins", "losses", "draws"):
        d.same("%s endings %s" % (name, end), [(e["key"], e["count"]) for e in pc["terminations"][end]], [(e["key"], e["count"]) for e in rc["terminations"][end]])
    for a, b in zip(pc["rating"], rc["rating"]):
        d.same("%s rating %s" % (name, a["key"]), [p[1] for p in a["points"]], [p[1] for p in b["points"]])
    d.same(name + " openings tested", py["method"]["opening_tests"], rs["opening_tests"])


def main():
    d, cases, expected = Differ(), [], []
    for seed in range(1, 61):  # simulated players, half with planted weaknesses, some without ratings
        games = generate(seed=seed, planted=seed % 2 == 0)
        if seed % 10 == 0:
            for g in games:
                g.opp_rating = None
        cases.append({"games": [game_json(g) for g in games]})
        expected.append(("sim%d" % seed, games, None, None))
    for site in ("chesscom", "lichess"):  # raw API games full of random legal moves
        for seed in range(6):
            raw = raw_case(site, seed, 250)
            user = "tester" if site == "chesscom" else "Tester"
            games, skipped = parse_games(raw, site, user)
            cases.append({"site": site, "username": user, "raw": raw})
            expected.append(("%s%d" % (site, seed), games, skipped, raw))
    for extra in sys.argv[1:]:  # saved real games: {"site", "username", "raw"}
        case = json.loads(Path(extra).read_text())
        games, skipped = parse_games(case["raw"], case["site"], case["username"])
        cases.append(case)
        expected.append((Path(extra).stem, games, skipped, case["raw"]))
    total = 0
    for (name, games, skipped, raw), rs in zip(expected, run_rust(cases)):
        total += len(games)
        if raw is not None:
            d.same(name + " skipped", skipped, rs["skipped"])
            d.same(name + " games parsed", len(games), len(rs["games"]))
            for a, b in zip(games, rs["games"]):
                for k, v in game_json(a).items():
                    d.same("%s game %s.%s" % (name, a.url, k), v, b[k])
        py = analyze.build_report(games, username="x", site="demo", months=6, tz_name="UTC")
        diff_report(d, name, py, rs["report"])
    print("%d players, %d games, %d values compared, %d different" % (len(cases), total, d.checked, len(d.bad)))
    for where, a, b in d.bad[:25]:
        print(" ", where, "\n     python:", a, "\n     rust:  ", b)
    sys.exit(bool(d.bad))


if __name__ == "__main__":
    main()
