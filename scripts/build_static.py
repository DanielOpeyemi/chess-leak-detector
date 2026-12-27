"""Build the no-server version of the app into site/.

    python scripts/build_static.py

The result is plain files: upload the folder to GitHub Pages, Netlify,
Cloudflare Pages or any static host and share the link. Visitors need
nothing installed. Their browser downloads the games from Chess.com or
Lichess and runs this repo's Python analysis inside Pyodide (CPython
compiled to WebAssembly), so there is no server to run or pay for.

Pyodide itself is bundled into the site by default (fetched once with npm),
so the deployed site depends on nothing but its own host.

Options:
  --out DIR             where to write (default: site)
  --site-url URL        the site's public address, e.g. https://chess-leaks.netlify.app;
                        makes the link-preview image URL absolute, which some apps need
  --pyodide-dir DIR     use this unpacked Pyodide instead of fetching it
  --pyodide-cdn         don't bundle Pyodide; load it from jsDelivr instead
"""
from __future__ import annotations

import argparse
import json
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))

from chess_leaks import __version__  # noqa: E402
from chess_leaks.demo import demo_report  # noqa: E402

# Modules the browser needs. Everything here must run without requests/fastapi.
BROWSER_MODULES = ["__init__", "models", "openings", "parse", "stats", "analyze", "pipeline", "browser"]
WHEELS = ["chess==1.11.2", "tzdata"]  # pure-Python wheels unpacked straight into Pyodide
PYODIDE_VERSION = "0.29.5"
PYODIDE_FILES = ["pyodide.js", "pyodide.asm.js", "pyodide.asm.wasm", "python_stdlib.zip", "pyodide-lock.json"]


def fetch_pyodide(dest: Path) -> None:
    """Copy the Pyodide core (about 12 MB) out of its npm package."""
    npm = shutil.which("npm")
    if not npm:
        raise SystemExit("npm is needed to bundle Pyodide. Install Node.js, or pass --pyodide-cdn.")
    with tempfile.TemporaryDirectory() as tmp:
        subprocess.run([npm, "pack", "pyodide@%s" % PYODIDE_VERSION, "--silent"], cwd=tmp, check=True,
                       stdout=subprocess.DEVNULL)
        tgz = next(Path(tmp).glob("pyodide-*.tgz"))
        dest.mkdir(parents=True)
        with tarfile.open(tgz) as tar:
            for name in PYODIDE_FILES:
                member = tar.getmember("package/" + name)
                with tar.extractfile(member) as src, open(dest / name, "wb") as out:
                    shutil.copyfileobj(src, out)


def build_wheels(dest: Path) -> list:
    dest.mkdir(parents=True, exist_ok=True)
    for spec in WHEELS:
        subprocess.run([sys.executable, "-m", "pip", "wheel", spec, "--no-deps", "-q", "-w", str(dest)], check=True)
    names = sorted(p.name for p in dest.glob("*.whl"))
    for name in names:
        if not name.endswith("-none-any.whl"):
            raise SystemExit("%s is not a pure-Python wheel; Pyodide can't use it" % name)
    return names


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", default="site")
    ap.add_argument("--pyodide-dir", help="use this unpacked Pyodide instead of fetching it")
    ap.add_argument("--pyodide-cdn", action="store_true", help="load Pyodide from jsDelivr, don't bundle it")
    ap.add_argument("--site-url", help="public address of the site, for absolute link-preview URLs")
    args = ap.parse_args()

    out = (ROOT / args.out).resolve()
    if out.exists():
        shutil.rmtree(out)
    shutil.copytree(ROOT / "web", out)

    head_extra = ['<meta name="chess-leaks-mode" content="static">']
    if not args.pyodide_cdn:
        if args.pyodide_dir:
            (out / "pyodide").mkdir()
            for name in PYODIDE_FILES:
                shutil.copy2(Path(args.pyodide_dir) / name, out / "pyodide" / name)
        else:
            fetch_pyodide(out / "pyodide")
        head_extra.append('<meta name="chess-leaks-pyodide" content="pyodide/">')
    index = out / "index.html"
    html = index.read_text(encoding="utf-8")
    html = html.replace("<meta charset=\"utf-8\">", "<meta charset=\"utf-8\">\n  " + "\n  ".join(head_extra), 1)
    if args.site_url:
        base = args.site_url.rstrip("/") + "/"
        html = html.replace('content="og-image.png"', 'content="%sog-image.png"' % base)
        html = html.replace('<meta property="og:type"', '<meta property="og:url" content="%s">\n  <meta property="og:type"' % base, 1)
    index.write_text(html, encoding="utf-8")
    shutil.copy2(ROOT / "LICENSE", out / "LICENSE.txt")  # GPL text, referenced by licenses.txt

    py = out / "py"
    py.mkdir()
    package = "chess_leaks-%s.zip" % __version__
    with zipfile.ZipFile(py / package, "w", zipfile.ZIP_DEFLATED) as zf:
        for name in BROWSER_MODULES:
            zf.write(ROOT / "chess_leaks" / ("%s.py" % name), "chess_leaks/%s.py" % name)
    wheels = build_wheels(py)
    (py / "manifest.json").write_text(json.dumps({"package": package, "wheels": wheels}, indent=2))

    (out / "demo.json").write_text(json.dumps(demo_report("America/New_York")), encoding="utf-8")
    (out / ".nojekyll").write_text("")  # GitHub Pages: serve files as-is

    total = sum(p.stat().st_size for p in out.rglob("*") if p.is_file())
    shown = out.relative_to(ROOT) if out.is_relative_to(ROOT) else out
    print("Built %s (%.1f MB, %s)" % (shown, total / 1e6,
                                      "Pyodide from jsDelivr" if args.pyodide_cdn else "Pyodide bundled"))
    print("Preview it:  python -m http.server 8080 --directory %s" % shown)


if __name__ == "__main__":
    main()
