"""Turn raw Chess.com / Lichess payloads into `Game` objects.

Both sites go through `replay()`, one pass over the moves that tracks the
material balance and both clocks. That single code path is what makes the
engine-free leaks possible: "you were up a piece and didn't win", "you
flagged while level on material", "you stalemated your opponent".
"""
from __future__ import annotations

import io
from collections import deque
from dataclasses import dataclass
from datetime import datetime, timezone
from typing import Iterable, List, Optional, Sequence, Tuple, Union

import chess
import chess.pgn

from .models import Game
from .openings import family_from_chesscom_url, family_from_lichess_name

PIECE_VALUES = ((chess.PAWN, 1), (chess.KNIGHT, 3), (chess.BISHOP, 3), (chess.ROOK, 5), (chess.QUEEN, 9))
WINNING_EDGE = 3     # material points: a minor piece
SUSTAIN_PLIES = 4    # the edge must survive two full moves, so trades in progress don't count


class SkipGame(Exception):
    """Raised for games that shouldn't be analyzed (variants, odd setups...)."""

    def __init__(self, reason: str):
        super().__init__(reason)
        self.reason = reason


def material(board: chess.Board, color: chess.Color) -> int:
    return sum(chess.popcount(board.pieces_mask(piece, color)) * value for piece, value in PIECE_VALUES)


def time_trouble_line(base_seconds: Optional[int]) -> Optional[float]:
    """Seconds below which a player is 'in time trouble': 10% of the base time, at least 10s."""
    if not base_seconds or base_seconds > 3 * 3600:
        return None
    return max(10.0, 0.1 * base_seconds)


@dataclass
class Replay:
    plies: int
    max_adv: int
    final_material: int
    delivered_stalemate: bool
    got_stalemated: bool
    min_clock: Optional[float]
    end_clock: Optional[float]


def replay(moves: Iterable[Union[chess.Move, str]], me: chess.Color,
           clocks: Optional[Sequence[Optional[float]]] = None) -> Replay:
    """Play the moves out from the standard start and measure the game.

    `moves` may be Move objects or SAN strings. `clocks[i]` is the clock of
    the side that moved at ply i (Lichess appends one more entry for the side
    to move when a game ends mid-turn; parity still tells us whose it is).
    """
    board = chess.Board()
    window: deque = deque(maxlen=SUSTAIN_PLIES)
    max_adv = 0
    plies = 0
    for item in moves:
        try:
            move = board.parse_san(item) if isinstance(item, str) else item
            board.push(move)
        except (ValueError, AssertionError):
            break  # corrupt or truncated move list: keep what we have
        plies += 1
        window.append(material(board, me) - material(board, not me))
        if len(window) == SUSTAIN_PLIES:
            max_adv = max(max_adv, min(window))

    my_parity = 0 if me == chess.WHITE else 1
    mine: List[float] = []
    if clocks:
        mine = [c for i, c in enumerate(clocks) if c is not None and i % 2 == my_parity]

    stalemate = board.is_stalemate()
    return Replay(
        plies=plies,
        max_adv=max_adv,
        final_material=material(board, me) - material(board, not me),
        delivered_stalemate=stalemate and board.turn != me,
        got_stalemated=stalemate and board.turn == me,
        min_clock=min(mine) if mine else None,
        end_clock=mine[-1] if mine else None,
    )


def _apply_replay(game: Game, r: Replay) -> Game:
    game.plies = r.plies
    game.max_adv = r.max_adv
    game.reached_winning = r.max_adv >= WINNING_EDGE
    game.final_material = r.final_material
    game.delivered_stalemate = r.delivered_stalemate
    game.got_stalemated = r.got_stalemated
    game.min_clock = r.min_clock
    game.end_clock = r.end_clock
    if game.outcome == "loss" and game.termination == "timeout":
        game.min_clock = game.end_clock = 0.0  # the flag fell: the last clock isn't recorded
    line = time_trouble_line(game.base_seconds)
    if line is not None and game.min_clock is not None:
        game.time_trouble = game.min_clock < line
    return game


