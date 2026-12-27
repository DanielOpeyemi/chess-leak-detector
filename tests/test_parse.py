import chess
import pytest

from chess_leaks.openings import family_from_chesscom_url, family_from_lichess_name
from chess_leaks.parse import SkipGame, from_chesscom, from_lichess, time_trouble_line
from fixtures import (FRENCH, QUEEN_UP_SAN, SHORT_SAN, STALEMATE_SAN, chesscom_game, lichess_game)


# ------------------------------------------------------------------ openings

@pytest.mark.parametrize("slug, family", [
    ("Italian-Game-Two-Knights-Modern-Bishops-Opening-4...h6-5.c3", "Italian Game"),
    ("Caro-Kann-Defense-Two-Knights-Attack-3...dxe4-4.Nxe4-Nf6-5.Ng3", "Caro-Kann Defense"),
    ("Modern-Defense-with-1-e4...3.Nf3-c6-4.Bd3-d5", "Modern Defense"),
    ("English-Opening-Agincourt-Defense...4.b3-Bd6-5.Bb2-O-O", "English Opening"),
    ("Queens-Gambit-Declined-Exchange-Positional-Line...6.e3-O-O-7.Bd3-Re8", "Queen's Gambit Declined"),
    ("Bishops-Opening-Berlin-Vienna-Hybrid-Variation-4...Bb4-5.Bg5-h6-6.Bxf6", "Bishop's Opening"),
    ("Nimzowitsch-Larsen-Attack-Modern-Variation", "Nimzowitsch-Larsen Attack"),
    ("Trompowsky-Attack-Classical-Defense-3.Nd2-h6-4.Bh4-c5-5.e3", "Trompowsky Attack"),
    ("Kings-Pawn-Opening", "King's Pawn Opening"),
])
def test_chesscom_opening_families(slug, family):
    assert family_from_chesscom_url("https://www.chess.com/openings/" + slug)[0] == family


def test_lichess_opening_family():
    assert family_from_lichess_name("Sicilian Defense: Closed, Traditional") == (
        "Sicilian Defense", "Sicilian Defense: Closed, Traditional")
    assert family_from_lichess_name("")[0] == "Unknown opening"


# ------------------------------------------------------------------ Chess.com

def test_chesscom_basic_win_as_white():
    g = from_chesscom(chesscom_game(SHORT_SAN, my_color="white", my_result="win", opp_result="resigned"), "Tester")
    assert (g.color, g.outcome, g.termination) == ("white", "win", "resignation")
    assert g.opening == "Italian Game" and g.eco == "C50"
    assert g.plies == 6 and g.moves == 3
    assert g.accuracy == 81.5
    assert g.base_seconds == 180 and g.increment == 0 and g.time_class == "blitz"
    assert g.url == "https://www.chess.com/game/live/1" and g.game_id == "1"
    # White spends 2s per move from 180s: clocks 178, 176, 174
    assert g.min_clock == pytest.approx(174.0) and g.end_clock == pytest.approx(174.0)
    assert g.time_trouble is False
    assert g.expected == pytest.approx(1 / (1 + 10 ** (-20 / 400)))


def test_chesscom_black_side_and_clock_attribution():
    g = from_chesscom(chesscom_game(SHORT_SAN, my_color="black", my_result="checkmated", opp_result="win",
                                    white_spend=2.0, black_spend=0.5), "tester")
    assert (g.color, g.outcome, g.termination) == ("black", "loss", "checkmate")
    assert g.min_clock == pytest.approx(178.5)  # black's own clock, not white's


def test_chesscom_delivered_stalemate_is_exact():
    raw = chesscom_game(STALEMATE_SAN, my_color="white", my_result="stalemate", opp_result="stalemate")
    g = from_chesscom(raw, "tester")
    assert (g.outcome, g.termination) == ("draw", "stalemate")
    assert g.delivered_stalemate and not g.got_stalemated
    assert g.reached_winning and g.max_adv >= 3 and g.final_material > 0
    other = from_chesscom(chesscom_game(STALEMATE_SAN, my_color="black", my_result="stalemate",
                                        opp_result="stalemate"), "tester")
    assert other.got_stalemated and not other.delivered_stalemate and not other.reached_winning


