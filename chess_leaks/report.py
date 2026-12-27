"""Plain-text and Markdown renderings of a report, for the command line."""
from __future__ import annotations

from typing import Dict, List

TAGS = {"high": "[!!]", "medium": "[! ]", "low": "[  ]"}


def _wrap(text: str, width: int) -> List[str]:
    lines, cur = [], ""
    for word in text.split():
        if cur and len(cur) + len(word) + 1 > width:
            lines.append(cur)
            cur = word
        else:
            cur = (cur + " " + word).strip()
    if cur:
        lines.append(cur)
    return lines


def _bar(pct, width: int = 20) -> str:
    pct = pct or 0
    filled = int(round(width * pct / 100.0))
    return "#" * filled + "." * (width - filled)


def to_text(report: Dict) -> str:
    m, s = report["meta"], report["summary"]
    out = ["", "=" * 66, "  CHESS LEAK REPORT  -  %s on %s" % (m["username"], m["site_label"]), "=" * 66,
           "  %d games  |  %dW %dD %dL  |  %s%% score  |  %s to %s"
           % (s["games"], s["win"], s["draw"], s["loss"], s["score_pct"], s["first_date"], s["last_date"])]
    for w in m.get("warnings", []):
        out.append("  NOTE: " + w)
    out += ["", "  TOP LEAKS", "  " + "-" * 62]
    if not report["leaks"]:
        out.append("  No significant leaks found in this period.")
    for i, leak in enumerate(report["leaks"], 1):
        out.append("  %s %d. %s  (%s %s, ~%s pts)" % (TAGS[leak["severity"]], i, leak["title"], leak["headline"],
                                                   leak["headline_label"], leak["points_lost"]))
        out += ["        " + line for line in _wrap(leak["detail"], 56)]
        out += ["        > " + line for line in _wrap(leak["advice"], 54)]
        for ev in leak["evidence"][:3]:
            if ev.get("url"):
                out.append("        - %s  %s" % (ev["date"], ev["url"]))
        out.append("")
    if report["strengths"]:
        out += ["  WHAT'S WORKING", "  " + "-" * 62]
        for st in report["strengths"]:
            out.append("  + %s: %s %s" % (st["title"], st["headline"], st["headline_label"]))
        out.append("")
    charts = report.get("charts", {})
    for title, key in (("BY COLOR", "by_color"), ("BY TIME CONTROL", "by_time_class"), ("BY GAME LENGTH", "by_length")):
        rows = [r for r in charts.get(key, []) if r.get("games")]
        if rows:
            out.append("  " + title)
            for r in rows:
                out.append("    %-16s %s %5s%%  (%d games)" % (r["label"], _bar(r["score_pct"]), r["score_pct"], r["games"]))
            out.append("")
    out.append("=" * 66)
    return "\n".join(out)


def to_markdown(report: Dict) -> str:
    m, s = report["meta"], report["summary"]
    lines = ["# Chess leak report: %s (%s)" % (m["username"], m["site_label"]), "",
             "**%d games** from %s to %s, %dW / %dD / %dL, **%s%% score**."
             % (s["games"], s["first_date"], s["last_date"], s["win"], s["draw"], s["loss"], s["score_pct"]), "",
             "## Leaks, biggest first", ""]
    if not report["leaks"]:
        lines.append("_No significant leaks found in this period._")
    for i, leak in enumerate(report["leaks"], 1):
        lines += ["### %d. %s (%s)" % (i, leak["title"], leak["severity"]), "",
                  "**%s** %s. About %s points dropped." % (leak["headline"], leak["headline_label"], leak["points_lost"]),
                  "", leak["detail"], "", "**What to do:** " + leak["advice"], ""]
        links = [ev for ev in leak["evidence"] if ev.get("url")]
        if links:
            lines += ["Example games: " + ", ".join("[%s](%s)" % (ev["date"], ev["url"]) for ev in links), ""]
    if report["strengths"]:
        lines += ["## What's working", ""]
        lines += ["- **%s**: %s %s" % (st["title"], st["headline"], st["headline_label"]) for st in report["strengths"]]
        lines.append("")
    openings = report.get("charts", {}).get("openings", {})
    for color in ("white", "black"):
        rows = openings.get(color) or []
        if rows:
            lines += ["## Openings as %s" % color.title(), "", "| Opening | Games | W-D-L | Score |", "|---|---|---|---|"]
            lines += ["| %s | %d | %d-%d-%d | %s%% |" % (r["name"], r["games"], r["win"], r["draw"], r["loss"], r["score_pct"])
                      for r in rows]
            lines.append("")
    return "\n".join(lines)
