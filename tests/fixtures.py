"""Builders for raw API payloads in the exact shape the real APIs return.

The field names, header set, clock formats ("0:03:00" and "0:02:58.7"),
result codes and the Lichess trailing clock entry were checked against
live Chess.com and Lichess responses in December 2026.
"""
from __future__ import annotations

from typing import List, Optional

import chess

ITALIAN = "https://www.chess.com/openings/Italian-Game-Two-Knights-Modern-Bishops-Opening-4...h6-5.c3"
FRENCH = "https://www.chess.com/openings/French-Defense-Knight-Variation-Two-Knights-Variation-3...Nf6-4.exd5-exd5"

# Sam Loyd's ten-move stalemate: White stalemates Black on move 10.
STALEMATE_SAN = ("e3 a5 Qh5 Ra6 Qxa5 h5 h4 Rah6 Qxc7 f6 Qxd7+ Kf7 Qxb7 Qd3 Qxb8 Qh7 "
                 "Qxc8 Kg6 Qe6").split()
# White wins Black's queen early, then plays on.
QUEEN_UP_SAN = ("e4 e5 Nf3 Qh4 Nxh4 Nc6 Nf3 Nf6 Nc3 Bc5 d3 d6 Be2 O-O O-O Be6 Be3 Bxe3 "
                "fxe3 Ng4 Qd2 f5").split()
SHORT_SAN = "e4 e5 Nf3 Nc6 Bc4 Nf6".split()


def _stamp(seconds: float) -> str:
    seconds = max(seconds, 0.0)
    h, rem = divmod(seconds, 3600)
    m, s = divmod(rem, 60)
    if abs(s - round(s)) < 1e-9:
        return "%d:%02d:%02d" % (h, m, round(s))
    return "%d:%02d:%04.1f" % (h, m, s)


