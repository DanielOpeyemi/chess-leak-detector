# Notes for working on this repo

- `rust/` is the deployed website. `rust/core` is the analysis (tested natively), `rust/web` is the Leptos app, `rust/static` holds styles, page shell and legal pages. Build with `rust/build.sh <site url>`.
- `chess_leaks/` is the Python original: a local web app (`python app.py`), a command line (`python main.py --demo`) and the reference for the Rust.
- A change to a leak check goes in both `chess_leaks/analyze.py` and `rust/core/src/analyze.rs`. Then, in `rust/`, run `cargo build --release -p chess-leaks-core && python parity.py`. It must report 0 different.
- Every new check needs a planted test (it finds the leak) and a null test (it stays quiet when nothing is planted). `python scripts/null_model.py` measures false alarms.
- Comparisons allow for opponent strength (`_versus` / `versus`): each game counts as its score minus the Elo prediction. Below 90% rated games they fall back to plain scores.
- Python stays 3.9 compatible. New runtime dependencies need a good reason.
- Don't pass `--all-features` to `wasm-opt`: it emits encodings browsers don't accept yet.
- Lichess: one request at a time, and no quick retry after a 429. Keep the "not affiliated" line in the footer.
- No cookies, storage or analytics on the site. If that changes, `rust/static/privacy.html` changes with it.
- UI copy is plain, sentence case, and says what happens. Severity marks: `??` serious, `?` clear, `?!` worth watching, `!` strength.
