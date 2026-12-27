"""Group openings into families so the statistics have real sample sizes.

Chess.com names every game by its exact line, e.g.
"Italian-Game-Two-Knights-Modern-Bishops-Opening-4...h6-5.c3". Grouping
by that would split 40 Italian games into 25 buckets of one or two, which
says nothing. We cut the name down to its family ("Italian Game") and keep
the long form for display.
"""
from __future__ import annotations

from typing import Tuple

# A family name ends at the first of these words.
_FAMILY_END = {"Defense", "Defence", "Opening", "Game", "Gambit", "Attack", "System"}
# ...unless the next word changes the opening entirely.
_KEEP_NEXT = {"Accepted", "Declined", "Refused"}

_POSSESSIVE = {
    "Queens": "Queen's", "Kings": "King's", "Bishops": "Bishop's",
    "Petrovs": "Petrov's", "Alekhines": "Alekhine's", "Owens": "Owen's",
    "Birds": "Bird's", "Larsens": "Larsen's", "Philidors": "Philidor's",
}
_HYPHENATED = [
    ("Caro Kann", "Caro-Kann"), ("Nimzo Indian", "Nimzo-Indian"),
    ("Semi Slav", "Semi-Slav"), ("Nimzowitsch Larsen", "Nimzowitsch-Larsen"),
    ("Blackmar Diemer", "Blackmar-Diemer"), ("Bogo Indian", "Bogo-Indian"),
]


def _pretty(words) -> str:
    text = " ".join(_POSSESSIVE.get(w, w) for w in words)
    for plain, nice in _HYPHENATED:
        text = text.replace(plain, nice)
    return text


def family_from_chesscom_url(url: str) -> Tuple[str, str]:
    """('Italian Game', 'Italian Game Two Knights Modern Bishops Opening')."""
    slug = (url or "").rstrip("/").rsplit("/", 1)[-1]
    if not slug:
        return "Unknown opening", ""
    words = []
    for token in slug.split("-"):
        # Move notation ("4...h6", "e4", "1") marks the end of the name.
        if any(ch.isdigit() for ch in token) or "." in token or not token:
            break
        words.append(token)
    if not words:
        return "Unknown opening", ""

    end = next((i for i, w in enumerate(words) if w in _FAMILY_END), None)
    if end is None:
        family = words[:3]
    else:
        family = words[: end + 1]
        if end + 1 < len(words) and words[end + 1] in _KEEP_NEXT:
            family.append(words[end + 1])
    return _pretty(family), _pretty(words)


def family_from_lichess_name(name: str) -> Tuple[str, str]:
    """Lichess already writes 'Sicilian Defense: Closed'; the family is before the colon."""
    name = (name or "").strip()
    if not name or name == "?":
        return "Unknown opening", ""
    family = name.split(":", 1)[0].split(",", 1)[0].strip()
    return family, name
