"""Drives the built site in a real browser, with stand-ins for the two game
APIs. Needs: pip install playwright chess, and ./build.sh first."""
import asyncio, json, subprocess, sys, time
from pathlib import Path

from playwright.async_api import async_playwright

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from parity import raw_case  # noqa: E402

PORT = 8127
URL = "http://localhost:%d/" % PORT
CORS = {"Access-Control-Allow-Origin": "*"}


async def main():
    now = int(time.time())
    cc = raw_case("chesscom", 3, 1500)
    for i, g in enumerate(cc):
        g["end_time"] = now - (len(cc) - i) * 5000
    months = {}
    for g in cc:
        months.setdefault(time.strftime("%Y/%m", time.gmtime(g["end_time"])), []).append(g)
    li = raw_case("lichess", 4, 120)
    for i, g in enumerate(li):
        g["lastMoveAt"] = (now - (len(li) - i) * 3000) * 1000
    seen, problems = [], []

    async def api(route):
        url = route.request.url
        seen.append(url)
        reply = lambda body, status=200: route.fulfill(status=status, headers=CORS, body=body if isinstance(body, str) else json.dumps(body))
        if "nobody" in url:
            return await reply({}, 404)
        if "slowpoke" in url:
            await asyncio.sleep(3)
            return await reply({}, 500)
        if url.endswith("/archives"):
            return await reply({"archives": ["https://api.chess.com/pub/player/tester/games/" + m for m in sorted(months)]})
        if "/games/20" in url:
            return await reply({"games": months["/".join(url.split("/")[-2:])]})
        if "api.chess.com" in url:
            return await reply({"username": "tester", "url": "https://www.chess.com/member/Tester", "title": "FM"})
        if "/api/games/user" in url:
            return await reply("\n".join(json.dumps(g) for g in li) + "\n")
        return await reply({"username": "Tester"})

    async with async_playwright() as p:
        browser = await p.chromium.launch()
        ctx = await browser.new_context(viewport={"width": 1440, "height": 900}, accept_downloads=True, timezone_id="America/New_York")
        await ctx.route("https://api.chess.com/**", api)
        await ctx.route("https://lichess.org/**", api)
        page = await ctx.new_page()
        page.on("pageerror", lambda e: problems.append(str(e)))
        page.on("console", lambda m: problems.append(m.text) if m.type == "error" and "status of" not in m.text else None)

        def check(name, ok):
            print("ok  " if ok else "FAIL", name)
            if not ok:
                problems.append(name)

        await page.goto(URL)
        await page.click("text=Analyze games")
        check("empty username is explained", "Enter the username" in await page.inner_text("#form-error"))
        await page.fill("input[name=username]", "nobody-here")
        await page.click("text=Analyze games")
        await page.wait_for_selector("#form-error:has-text('no player with that username')")
        check("unknown player is explained and the name is kept", await page.input_value("input[name=username]") == "nobody-here")

        t = time.time()
        await page.fill("input[name=username]", "tester")
        await page.click("text=Analyze games")
        await page.wait_for_selector(".bento.split")
        print("     1,500 Chess.com games in %.1fs" % (time.time() - t))
        check("player and title shown", "Tester" in await page.inner_text("h1") and "FM" in await page.inner_text("h1"))
        await page.wait_for_timeout(1800)
        total = await page.inner_text(".who p")
        check("games counted: " + total.replace("\n", " "), "games" in total and "left out" in total)
        check("address can be shared", "user=tester" in page.url)
        before = len(seen)
        await page.select_option(".period select", "1")
        await page.wait_for_timeout(1500)
        check("shorter period is instant, no new download", len(seen) == before and await page.inner_text(".who p") != total)
        await page.select_option(".period select", "12")
        await page.wait_for_timeout(2500)
        check("longer period downloads again", len(seen) > before)
        for name in ("Leaks", "Openings", "Habits", "Games", "How it works"):
            await page.click(".sidebar .nav:has-text('%s')" % name)
            await page.wait_for_timeout(300)
            check("page: " + name, await page.inner_text("h1") == name)
        await page.go_back()
        await page.wait_for_timeout(300)
        check("browser Back works", await page.inner_text("h1") == "Games")

        async with page.expect_download() as d:
            await page.click("text=Save report")
        saved = Path("/tmp/saved.html")
        await (await d.value).save_as(saved)
        offline = await browser.new_context(viewport={"width": 1280, "height": 900}, offline=True)
        copy = await offline.new_page()
        await copy.goto(saved.as_uri())
        await copy.wait_for_timeout(500)
        text = await copy.inner_text("body")
        check("saved report works offline (%d KB)" % (saved.stat().st_size // 1024), all(w in text for w in ("Tester", "Openings", "Habits", "When you play")))
        await copy.screenshot(path="/tmp/saved.png", full_page=True)

        await page.click(".site-swap", force=True) if await page.is_visible(".site-swap") else None
        await page.keyboard.press("Control+k")
        await page.click(".site-swap")
        await page.fill("#quick", "Tester")
        await page.keyboard.press("Enter")
        await page.wait_for_selector(".player:has-text('Lichess profile')")
        check("Lichess from the sidebar search", "site=lichess" in page.url)
        await page.fill("#quick", "slowpoke")
        await page.keyboard.press("Enter")
        await page.wait_for_selector("text=games replayed")
        await page.screenshot(path="/tmp/working.png")
        await page.click("text=Cancel")
        check("cancel returns to the front page", await page.is_visible("text=Where your rating leaks."))
        await page.wait_for_timeout(3500)
        check("a cancelled download stays cancelled", await page.inner_text("#form-error") == "")
        cookies = await ctx.cookies()
        check("no cookies, nothing stored", not cookies and await page.evaluate("localStorage.length + sessionStorage.length") == 0)
    print("problems:", problems)
    return bool(problems)


if __name__ == "__main__":
    server = subprocess.Popen([sys.executable, "-m", "http.server", str(PORT), "--directory", str(HERE / "site")], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(0.7)
    try:
        sys.exit(asyncio.run(main()))
    finally:
        server.terminate()
