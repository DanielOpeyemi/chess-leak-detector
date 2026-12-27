#!/usr/bin/env bash
# Builds the website into rust/site: plain files for any static host.
#   ./build.sh https://your-site.netlify.app
# Needs Rust with the wasm32-unknown-unknown target and wasm-bindgen-cli 0.2.131.
set -euo pipefail
cd "$(dirname "$0")"
SITE_URL="${1:-}"; SITE_URL="${SITE_URL%/}"
cargo build --release --target wasm32-unknown-unknown -p chess-leaks-web
rm -rf site && mkdir site
wasm-bindgen --target web --no-typescript --out-dir site --out-name app target/wasm32-unknown-unknown/release/chess_leaks_web.wasm
if command -v wasm-opt >/dev/null; then
  wasm-opt -Os --enable-bulk-memory --enable-reference-types --enable-multivalue --enable-mutable-globals --enable-nontrapping-float-to-int --enable-sign-ext --strip-debug --strip-producers site/app_bg.wasm -o site/small.wasm && mv site/small.wasm site/app_bg.wasm || rm -f site/small.wasm
fi
cp -r static/. site/
cp ../LICENSE site/LICENSE.txt
sed -i.bak "s#{{SITE}}#${SITE_URL}#g" site/index.html && rm site/index.html.bak
# the GPL asks for the source to travel with the program
(cd .. && zip -qr - rust LICENSE -x 'rust/target/*' 'rust/site/*' 'rust/testdata/*' '*/__pycache__/*') > site/source.zip
du -sh site && ls -la site
