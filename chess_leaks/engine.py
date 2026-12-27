"""Optional deep pass with Stockfish (command line only: `main.py --deep`).

The main report needs no engine. This adds what only an engine can see:
average centipawn loss, blunders by game phase, and how often you reached
a winning evaluation (+3.0) without winning. Install Stockfish first:
  macOS: brew install stockfish    Ubuntu: sudo apt install stockfish
"""
from __future__ import annotations

import io
from typing import Dict, List

import chess
import chess.engine
import chess.pgn

from .models import Game

BLUNDER_CP = 200        # an eval drop this large in one move counts as a blunder
WINNING_CP = 300        # +3.0 for the player


def _phase(board: chess.Board, ply: int) -> str:
    if ply < 20:
        return "opening"
    return "endgame" if len(board.piece_map()) <= 12 else "middlegame"


def analyze_games(games: List[Game], engine_path: str = "stockfish", depth: int = 12) -> Dict:
    blunders = {"opening": 0, "middlegame": 0, "endgame": 0}
    reached = squandered = 0
    total_loss = 0.0
    my_moves = 0
    with chess.engine.SimpleEngine.popen_uci(engine_path) as eng:
        for g in games:
            parsed = chess.pgn.read_game(io.StringIO(g.pgn))
            if parsed is None:
                continue
            me = chess.WHITE if g.color == "white" else chess.BLACK
            board = parsed.board()
            best_for_me = -10_000
            before = eng.analyse(board, chess.engine.Limit(depth=depth))["score"].pov(me).score(mate_score=10_000)
            for ply, move in enumerate(parsed.mainline_moves()):
                mover = board.turn
                board.push(move)
                after = eng.analyse(board, chess.engine.Limit(depth=depth))["score"].pov(me).score(mate_score=10_000)
                if after is not None:
                    best_for_me = max(best_for_me, after)
                if mover == me and before is not None and after is not None:
                    drop = max(0, before - after)
                    total_loss += min(drop, 1000)  # cap so one missed mate doesn't swamp the average
                    my_moves += 1
                    if drop >= BLUNDER_CP:
                        blunders[_phase(board, ply)] += 1
                before = after
            if best_for_me >= WINNING_CP:
                reached += 1
                if g.outcome != "win":
                    squandered += 1
    return {
        "games_analyzed": len(games),
        "avg_centipawn_loss": round(total_loss / my_moves, 1) if my_moves else None,
        "blunders_by_phase": blunders,
        "reached_winning_eval": reached,
        "failed_to_win_from_winning_eval": squandered,
        "squander_rate_pct": round(100 * squandered / reached, 1) if reached else 0.0,
    }