def _parse_time_control(tc: str) -> Tuple[Optional[int], Optional[int]]:
    tc = (tc or "").strip()
    if not tc or "/" in tc or tc == "-":
        return None, None
    base, _, inc = tc.partition("+")
    try:
        return int(base), int(inc or 0)
    except ValueError:
        return None, None


# --------------------------------------------------------------------------- Chess.com

_CHESSCOM_DRAWS = {
    "stalemate": "stalemate", "agreed": "agreement", "repetition": "repetition",
    "insufficient": "insufficient", "50move": "50move",
    "timevsinsufficient": "timeout_vs_insufficient",
}
_CHESSCOM_LOSSES = {
    "checkmated": "checkmate", "resigned": "resignation", "timeout": "timeout",
    "abandoned": "abandonment",
}


def from_chesscom(raw: dict, username: str) -> Game:
    if raw.get("rules") != "chess":
        raise SkipGame("variant")
    if raw.get("initial_setup") and raw["initial_setup"] != chess.STARTING_FEN:
        raise SkipGame("custom start")

    user = username.lower()
    white, black = raw.get("white") or {}, raw.get("black") or {}
    if (white.get("username") or "").lower() == user:
        me, opp, color = white, black, "white"
    elif (black.get("username") or "").lower() == user:
        me, opp, color = black, white, "black"
    else:
        raise SkipGame("not this player")

    mine, theirs = me.get("result"), opp.get("result")
    if mine == "win":
        outcome, termination = "win", _CHESSCOM_LOSSES.get(theirs, "other")
    elif mine in _CHESSCOM_DRAWS:
        outcome, termination = "draw", _CHESSCOM_DRAWS[mine]
    else:
        outcome, termination = "loss", _CHESSCOM_LOSSES.get(mine, "other")

    pgn_text = raw.get("pgn") or ""
    parsed = chess.pgn.read_game(io.StringIO(pgn_text)) if pgn_text else None
    if parsed is None:
        raise SkipGame("unreadable")
    headers = parsed.headers

    time_class = raw.get("time_class") or "unknown"
    base, inc = _parse_time_control(raw.get("time_control", ""))
    moves: List[chess.Move] = []
    clocks: List[Optional[float]] = []
    for node in parsed.mainline():
        moves.append(node.move)
        clocks.append(node.clock())
    if time_class == "daily":
        clocks = []  # daily-game clocks count days per move, not a running clock

    eco_url = headers.get("ECOUrl") or raw.get("eco") or ""
    family, full = family_from_chesscom_url(eco_url)
    url = raw.get("url") or headers.get("Link", "")
    end = raw.get("end_time")

    game = Game(
        site="chesscom",
        game_id=url.rstrip("/").rsplit("/", 1)[-1] if url else str(raw.get("uuid", "")),
        url=url,
        color=color,
        outcome=outcome,
        termination=termination,
        time_class=time_class,
        time_control=raw.get("time_control", "") if base is not None else "daily",
        base_seconds=base,
        increment=inc,
        rated=bool(raw.get("rated", True)),
        end_time=datetime.fromtimestamp(end, tz=timezone.utc) if end else datetime.now(timezone.utc),
        player_rating=me.get("rating"),
        opp_rating=opp.get("rating"),
        opp_name=opp.get("username") or "Unknown",
        eco=headers.get("ECO", "?"),
        opening=family,
        opening_full=full,
        plies=0,
        accuracy=(raw.get("accuracies") or {}).get(color),
        pgn=pgn_text,
    )
    return _apply_replay(game, replay(moves, chess.WHITE if color == "white" else chess.BLACK, clocks))


# --------------------------------------------------------------------------- Lichess

