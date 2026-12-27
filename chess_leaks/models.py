"""The one data model everything else works on.

Every game, whichever site it came from, becomes a `Game` seen from the
analyzed player's side. Fetching and parsing produce Games; analysis and
reporting only ever read them.
"""
from __future__ import annotations

from dataclasses import dataclass, field
from datetime import datetime
from typing import Dict, Optional

SCORES = {"win": 1.0, "draw": 0.5, "loss": 0.0}


@dataclass
class Game:
    site: str                      # "chesscom", "lichess" or "demo"
    game_id: str
    url: str                       # link to the game on the site ("" for demo data)
    color: str                     # "white" or "black"
    outcome: str                   # "win", "draw" or "loss"
    termination: str               # checkmate, resignation, timeout, abandonment, stalemate,
                                   # repetition, agreement, insufficient, 50move,
                                   # timeout_vs_insufficient, draw, other
    time_class: str                # bullet, blitz, rapid, classical or daily
    time_control: str              # e.g. "180+2"; "daily" for correspondence
    base_seconds: Optional[int]    # starting clock, None for daily games
    increment: Optional[int]
    rated: bool
    end_time: datetime             # timezone-aware, UTC
    player_rating: Optional[int]
    opp_rating: Optional[int]
    opp_name: str
    eco: str                       # ECO code such as "C50", or "?"
    opening: str                   # opening family, e.g. "Italian Game"
    opening_full: str              # full variation name when the site gives one
    plies: int                     # half-moves actually played

    # Features computed by replaying the moves (see parse.replay).
    accuracy: Optional[float] = None      # the site's own accuracy score, when it has one
    min_clock: Optional[float] = None     # lowest the player's clock got, in seconds
    end_clock: Optional[float] = None     # player's clock when the game ended
    time_trouble: Optional[bool] = None   # clock fell under the time-trouble line
    max_adv: int = 0                      # biggest material edge held for 2+ full moves
    reached_winning: bool = False         # held a 3+ point material edge for 2+ full moves
    final_material: Optional[int] = None  # material balance at the end, player's view
    delivered_stalemate: bool = False     # player stalemated the opponent
    got_stalemated: bool = False          # opponent stalemated the player
    pgn: str = field(default="", repr=False)

    @property
    def score(self) -> float:
        return SCORES[self.outcome]

    @property
    def moves(self) -> int:
        """Full moves, counting a lone white move as a move."""
        return (self.plies + 1) // 2

    @property
    def expected(self) -> Optional[float]:
        """Elo-model expected score against this opponent."""
        if self.player_rating is None or self.opp_rating is None:
            return None
        return 1.0 / (1.0 + 10 ** ((self.opp_rating - self.player_rating) / 400.0))

    @property
    def rating_gap(self) -> Optional[int]:
        if self.player_rating is None or self.opp_rating is None:
            return None
        return self.opp_rating - self.player_rating

    def evidence(self, note: str = "") -> Dict:
        """A compact, JSON-ready pointer to this game for the report."""
        return {
            "url": self.url,
            "date": self.end_time.date().isoformat(),
            "opponent": self.opp_name,
            "opp_rating": self.opp_rating,
            "color": self.color,
            "outcome": self.outcome,
            "termination": self.termination,
            "time_class": self.time_class,
            "opening": self.opening,
            "moves": self.moves,
            "note": note,
        }
