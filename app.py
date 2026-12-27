"""Start the chess-leaks web app.

    python app.py              # http://127.0.0.1:8000, opens your browser
    python app.py --port 8080 --no-browser
"""
from __future__ import annotations

import argparse
import logging
import threading
import webbrowser


def main() -> None:
    parser = argparse.ArgumentParser(description="Run the chess-leaks web app.")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=8000)
    parser.add_argument("--no-browser", action="store_true", help="don't open a browser tab")
    args = parser.parse_args()

    try:
        import uvicorn
    except ImportError:
        raise SystemExit("Missing dependencies. Run:  pip install -r requirements.txt")

    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(name)s: %(message)s")
    url = "http://%s:%d" % ("localhost" if args.host in ("127.0.0.1", "0.0.0.0") else args.host, args.port)
    print("\n  chess-leaks is running at %s  (Ctrl+C to stop)\n" % url)
    if not args.no_browser:
        threading.Timer(1.2, lambda: webbrowser.open(url)).start()
    uvicorn.run("chess_leaks.api:app", host=args.host, port=args.port, log_level="warning")


if __name__ == "__main__":
    main()