def chesscom_pgn(san: List[str], white: str, black: str, result: str, eco_url: str = ITALIAN,
                 base: float = 180.0, white_spend: float = 2.0, black_spend: float = 1.0,
                 termination: str = "", setup_fen: Optional[str] = None) -> str:
    board = chess.Board(setup_fen) if setup_fen else chess.Board()
    clocks = [base, base]
    parts = []
    for i, move in enumerate(san):
        side = i % 2
        num = "%d. " % (i // 2 + 1) if side == 0 else "%d... " % (i // 2 + 1)
        board.push_san(move)
        clocks[side] -= white_spend if side == 0 else black_spend
        parts.append("%s%s {[%%clk %s]}" % (num, move, _stamp(clocks[side])))
    headers = [
        ("Event", "Live Chess"), ("Site", "Chess.com"), ("Date", "2026.11.03"), ("Round", "-"),
        ("White", white), ("Black", black), ("Result", result), ("CurrentPosition", board.fen()),
        ("Timezone", "UTC"), ("ECO", "C50"), ("ECOUrl", eco_url), ("UTCDate", "2026.11.03"),
        ("UTCTime", "15:15:10"), ("WhiteElo", "1200"), ("BlackElo", "1180"), ("TimeControl", str(int(base))),
        ("Termination", termination or "%s won by resignation" % white), ("StartTime", "15:15:10"),
        ("EndDate", "2026.11.03"), ("EndTime", "15:19:20"), ("Link", "https://www.chess.com/game/live/1"),
    ]
    if setup_fen:
        headers[7:7] = [("SetUp", "1"), ("FEN", setup_fen)]
    head = "\n".join('[%s "%s"]' % kv for kv in headers)
    return head + "\n\n" + " ".join(parts) + " " + result + "\n"


_WIN_HOW = {"resigned": "by resignation", "timeout": "on time", "checkmated": "by checkmate",
            "abandoned": "- game abandoned"}
_DRAW_HOW = {"stalemate": "stalemate", "repetition": "repetition", "agreed": "agreement",
             "insufficient": "insufficient material", "50move": "50-move rule",
             "timevsinsufficient": "timeout vs insufficient material"}


def termination_header(white: str, black: str, w_res: str, b_res: str) -> str:
    """The Termination header text Chess.com writes for these result codes."""
    if w_res == "win":
        return "%s won %s" % (white, _WIN_HOW.get(b_res, "by resignation"))
    if b_res == "win":
        return "%s won %s" % (black, _WIN_HOW.get(w_res, "by resignation"))
    return "Game drawn by %s" % _DRAW_HOW.get(w_res, "agreement")


def chesscom_game(san: List[str], me: str = "tester", my_color: str = "white", my_result: str = "win",
                  opp_result: str = "resigned", end_time: int = 1793719160, rules: str = "chess",
                  time_class: str = "blitz", time_control: str = "180", eco_url: str = ITALIAN,
                  game_id: int = 1, my_rating: int = 1200, opp_rating: int = 1180,
                  accuracies: Optional[dict] = None, initial_setup: str = chess.STARTING_FEN,
                  white_spend: float = 2.0, black_spend: float = 1.0) -> dict:
    opp = "opponent%d" % game_id
    white, black = (me, opp) if my_color == "white" else (opp, me)
    w_res, b_res = (my_result, opp_result) if my_color == "white" else (opp_result, my_result)
    if "win" in (w_res, b_res):
        result = "1-0" if w_res == "win" else "0-1"
    else:
        result = "1/2-1/2"
    base = float(time_control.split("+")[0]) if "/" not in time_control else 86400.0
    pgn = chesscom_pgn(san, white, black, result, eco_url, base, white_spend, black_spend,
                       termination=termination_header(white, black, w_res, b_res),
                       setup_fen=None if initial_setup == chess.STARTING_FEN else initial_setup)
    url = "https://www.chess.com/game/%s/%d" % ("daily" if time_class == "daily" else "live", game_id)
    return {
        "url": url, "pgn": pgn, "time_control": time_control, "end_time": end_time, "rated": True,
        "accuracies": accuracies if accuracies is not None else {"white": 81.5, "black": 72.25},
        "tcn": "x", "uuid": "u%d" % game_id, "initial_setup": initial_setup, "fen": "x",
        "time_class": time_class, "rules": rules,
        "white": {"rating": my_rating if my_color == "white" else opp_rating, "result": w_res,
                  "@id": "https://api.chess.com/pub/player/%s" % white.lower(), "username": white, "uuid": "w"},
        "black": {"rating": my_rating if my_color == "black" else opp_rating, "result": b_res,
                  "@id": "https://api.chess.com/pub/player/%s" % black.lower(), "username": black, "uuid": "b"},
        "eco": eco_url,
    }


def lichess_game(san: List[str], me: str = "Tester", my_color: str = "white", winner: Optional[str] = "white",
                 status: str = "resign", clocks: Optional[List[int]] = None, game_id: str = "abcd1234",
                 speed: str = "blitz", opponent: Optional[dict] = None, last_move_at: int = 1795636732233,
                 opening_name: str = "French Defense: Knight Variation") -> dict:
    opp = opponent or {"user": {"name": "SomeOpponent", "id": "someopponent"}, "rating": 1500, "ratingDiff": -6}
    mine = {"user": {"name": me, "id": me.lower()}, "rating": 1520, "ratingDiff": 6}
    players = {"white": mine, "black": opp} if my_color == "white" else {"white": opp, "black": mine}
    game = {
        "id": game_id, "rated": True, "variant": "standard", "speed": speed, "perf": speed,
        "createdAt": last_move_at - 300000, "lastMoveAt": last_move_at, "status": status, "source": "pool",
        "players": players, "opening": {"eco": "C00", "name": opening_name, "ply": 4},
        "moves": " ".join(san), "clock": {"initial": 180, "increment": 2, "totalTime": 260},
    }
    if clocks is not None:
        game["clocks"] = clocks
    if winner:
        game["winner"] = winner
    return game
