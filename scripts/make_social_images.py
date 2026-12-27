"""Render the link-preview image (web/og-image.png, 1200x630) and the
home-screen icon (web/apple-touch-icon.png, 180x180) with the site's own
fonts and colors. Needs Playwright:  pip install playwright && playwright install chromium

    python scripts/make_social_images.py
"""
import base64
from pathlib import Path

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parent.parent


def font_url(name: str) -> str:
    data = base64.b64encode((ROOT / "web" / "fonts" / name).read_bytes()).decode()
    return "data:font/woff2;base64," + data


FACES = """
@font-face { font-family: Literata; font-weight: 200 900; src: url("%s") format("woff2"); }
@font-face { font-family: Schibsted; font-weight: 400 900; src: url("%s") format("woff2"); }
* { box-sizing: border-box; margin: 0; }
""" % (font_url("literata.woff2"), font_url("schibsted-grotesk.woff2"))

CARD = FACES + """
body { width: 1200px; height: 630px; background: #1f3864; color: #fff; font-family: Schibsted, sans-serif;
       display: grid; grid-template-columns: 1fr 510px; gap: 44px; align-items: center; padding: 0 60px 0 72px; }
.mark { width: 84px; height: 84px; border-radius: 20px; background: #fff; color: #1f3864; display: grid; place-items: center;
        font: 700 42px/1 Literata, serif; letter-spacing: -0.06em; }
h1 { margin-top: 34px; font: 600 74px/1.02 Literata, serif; letter-spacing: -0.03em; }
.sub { margin-top: 22px; font: 400 30px/1.35 Literata, serif; color: #cad7ee; max-width: 15em; }
.sites { margin-top: 30px; font-size: 22px; color: #9fb4d9; }
.card { background: #fff; color: #141a22; border-radius: 18px; padding: 34px 34px 30px; box-shadow: 0 30px 60px -30px rgba(0,0,0,.6); }
.row { display: grid; grid-template-columns: 64px 1fr; gap: 6px; align-items: baseline; }
.row + .row { margin-top: 26px; }
.g { font: 700 38px/1 Literata, serif; letter-spacing: -0.06em; }
.t { font: 600 25px/1.2 Literata, serif; }
.d { margin-top: 4px; font-size: 19px; color: #485263; }
.high { color: #b3261e; } .medium { color: #95600a; } .good { color: #1d7650; }
"""

CARD_HTML = """<!doctype html><html><head><meta charset="utf-8"><style>STYLE</style></head><body>
<div>
  <div class="mark">??</div>
  <h1>Chess Leak Detector</h1>
  <p class="sub">Finds the habits that keep costing you games.</p>
  <p class="sites">For Chess.com and Lichess players</p>
</div>
<div class="card">
  <div class="row"><span class="g high">??</span><div><div class="t">Losing on the clock</div><div class="d">34% of losses were on time</div></div></div>
  <div class="row"><span class="g medium">?</span><div><div class="t">The French Defense as Black</div><div class="d">25% score over 68 games</div></div></div>
  <div class="row"><span class="g high">??</span><div><div class="t">Tilting after losses</div><div class="d">42% in the game after a loss</div></div></div>
  <div class="row"><span class="g good">!</span><div><div class="t">The Italian Game as White</div><div class="d">66% over 109 games</div></div></div>
</div>
</body></html>""".replace("STYLE", CARD)

ICON_HTML = """<!doctype html><html><head><meta charset="utf-8"><style>%s
body { width: 180px; height: 180px; background: #1f3864; display: grid; place-items: center;
       font: 700 92px/1 Literata, serif; letter-spacing: -0.06em; color: #fff; }
</style></head><body>??</body></html>""" % FACES


def main() -> None:
    with sync_playwright() as p:
        browser = p.chromium.launch()
        for html, size, name in ((CARD_HTML, (1200, 630), "og-image.png"), (ICON_HTML, (180, 180), "apple-touch-icon.png")):
            page = browser.new_page(viewport={"width": size[0], "height": size[1]}, device_scale_factor=1)
            page.set_content(html, wait_until="load")
            page.evaluate("document.fonts.ready.then(() => [...document.fonts].map(f => f.status))")
            page.wait_for_timeout(300)
            page.screenshot(path=str(ROOT / "web" / name))
            print("wrote web/%s" % name)
        browser.close()


if __name__ == "__main__":
    main()
