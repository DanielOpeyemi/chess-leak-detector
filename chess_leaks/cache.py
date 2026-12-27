"""A small on-disk cache for API responses.

Past months of Chess.com games never change, so they're kept for good.
Anything that can change (the current month, the archive list, Lichess
exports) is reused for a few minutes. If the network fails, a stale copy
is better than an error, which keeps a live demo working even when the
upstream API hiccups.
"""
from __future__ import annotations

import hashlib
import json
import os
import time
from pathlib import Path
from typing import Any, Optional, Tuple

DEFAULT_DIR = Path(os.environ.get("CHESS_LEAKS_CACHE", Path(__file__).resolve().parent.parent / ".cache"))


class DiskCache:
    def __init__(self, directory: Optional[Path] = None, enabled: bool = True):
        self.dir = Path(directory or DEFAULT_DIR)
        self.enabled = enabled and os.environ.get("CHESS_LEAKS_NO_CACHE") != "1"

    def _path(self, key: str) -> Path:
        return self.dir / (hashlib.sha1(key.encode("utf-8")).hexdigest() + ".json")

    def get(self, key: str) -> Optional[Tuple[Any, float]]:
        """Return (data, age_in_seconds) or None."""
        if not self.enabled:
            return None
        path = self._path(key)
        try:
            with path.open("r", encoding="utf-8") as fh:
                blob = json.load(fh)
            return blob["data"], time.time() - blob["saved_at"]
        except (OSError, ValueError, KeyError):
            return None

    def put(self, key: str, data: Any) -> None:
        if not self.enabled:
            return
        try:
            self.dir.mkdir(parents=True, exist_ok=True)
            tmp = self._path(key).with_suffix(".tmp")
            with tmp.open("w", encoding="utf-8") as fh:
                json.dump({"key": key, "saved_at": time.time(), "data": data}, fh)
            os.replace(tmp, self._path(key))
        except OSError:
            pass  # a cache that can't write is just a slower run, never an error