def test_chesscom_timeout_while_ahead():
    g = from_chesscom(chesscom_game(QUEEN_UP_SAN, my_color="white", my_result="timeout", opp_result="win"), "tester")
    assert (g.outcome, g.termination) == ("loss", "timeout")
    assert g.min_clock == 0.0 and g.end_clock == 0.0 and g.time_trouble is True
    assert g.final_material >= 8 and g.reached_winning


@pytest.mark.parametrize("result, termination", [
    ("agreed", "agreement"), ("repetition", "repetition"), ("insufficient", "insufficient"),
    ("50move", "50move"), ("timevsinsufficient", "timeout_vs_insufficient"),
])
def test_chesscom_draw_codes(result, termination):
    g = from_chesscom(chesscom_game(SHORT_SAN, my_result=result, opp_result=result), "tester")
    assert (g.outcome, g.termination) == ("draw", termination)


def test_chesscom_abandoned_win():
    g = from_chesscom(chesscom_game(["e4"], my_result="win", opp_result="abandoned"), "tester")
    assert (g.outcome, g.termination, g.plies) == ("win", "abandonment", 1)


def test_chesscom_skips_variants_and_custom_setups():
    with pytest.raises(SkipGame) as e:
        from_chesscom(chesscom_game(SHORT_SAN, rules="chess960"), "tester")
    assert e.value.reason == "variant"
    custom = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"
    with pytest.raises(SkipGame):
        from_chesscom(chesscom_game(["e5"], initial_setup=custom), "tester")
    with pytest.raises(SkipGame):
        from_chesscom(chesscom_game(SHORT_SAN), "someone-else")


def test_chesscom_daily_game_ignores_clocks():
    g = from_chesscom(chesscom_game(SHORT_SAN, time_class="daily", time_control="1/86400"), "tester")
    assert g.time_class == "daily" and g.time_control == "daily" and g.base_seconds is None
    assert g.min_clock is None and g.time_trouble is None


def test_chesscom_opening_from_french_url():
    g = from_chesscom(chesscom_game(SHORT_SAN, eco_url=FRENCH), "tester")
    assert g.opening == "French Defense"


# ------------------------------------------------------------------ Lichess

def test_lichess_resign_with_trailing_clock_entry():
    # 6 plies plus one trailing entry for the side to move (white) at resignation.
    clocks = [18003, 18003, 17000, 16000, 15000, 14000, 900]
    g = from_lichess(lichess_game(SHORT_SAN, my_color="white", winner="black", status="resign", clocks=clocks), "tester")
    assert (g.color, g.outcome, g.termination) == ("white", "loss", "resignation")
    assert g.min_clock == pytest.approx(9.0)   # white's entries are the even indexes
    assert g.end_clock == pytest.approx(9.0)
    assert g.opening == "French Defense"
    assert g.url == "https://lichess.org/abcd1234"
    b = from_lichess(lichess_game(SHORT_SAN, my_color="black", winner="black", clocks=clocks), "tester")
    assert b.outcome == "win" and b.min_clock == pytest.approx(140.0) and b.url.endswith("/black")


def test_lichess_statuses():
    g = from_lichess(lichess_game(SHORT_SAN, winner=None, status="outoftime"), "tester")
    assert (g.outcome, g.termination) == ("draw", "timeout_vs_insufficient")
    g = from_lichess(lichess_game(SHORT_SAN, winner="black", status="outoftime"), "tester")
    assert (g.outcome, g.termination) == ("loss", "timeout")
    g = from_lichess(lichess_game(SHORT_SAN, winner="white", status="timeout"), "tester")
    assert g.termination == "abandonment"
    for skipped in ("aborted", "noStart", "cheat"):
        with pytest.raises(SkipGame):
            from_lichess(lichess_game(SHORT_SAN, status=skipped), "tester")


def test_lichess_ai_opponent_and_stalemate():
    g = from_lichess(lichess_game(STALEMATE_SAN, winner=None, status="stalemate", opponent={"aiLevel": 3}), "tester")
    assert g.opp_name == "Stockfish level 3" and g.opp_rating is None and g.expected is None
    assert g.delivered_stalemate and g.termination == "stalemate"


def test_lichess_correspondence_maps_to_daily():
    g = from_lichess(lichess_game(SHORT_SAN, speed="correspondence", clocks=[1, 2, 3]), "tester")
    assert g.time_class == "daily" and g.min_clock is None


def test_time_trouble_line():
    assert time_trouble_line(60) == 10.0
    assert time_trouble_line(180) == 18.0
    assert time_trouble_line(600) == 60.0
    assert time_trouble_line(None) is None
