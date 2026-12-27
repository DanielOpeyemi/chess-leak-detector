# Chess Leak Detector

Finds the habits that keep costing you games. Point it at a Chess.com or Lichess username and it downloads the full game history, replays every move, and reports the patterns that are leaking rating: losing on the clock, letting won positions slip, a bad opening, tilt, late-night play. Each finding comes with how many points it cost, a concrete fix, and links to the exact games behind it.

**Live site: [cozy-monstera-29b004.netlify.app](https://cozy-monstera-29b004.netlify.app/)**. No login or install, and there's a demo report if you don't play.

![The report's overview page, showing a simulated player](docs/overview.jpg)

The website is written in Rust and runs entirely in the visitor's browser as WebAssembly. Pictures show the built-in simulated player.

| The leaks page | When you play |
|---|---|
| ![Each leak with its cost, a fix and games to review](docs/leaks.jpg) | ![A map of the week and score by habit](docs/habits.jpg) |

## What it finds

Findings are marked the way chess books annotate moves: `??` serious, `?` clear, `?!` worth watching, `!` working well.

| Leak | How it's detected |
|---|---|
| Losing on the clock | Share of losses by timeout, and how many came while you were level or ahead on material |
| Letting winning positions slip | Games where you held a 3+ point material lead for two full moves and didn't win |
| Stalemating won positions | Exact: the final board is stalemate with your opponent to move |
| Weak openings | Each opening family per color against your other openings, allowing for opponent ratings, with a false-discovery-rate correction |
| Weaker with one color | Gap between your White and Black results, allowing for opponent ratings, beyond White's natural first-move edge |
| Tilt | Score against the rating prediction in the next game after a loss, within the same sitting |
| Fading in long sittings | Score against the rating prediction from game 7 of a sitting onward, compared with games 1-3 |
| Late-night games | Score against the rating prediction between midnight and 6 am in your own time zone |
| Dropping points to weaker players | Actual score against the Elo prediction for opponents rated 100+ below you |

It also shows what's working (best openings, clean conversions, good clock handling) and a full set of charts: rating over time, results by color and time control, how your games end, every opening you play, time of day, opponent strength, and clock trouble.

## Two versions of the same analysis

- **`rust/` is the website.** The interface ([Leptos](https://leptos.dev)), the downloads and the whole analysis are Rust compiled to WebAssembly. A visitor downloads about 430 KB compressed. In a browser test, 1,500 games were analyzed in about a second, not counting real download time.
- **`chess_leaks/` is the Python original.** It still runs as a local web app and a command-line tool, and it checks the Rust: `rust/parity.py` runs the same games through both and compares the reports field by field (72 simulated players, 46,216 games, 78,692 values, no differences).

## What makes it more than a stats page

**It replays every game.** Most "chess stats" tools only read results. This one plays each game out and tracks the material balance and both clocks move by move, which is what makes leaks like "you flagged while up a rook" or "you were a piece up and lost" visible without running an engine.

**It allows for who you played.** Every game is scored against what the Elo formula predicts from both ratings, and the habits are compared on that. Without it, a player whose long sessions are tournaments (where the opponents get stronger every round) looks like they fade late, and an opening saved for weaker opponents looks like a weapon. Checked on real data: in a top grandmaster's 1,855 recent games, plain scores flagged a serious "fading in long sessions" leak, even though he scored about what the ratings predicted overall (1.1 percentage points under).

**It doesn't report noise.** Five habits are checked for every player, so each has to clear the 1% significance level against your own games where it doesn't happen. Openings are tested together with Benjamini-Hochberg false-discovery-rate control, because testing a dozen openings at p < 0.05 would flag one by luck about half the time. `scripts/null_model.py` checks this directly: across 600 simulated players with no weaknesses planted, about 1 in 20 gets a false alarm from the habit checks, which is the rate the 1% bar is set for. The test suite checks a smaller version, and that a simulated player's planted weaknesses are each found.

**It ranks by impact.** Every leak carries an estimate of the points it cost you, so the report leads with what's worth fixing first.

**It's built against the real APIs.** Field names, result codes, PGN headers, clock formats and the Lichess clock layout were checked against live Chess.com and Lichess responses, and `scripts/smoke_live.py` cross-checks every parsed game against the site's own records.

## Build the website

Needs Rust with the `wasm32-unknown-unknown` target, and `wasm-bindgen-cli` 0.2.131. `wasm-opt` is optional and makes the download smaller.

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.131
cd rust
./build.sh https://your-site.example    # writes plain files to rust/site
```

Put `rust/site` on any static host. On Netlify, drag the folder onto the project's Deploys page. The address you pass in is used for the link-preview image.

There's no server to run: the visitor's browser downloads the games straight from Chess.com or Lichess. The site sets no cookies and runs no analytics. Its [privacy page](rust/static/privacy.html) says what it does with data.

## Run the Python version

Needs Python 3.9 or newer.

**macOS / Linux**

```bash
cd chess-leaks
python3 -m venv .venv
source .venv/bin/activate
pip install -r requirements.txt
python app.py
```

**Windows (PowerShell)**

```powershell
cd chess-leaks
py -m venv .venv
.venv\Scripts\Activate.ps1
pip install -r requirements.txt
python app.py
```

Your browser opens at http://localhost:8000. Enter a username, or click **See a demo report** to explore with a simulated player (no internet needed). From a report you can **Download report** to get a single self-contained HTML file that opens anywhere, offline, with no server.

Handy for demos: `http://localhost:8000/?site=chesscom&user=YOUR_NAME&months=6` starts an analysis straight away.

### Command line

```bash
python main.py --user YOUR_NAME                 # Chess.com, last 6 months
python main.py --user YOUR_NAME --site lichess  # Lichess
python main.py --demo                           # simulated player, offline
python main.py --user YOUR_NAME --deep          # adds a Stockfish pass (brew install stockfish)
```

Writes `output/report.md` and `output/report.json`.

## How it works

```mermaid
flowchart LR
    A[Chess.com / Lichess<br>public APIs] -->|download| B[Raw games]
    B -->|replay every move| C[Games with<br>material + clocks]
    C -->|significance tests| D[Report]
    D --> E[Dashboard]
    D --> F[Python command line]
```

| Rust file | Job |
|---|---|
| `rust/core/src/parse.rs` | Both sites' games into one `Game` type, replayed move by move |
| `rust/core/src/analyze.rs` | The leak checks, strengths and chart data |
| `rust/core/src/stats.rs` | The significance tests |
| `rust/web/src/fetch.rs` | Downloads from Chess.com and Lichess in the browser |
| `rust/web/src/charts.rs` | Every chart, drawn by hand as SVG and HTML |
| `rust/web/src/shell.rs`, `pages.rs`, `landing.rs` | The sidebar and cards, the report pages, the front page |

| Python module | Job |
|---|---|
| `chess_leaks/fetch.py` | Pulls monthly archives (Chess.com) or the NDJSON export stream (Lichess), with retries and an on-disk cache that falls back to the last good copy if the network drops |
| `chess_leaks/parse.py` | Normalizes both sites into one `Game` model in a single pass over the moves: outcome, termination, clocks, material swings, stalemates |
| `chess_leaks/openings.py` | Groups Chess.com's very specific opening names into families so samples are big enough to mean something |
| `chess_leaks/stats.py` | Welch z-test on per-game scores (or score minus the Elo prediction) and Benjamini-Hochberg FDR, with no heavy dependencies |
| `chess_leaks/analyze.py` | The detectors, strengths, chart data and report assembly |
| `chess_leaks/pipeline.py` | The network-free core: validate, parse, build the report |
| `chess_leaks/api.py` | FastAPI app: JSON endpoint, Server-Sent Events stream for live progress, demo endpoint, static dashboard |
| `chess_leaks/browser.py` | Entry point for the older browser build, which ran this Python in [Pyodide](https://pyodide.org) |
| `web/` | The Python version's dashboard: plain HTML, CSS and JavaScript with hand-built SVG charts, light and dark themes, no build step |

### API

| Endpoint | Returns |
|---|---|
| `GET /api/analyze?username=&site=chesscom&months=6&tz=America/New_York` | Full report as JSON |
| `GET /api/analyze/stream?...` | The same, as Server-Sent Events: `progress` events, then `result` or `failure` |
| `GET /api/demo` | Report for the simulated demo player |
| `GET /api/health` | `{"status": "ok"}` |

## Tests

```bash
pip install -r requirements-dev.txt
pytest                                   # 54 Python tests, no network needed
python scripts/smoke_live.py YOUR_NAME   # live check against the real API

cd rust
cargo test --release -p chess-leaks-core # Rust analysis
cargo build --release -p chess-leaks-core && python parity.py   # Rust against Python
python e2e.py                            # the built website in a real browser (needs Playwright)
```

The Python suite covers parsing for both sites (including exact stalemate detection and clock attribution), each detector against planted and null simulated players, the API and its streaming endpoint, the fetch layer's caching and error handling, and the in-browser entry point (including a check that it never needs server-only packages). It runs on Python 3.9 through 3.13.

## Roadmap

- Move-time analysis: find the moments in a game where fast moves turn into blunders
- Endgame conversion by material type (rook endings, minor-piece endings)
- Track a leak over time to show whether a fix is working

## Credits

Game data comes from the [Chess.com Published-Data API](https://www.chess.com/news/view/published-data-api) and the [Lichess API](https://lichess.org/api). Chess Leak Detector is an independent project, not affiliated with or endorsed by Chess.com or Lichess. The website uses Leptos, [shakmaty](https://github.com/niklasf/shakmaty) and the Geist font; the Python version uses python-chess, FastAPI, requests, Literata and Schibsted Grotesk. All three fonts are under the SIL Open Font License.

## License

GPL-3.0-or-later (see `LICENSE`), the same license as shakmaty and python-chess, the chess libraries it's built on. Third-party notices are in `rust/static/licenses.txt` and `web/licenses.txt`.