_LICHESS_SKIP = {"created", "started", "aborted", "noStart", "unknownFinish", "cheat", "variantEnd"}
_LICHESS_SPEED = {
    "ultraBullet": "bullet", "bullet": "bullet", "blitz": "blitz", "rapid": "rapid",
    "classical": "classical", "correspondence": "daily",
}


def _lichess_name(player: dict) -> str:
    if player.get("user"):
        return player["user"].get("name") or player["user"].get("id") or "Unknown"
    if player.get("aiLevel"):
        return "Stockfish level %s" % player["aiLevel"]
    return "Anonymous"


def from_lichess(raw: dict, username: str) -> Game:
    if raw.get("variant", "standard") != "standard":
        raise SkipGame("variant")
    status = raw.get("status", "")
    if status in _LICHESS_SKIP:
        raise SkipGame("unfinished")
    if raw.get("initialFen") and raw["initialFen"] != chess.STARTING_FEN:
        raise SkipGame("custom start")

    user = username.lower()
    players = raw.get("players") or {}
    white, black = players.get("white") or {}, players.get("black") or {}

    def is_me(p: dict) -> bool:
        u = p.get("user") or {}
        return (u.get("id") or "").lower() == user or (u.get("name") or "").lower() == user

    if is_me(white):
        me, opp, color = white, black, "white"
    elif is_me(black):
        me, opp, color = black, white, "black"
    else:
        raise SkipGame("not this player")

    winner = raw.get("winner")
    if winner is None:
        outcome = "draw"
    else:
        outcome = "win" if winner == color else "loss"

    termination = {
        "mate": "checkmate", "resign": "resignation", "outoftime": "timeout",
        "timeout": "abandonment", "stalemate": "stalemate", "draw": "draw",
        "insufficientMaterialClaim": "insufficient",
    }.get(status, "other")
    if termination == "timeout" and outcome == "draw":
        termination = "timeout_vs_insufficient"

    clock = raw.get("clock") or {}
    base, inc = clock.get("initial"), clock.get("increment")
    time_class = _LICHESS_SPEED.get(raw.get("speed", ""), raw.get("speed") or "unknown")
    clocks = [c / 100.0 for c in raw.get("clocks") or []] if time_class != "daily" else []
    san = (raw.get("moves") or "").split()

    opening = raw.get("opening") or {}
    family, full = family_from_lichess_name(opening.get("name", ""))
    game_id = raw.get("id", "")
    end_ms = raw.get("lastMoveAt") or raw.get("createdAt")

    game = Game(
        site="lichess",
        game_id=game_id,
        url="https://lichess.org/%s%s" % (game_id, "/black" if color == "black" else ""),
        color=color,
        outcome=outcome,
        termination=termination,
        time_class=time_class,
        time_control="%s+%s" % (base, inc or 0) if base is not None else "daily",
        base_seconds=base,
        increment=inc,
        rated=bool(raw.get("rated", True)),
        end_time=datetime.fromtimestamp(end_ms / 1000.0, tz=timezone.utc) if end_ms else datetime.now(timezone.utc),
        player_rating=me.get("rating"),
        opp_rating=opp.get("rating"),
        opp_name=_lichess_name(opp),
        eco=opening.get("eco", "?"),
        opening=family,
        opening_full=full,
        plies=0,
        accuracy=(me.get("analysis") or {}).get("accuracy"),
        pgn=_san_to_pgn(san, white, black, winner),
    )
    return _apply_replay(game, replay(san, chess.WHITE if color == "white" else chess.BLACK, clocks))


def _san_to_pgn(san: List[str], white: dict, black: dict, winner: Optional[str]) -> str:
    result = {"white": "1-0", "black": "0-1"}.get(winner or "", "1/2-1/2")
    body = []
    for i, move in enumerate(san):
        body.append(("%d. %s" % (i // 2 + 1, move)) if i % 2 == 0 else move)
    return '[White "%s"]\n[Black "%s"]\n[Result "%s"]\n\n%s %s\n' % (
        _lichess_name(white), _lichess_name(black), result, " ".join(body), result)
