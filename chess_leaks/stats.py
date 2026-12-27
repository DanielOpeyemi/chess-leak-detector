"""Small statistics helpers, kept separate so the leak logic reads plainly.

A chess result is a number per game (1, 0.5 or 0), so "does this group of
games score worse than that one?" is a difference of means. We use a
Welch z-test on per-game scores: no extra dependencies, and honest about
sample size: 40 games at 30% is a finding, 6 games at 30% is noise.
"""
from __future__ import annotations

import math
from typing import Dict, List, Optional, Sequence


def mean_var(values: Sequence[float]):
    n = len(values)
    if n == 0:
        return 0.0, 0.0
    m = sum(values) / n
    if n < 2:
        return m, 0.25
    var = sum((v - m) ** 2 for v in values) / (n - 1)
    return m, max(var, 0.01)  # floor: a perfect 10/10 streak still has uncertainty


def two_sided_p(z: float) -> float:
    return math.erfc(abs(z) / math.sqrt(2.0))


def compare(a: Sequence[float], b: Sequence[float]) -> Optional[Dict]:
    """Compare mean of `a` to mean of `b`.

    Returns delta (a - b, in percentage points), z, two-sided p, and
    `points_lost`: how many points group `a` dropped relative to scoring at
    group `b`'s rate. Negative points_lost means `a` gained points.
    """
    na, nb = len(a), len(b)
    if na < 2 or nb < 2:
        return None
    ma, va = mean_var(a)
    mb, vb = mean_var(b)
    se = math.sqrt(va / na + vb / nb) or 1e-9
    z = (ma - mb) / se
    return {
        "a_pct": round(100 * ma, 1),
        "b_pct": round(100 * mb, 1),
        "delta_pts": round(100 * (ma - mb), 1),
        "z": round(z, 2),
        "p": round(two_sided_p(z), 4),
        "points_lost": round((mb - ma) * na, 1),
        "n_a": na,
        "n_b": nb,
        "se": se,
    }


def one_sample(values: Sequence[float], target: float = 0.0) -> Optional[Dict]:
    """Is the mean of `values` different from `target`?"""
    n = len(values)
    if n < 2:
        return None
    m, v = mean_var(values)
    se = math.sqrt(v / n) or 1e-9
    z = (m - target) / se
    return {"mean": m, "z": round(z, 2), "p": round(two_sided_p(z), 4), "n": n}


def benjamini_hochberg(pvalues: Sequence[float], q: float = 0.10) -> List[bool]:
    """Which tests are discoveries at false-discovery rate q.

    Testing a dozen openings at p < 0.05 each would flag one by pure luck
    about half the time. Benjamini-Hochberg keeps the expected share of
    false findings among the flagged ones at q, while staying far less
    conservative than Bonferroni.
    """
    m = len(pvalues)
    order = sorted(range(m), key=lambda i: pvalues[i])
    cutoff = -1
    for rank, i in enumerate(order, start=1):
        if pvalues[i] <= rank / m * q:
            cutoff = rank
    keep = [False] * m
    for rank, i in enumerate(order, start=1):
        if rank <= cutoff:
            keep[i] = True
    return keep
