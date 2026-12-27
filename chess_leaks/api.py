"""HTTP API and web UI.

  GET /api/health                 liveness check
  GET /api/analyze                full report as JSON
  GET /api/analyze/stream         same, as Server-Sent Events with live progress
  GET /api/demo                   report for a synthetic demo player (no network)
  GET /                           the dashboard (static files in /web)

Run with:  python app.py   (or: uvicorn chess_leaks.api:app)
"""
from __future__ import annotations

import json
import logging
import queue
import threading
from pathlib import Path
from typing import Iterator, Optional

from fastapi import FastAPI, Query
from fastapi.responses import JSONResponse, StreamingResponse
from fastapi.staticfiles import StaticFiles

from . import __version__, service
from .demo import demo_report

log = logging.getLogger(__name__)
WEB_DIR = Path(__file__).resolve().parent.parent / "web"

app = FastAPI(title="chess-leaks", version=__version__,
              description="Find the recurring weaknesses in a player's Chess.com or Lichess games.")


def _error(message: str, status: int) -> JSONResponse:
    return JSONResponse({"error": message}, status_code=status)


@app.get("/api/health")
def health() -> dict:
    return {"status": "ok", "version": __version__}


@app.get("/api/demo")
def demo(tz: str = "America/New_York") -> dict:
    return demo_report(tz)


@app.get("/api/analyze")
def analyze(username: str = Query(..., max_length=40), site: str = "chesscom",
            months: int = Query(6, ge=1, le=24), tz: str = "UTC",
            max_games: int = Query(1500, ge=50, le=4000)):
    try:
        return service.run(site, username, months, tz=tz, max_games=max_games)
    except service.AnalysisError as exc:
        return _error(str(exc), exc.status_code)
    except Exception:
        log.exception("analysis failed for %s/%s", site, username)
        return _error("Something went wrong while analyzing these games. Please try again.", 500)


def _sse(event: str, payload: dict) -> str:
    return "event: %s\ndata: %s\n\n" % (event, json.dumps(payload, separators=(",", ":")))


@app.get("/api/analyze/stream")
def analyze_stream(username: str = Query(..., max_length=40), site: str = "chesscom",
                   months: int = Query(6, ge=1, le=24), tz: str = "UTC",
                   max_games: int = Query(1500, ge=50, le=4000)):
    events: "queue.Queue[Optional[str]]" = queue.Queue()

    def progress(stage: str, message: str, fraction: Optional[float] = None) -> None:
        events.put(_sse("progress", {"stage": stage, "message": message, "fraction": fraction}))

    def work() -> None:
        try:
            report = service.run(site, username, months, tz=tz, max_games=max_games, progress=progress)
            events.put(_sse("result", report))
        except service.AnalysisError as exc:
            events.put(_sse("failure", {"error": str(exc), "status": exc.status_code}))
        except Exception:
            log.exception("analysis failed for %s/%s", site, username)
            events.put(_sse("failure", {"error": "Something went wrong while analyzing these games. "
                                                 "Please try again.", "status": 500}))
        finally:
            events.put(None)

    threading.Thread(target=work, daemon=True).start()

    def stream() -> Iterator[str]:
        yield ": connected\n\n"
        while True:
            try:
                item = events.get(timeout=15)
            except queue.Empty:
                yield ": keep-alive\n\n"  # stops proxies from closing a quiet connection
                continue
            if item is None:
                return
            yield item

    return StreamingResponse(stream(), media_type="text/event-stream",
                             headers={"Cache-Control": "no-cache", "X-Accel-Buffering": "no"})


if WEB_DIR.is_dir():
    app.mount("/", StaticFiles(directory=str(WEB_DIR), html=True), name="web")
