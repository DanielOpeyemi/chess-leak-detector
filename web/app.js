/* Chess Leak Detector dashboard. Plain JavaScript, no build step.
   Every string that comes from the API goes into the page via textContent. */
(function () {
  "use strict";

  var SVG_NS = "http://www.w3.org/2000/svg";
  var SEVERITY = {
    high: { glyph: "??", name: "Serious leak" },
    medium: { glyph: "?", name: "Clear leak" },
    low: { glyph: "?!", name: "Worth watching" }
  };
  var OUTCOME_WORD = { win: "won", draw: "drew", loss: "lost" };
  var state = { report: null, source: null, query: null, snapshot: false, resizeTimer: 0, worker: null, requestId: 0 };

  // The static build (no server) sets these; the analysis then runs in a Web Worker.
  function metaContent(name) {
    var m = document.querySelector('meta[name="' + name + '"]');
    return m ? m.getAttribute("content") : null;
  }
  var STATIC = metaContent("chess-leaks-mode") === "static";
  var PYODIDE_URL = metaContent("chess-leaks-pyodide");
  // Opened by double-clicking index.html: browsers won't run the engine from local files.
  var FROM_FILE = STATIC && window.location.protocol === "file:";
  var FILE_MESSAGE = "This page is running from files on your computer, so it can't analyze games. " +
    "Put the site folder online first: drag it onto app.netlify.com/drop, then open the link you get.";

  // ------------------------------------------------------------- helpers
  function h(tag, attrs) {
    var node = document.createElement(tag);
    applyAttrs(node, attrs);
    for (var i = 2; i < arguments.length; i++) append(node, arguments[i]);
    return node;
  }
  function svg(tag, attrs) {
    var node = document.createElementNS(SVG_NS, tag);
    applyAttrs(node, attrs);
    for (var i = 2; i < arguments.length; i++) append(node, arguments[i]);
    return node;
  }
  function applyAttrs(node, attrs) {
    if (!attrs) return;
    Object.keys(attrs).forEach(function (k) {
      var v = attrs[k];
      if (v === null || v === undefined || v === false) return;
      if (k === "text") node.textContent = v;
      else if (k === "class") node.setAttribute("class", v);
      else if (k.slice(0, 2) === "on") node.addEventListener(k.slice(2), v);
      else node.setAttribute(k, v === true ? "" : String(v));
    });
  }
  function append(node, kid) {
    if (kid === null || kid === undefined || kid === false) return;
    if (Array.isArray(kid)) { kid.forEach(function (k) { append(node, k); }); return; }
    node.appendChild(kid instanceof Node ? kid : document.createTextNode(String(kid)));
  }
  function $(sel) { return document.querySelector(sel); }
  function num(v, digits) {
    if (v === null || v === undefined || isNaN(v)) return "-";
    var d = digits === undefined ? 1 : digits;
    var s = Number(v).toFixed(d);
    return d > 0 ? s.replace(/\.0+$/, "") : s;
  }
  function pct(v) { return v === null || v === undefined ? "-" : num(v) + "%"; }
  function int(v) { return Number(v || 0).toLocaleString("en-US"); }
  function signed(v) { return (v > 0 ? "+" : v < 0 ? "−" : "") + num(Math.abs(v)); }
  function parseDay(iso) { return new Date(iso.length === 10 ? iso + "T12:00:00Z" : iso); }
  function fmtDate(iso, opts) {
    return parseDay(iso).toLocaleDateString("en-US", opts || { month: "short", day: "numeric", year: "numeric" });
  }
  function safeUrl(url) {
    return /^https:\/\/(www\.)?(chess\.com|lichess\.org)\//.test(url || "") ? url : null;
  }
  function safeImage(url) {
    return /^https:\/\/[^\s"'<>]+$/.test(url || "") ? url : null;
  }

  // ------------------------------------------------------------- tooltip
  function showTip(evt, content) {
    var tip = $("#tooltip");
    if (!tip) return;
    tip.replaceChildren();
    if (content.head) tip.appendChild(h("div", { class: "tip-head", text: content.head }));
    content.rows.forEach(function (r) {
      tip.appendChild(h("div", { class: "tip-row" },
        r.key ? h("span", { class: "line-key", style: "background:" + r.key }) : null,
        h("strong", { text: r.value }),
        r.label ? h("span", { text: r.label }) : null));
    });
    tip.hidden = false;
    var x, y;
    if (evt && evt.clientX !== undefined && evt.type.indexOf("pointer") === 0) {
      x = evt.clientX; y = evt.clientY;
    } else {
      var box = evt.currentTarget.getBoundingClientRect();
      x = box.left + box.width / 2; y = box.top;
    }
    var w = tip.offsetWidth, ht = tip.offsetHeight, pad = 12;
    var left = Math.min(Math.max(pad, x + 14), window.innerWidth - w - pad);
    var top = y - ht - 14 < pad ? y + 18 : y - ht - 14;
    tip.style.left = left + "px";
    tip.style.top = top + "px";
  }
  function hideTip() { var t = $("#tooltip"); if (t) t.hidden = true; }
  function bindTip(node, contentFn) {
    node.addEventListener("pointermove", function (e) { showTip(e, contentFn(e)); });
    node.addEventListener("pointerleave", hideTip);
    node.addEventListener("focus", function (e) { showTip(e, contentFn(e)); });
    node.addEventListener("blur", hideTip);
  }

  // ------------------------------------------------------------- theme
  function initTheme() {
    try {
      var saved = localStorage.getItem("chess-leaks-theme");
      if (saved === "light" || saved === "dark") document.documentElement.setAttribute("data-theme", saved);
    } catch (e) { /* storage blocked: follow the system setting */ }
    var btn = $("#theme-btn");
    if (!btn) return;
    btn.addEventListener("click", function () {
      var current = document.documentElement.getAttribute("data-theme") ||
        (window.matchMedia && matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light");
      var next = current === "dark" ? "light" : "dark";
      document.documentElement.setAttribute("data-theme", next);
      try { localStorage.setItem("chess-leaks-theme", next); } catch (e) { /* ignore */ }
    });
  }

  // ------------------------------------------------------------- views
  function showView(name) {
    ["intro", "how"].forEach(function (id) { var n = document.getElementById(id); if (n) n.hidden = name !== "intro"; });
    var p = $("#progress"); if (p) p.hidden = name !== "progress";
    var r = $("#report"); if (r) r.hidden = name !== "report";
    var inReport = name === "report";
    var nav = $(".report-nav"); if (nav) nav.hidden = !inReport;
    var dl = $("#download-btn"); if (dl) dl.hidden = !inReport || state.snapshot;
    var nb = $("#new-btn"); if (nb) nb.hidden = !inReport || state.snapshot;
    window.scrollTo(0, 0);
  }

  function showFormError(message) {
    showView("intro");
    var err = $("#form-error");
    if (err) { err.textContent = message; err.hidden = false; }
    var submit = document.querySelector("#analyze-form .btn-primary");
    if (submit) submit.disabled = false;
  }

  // ------------------------------------------------------------- analysis
  function closeSource() {
    if (state.source) { state.source.close(); state.source = null; }
  }

  var STAGE_RANGE = { fetch: [0.03, 0.62], parse: [0.62, 0.92], analyze: [0.92, 0.97], done: [1, 1] };

  function startAnalysis(site, username, months) {
    closeSource();
    var tz = "UTC";
    try { tz = Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC"; } catch (e) { /* default */ }
    var qs = new URLSearchParams({ site: site, username: username, months: String(months), tz: tz });
    state.query = { site: site, username: username, months: months };

    $("#progress-title").textContent = "Analyzing " + username + " on " + (site === "lichess" ? "Lichess" : "Chess.com");
    $("#progress-log").replaceChildren();
    $("#progress-fill").style.width = "3%";
    document.querySelectorAll(".progress-steps li").forEach(function (li) { li.className = ""; });
    showView("progress");

    if (FROM_FILE) { showFormError(FILE_MESSAGE); return; }
    if (STATIC) { startWorkerAnalysis(site, username, months, tz); return; }

    var finished = false;
    var source;
    try {
      source = new EventSource("api/analyze/stream?" + qs.toString());
    } catch (e) {
      fallbackFetch(qs);
      return;
    }
    state.source = source;
    source.addEventListener("progress", function (e) { onProgress(JSON.parse(e.data)); });
    source.addEventListener("result", function (e) {
      finished = true; closeSource();
      setReport(JSON.parse(e.data));
    });
    source.addEventListener("failure", function (e) {
      finished = true; closeSource();
      showFormError(JSON.parse(e.data).error);
    });
    source.onerror = function () {
      if (finished) return;
      closeSource();
      fallbackFetch(qs);
    };
  }

  function getWorker() {
    if (!state.worker) {
      state.worker = new Worker("engine-worker.js");
      state.worker.postMessage({ type: "init", pyodideUrl: pyodideUrl() });
    }
    return state.worker;
  }

  function pyodideUrl() {
    return PYODIDE_URL ? new URL(PYODIDE_URL, window.location.href).href : null;
  }

  function startWorkerAnalysis(site, username, months, tz) {
    var worker = getWorker();
    var id = ++state.requestId;
    worker.onmessage = function (e) {
      var m = e.data || {};
      if (m.id !== id) return;
      if (m.type === "progress") onProgress(m);
      else if (m.type === "result") setReport(m.report);
      else if (m.type === "failure") showFormError(m.error);
    };
    worker.onerror = function () {
      showFormError("The analysis engine stopped unexpectedly. Reload the page and try again.");
    };
    worker.postMessage({ type: "analyze", id: id, site: site, username: username, months: months, tz: tz,
      pyodideUrl: pyodideUrl() });
  }

  function fallbackFetch(qs) {
    fetch("api/analyze?" + qs.toString())
      .then(function (r) { return r.json().then(function (body) { return { ok: r.ok, body: body }; }); })
      .then(function (res) {
        if (!res.ok) throw new Error(res.body.error || "The server couldn't build a report.");
        setReport(res.body);
      })
      .catch(function (err) {
        showFormError(/fetch|network/i.test(err.message) ? "Can't reach the chess-leaks server. Check that it's still running, then try again." : err.message);
      });
  }

  function onProgress(p) {
    var stages = ["fetch", "parse", "analyze"];
    var idx = stages.indexOf(p.stage);
    document.querySelectorAll(".progress-steps li").forEach(function (li) {
      var i = stages.indexOf(li.getAttribute("data-stage"));
      li.className = p.stage === "done" || (idx >= 0 && i < idx) ? "done" : i === idx ? "active" : "";
    });
    var range = STAGE_RANGE[p.stage];
    if (range) {
      var f = p.fraction === null || p.fraction === undefined ? 0.5 : p.fraction;
      $("#progress-fill").style.width = Math.round(100 * (range[0] + (range[1] - range[0]) * f)) + "%";
    }
    var log = $("#progress-log");
    log.appendChild(h("li", { text: p.message }));
    while (log.children.length > 7) log.removeChild(log.firstChild);
  }

  function loadDemo() {
    if (FROM_FILE) { showFormError(FILE_MESSAGE); return; }
    var tz = "America/New_York";
    try { tz = Intl.DateTimeFormat().resolvedOptions().timeZone || tz; } catch (e) { /* default */ }
    fetch(STATIC ? "demo.json" : "api/demo?tz=" + encodeURIComponent(tz))
      .then(function (r) { if (!r.ok) throw new Error("demo"); return r.json(); })
      .then(setReport)
      .catch(function () {
        showFormError(STATIC ? "Couldn't load the demo report. Check your connection and reload the page."
          : "Can't reach the chess-leaks server to load the demo. Start it with: python app.py");
      });
  }

  function setReport(report) {
    state.report = report;
    var submit = document.querySelector("#analyze-form .btn-primary");
    if (submit) submit.disabled = false;
    renderReport(report);
    showView("report");
    if (!state.snapshot && !report.meta.demo && state.query && window.history && history.replaceState) {
      var q = new URLSearchParams({ site: state.query.site, user: state.query.username, months: String(state.query.months) });
      history.replaceState(null, "", "?" + q.toString());
    }
    document.title = report.meta.username + ": chess leak report";
  }

  // ------------------------------------------------------------- report
  function renderReport(r) {
    var root = $("#report");
    root.replaceChildren();
    root.classList.remove("entering");
    root.appendChild(renderHead(r));
    root.appendChild(renderKpis(r));
    root.appendChild(renderLeaks(r));
    var st = renderStrengths(r);
    if (st) root.appendChild(st);
    root.appendChild(renderNumbers(r));
    root.appendChild(renderMethod(r));
    void root.offsetWidth;  // restart the entrance animation
    root.classList.add("entering");
    requestAnimationFrame(function () { drawLayoutCharts(r); });
  }

  function renderHead(r) {
    var m = r.meta, s = r.summary;
    var avatarUrl = safeImage(m.avatar);
    var avatar = avatarUrl
      ? h("img", { class: "avatar", src: avatarUrl, alt: "", referrerpolicy: "no-referrer" })
      : h("span", { class: "avatar avatar-initial", "aria-hidden": "true", text: (m.username || "?").charAt(0).toUpperCase() });
    var profile = safeUrl(m.profile_url);
    var sub = h("p", { class: "who-sub" },
      (m.demo ? "Simulated games" : m.site_label) + ", " + fmtDate(s.first_date) + " to " + fmtDate(s.last_date) + ". " +
      int(m.games_analyzed) + " games analyzed. ",
      profile ? h("a", { href: profile, target: "_blank", rel: "noopener noreferrer", text: "Open profile" }) : null);
    var head = h("div", { class: "report-head" }, avatar,
      h("div", { class: "who" },
        h("h1", null, h("span", { text: m.username }), m.title ? h("span", { class: "who-title", text: m.title }) : null),
        sub));

    var notes = [];
    if (m.demo) {
      notes.push(h("p", { class: "note note-demo" }, h("strong", { text: "Demo data. " }),
        "This report is built from a simulated player, not real games, so you can explore the dashboard. Enter your own username for real findings."));
    }
    if (state.snapshot) {
      notes.push(h("p", { class: "note" }, "Saved report, generated " + fmtDate(m.generated_at.slice(0, 10)) + "."));
    }
    (m.warnings || []).forEach(function (w) { notes.push(h("p", { class: "note", text: w })); });
    var skippedTotal = Object.keys(m.skipped || {}).reduce(function (a, k) { return a + m.skipped[k]; }, 0);
    if (skippedTotal > 0) {
      notes.push(h("p", { class: "note" }, "Left out " + int(skippedTotal) + " games: " +
        Object.keys(m.skipped).map(function (k) { return int(m.skipped[k]) + " " + k; }).join(", ") + "."));
    }
    var wrap = h("div", null, head);
    if (notes.length) wrap.appendChild(h("div", { class: "notes" }, notes));
    return wrap;
  }

  function thinWdl(row, cls) {
    var bar = h("div", { class: cls || "thinbar", "aria-hidden": "true" });
    [["win", "m-win"], ["draw", "m-draw"], ["loss", "m-loss"]].forEach(function (p) {
      if (row[p[0]] > 0) bar.appendChild(h("span", { class: p[1], style: "flex:" + row[p[0]] }));
    });
    return bar;
  }

  function renderKpis(r) {
    var s = r.summary;
    var cells = [];
    cells.push(h("div", { class: "kpi" },
      h("span", { class: "kpi-label", text: "Record" }),
      h("span", { class: "kpi-value", text: int(s.win) + "–" + int(s.draw) + "–" + int(s.loss) }),
      h("span", { class: "kpi-sub", text: "wins, draws, losses" })));

    var vs = s.vs_expected_pts;
    cells.push(h("div", { class: "kpi" },
      h("span", { class: "kpi-label", text: "Score" }),
      h("span", { class: "kpi-value", text: pct(s.score_pct) }),
      thinWdl(s),
      vs !== null && vs !== undefined
        ? h("span", { class: "kpi-sub", text: (vs === 0 ? "Exactly" : signed(vs) + " pts vs.") + " what ratings predict" })
        : null));

    var tc = (s.time_classes || [])[0];
    if (tc && tc.rating_end) {
      var change = tc.rating_change || 0;
      var spark = h("div", { class: "kpi-spark", "data-spark": tc.key, "aria-hidden": "true" });
      cells.push(h("div", { class: "kpi" },
        h("span", { class: "kpi-label", text: tc.label + " rating" }),
        h("span", { class: "kpi-value", text: String(tc.rating_end) }),
        h("span", { class: "kpi-sub " + (change > 0 ? "up" : change < 0 ? "down" : ""),
          text: (change === 0 ? "No change" : signed(change)) + " since " + fmtDate(s.first_date, { month: "short", day: "numeric" }) }),
        spark));
    } else {
      cells.push(h("div", { class: "kpi" },
        h("span", { class: "kpi-label", text: "Games" }),
        h("span", { class: "kpi-value", text: int(s.games) }),
        h("span", { class: "kpi-sub", text: "in this period" })));
    }

    var high = r.leaks.filter(function (l) { return l.severity === "high"; }).length;
    cells.push(h("div", { class: "kpi" },
      h("span", { class: "kpi-label", text: "Leaks found" }),
      h("span", { class: "kpi-value", text: String(r.leaks.length) }),
      h("span", { class: "kpi-sub", text: r.leaks.length === 0 ? "nothing stood out" : high ? high + " serious" : "none serious" })));
    return h("div", { class: "kpis", role: "group", "aria-label": "Summary" }, cells);
  }

  function blockHead(id, title, aside) {
    return h("div", { class: "block-head" }, h("h2", { id: id + "-title", text: title }), aside || null);
  }

  function renderLeaks(r) {
    var key = h("div", { class: "glyph-key", "aria-label": "Annotation key" },
      h("span", null, h("b", { class: "sev-high", text: "??" }), "serious"),
      h("span", null, h("b", { class: "sev-medium", text: "?" }), "clear"),
      h("span", null, h("b", { class: "sev-low", text: "?!" }), "worth watching"));
    var sec = h("section", { id: "leaks", class: "block", "aria-labelledby": "leaks-title" },
      blockHead("leaks", "Leaks, biggest first", key),
      h("p", { class: "block-note", text: "Ranked by the points each habit cost you. A win is worth 1 point, a draw ½." }));
    if (!r.leaks.length) {
      var many = (r.meta.games_analyzed || 0) >= 500;
      sec.appendChild(h("div", { class: "empty" }, h("strong", { text: "No leaks stood out." }),
        many ? "Nothing in these " + int(r.meta.games_analyzed) + " games crossed the bar for a reliable pattern. " +
          ((r.method || {}).rating_adjusted ? "Once opponent ratings are allowed for, no sitting length, time of day, color or opening stands out."
            : "No sitting length, time of day, color or opening stands out.")
          : "Nothing in these games crossed the bar for a reliable pattern. A longer period gives the tests more games to work with."));
      return sec;
    }
    var list = h("ol", { class: "leak-list" });
    r.leaks.forEach(function (l, i) { list.appendChild(leakItem(l, i)); });
    sec.appendChild(list);
    return sec;
  }

  function leakItem(l, i) {
    var sev = SEVERITY[l.severity] || SEVERITY.low;
    var body = h("div", { class: "leak-body" },
      h("div", { class: "leak-top" },
        h("h3", { class: "leak-title", text: l.title }),
        l.points_lost > 0 ? h("span", {
          class: "leak-cost",
          title: "Estimated points dropped compared with your usual results. A win is 1 point, a draw ½.",
          text: "≈ " + num(l.points_lost) + " pts dropped"
        }) : null),
      h("p", { class: "leak-metric" },
        h("strong", { class: "metric-value", text: l.headline }),
        h("span", { class: "metric-label", text: l.headline_label })),
      h("p", { class: "leak-detail", text: l.detail }));
    if (l.viz) body.appendChild(renderViz(l.viz, i));
    body.appendChild(h("div", { class: "leak-advice" },
      h("span", { class: "leak-advice-label", text: "What to do" }),
      h("p", { text: l.advice })));
    if (l.evidence && l.evidence.length) body.appendChild(renderEvidence(l.evidence));
    return h("li", { class: "leak", style: "--i:" + i },
      h("div", { class: "leak-glyph sev-" + l.severity, "aria-hidden": "true", text: sev.glyph }),
      h("span", { class: "sr-only", text: sev.name + ": " }),
      body);
  }

  function renderEvidence(items) {
    var list = h("ul");
    items.forEach(function (ev) {
      var who = ev.opponent + (ev.opp_rating ? " (" + ev.opp_rating + ")" : "");
      var main = fmtDate(ev.date, { month: "short", day: "numeric" }) + ", " + (OUTCOME_WORD[ev.outcome] || ev.outcome) +
        " vs " + who;
      var kids = [h("span", { class: "chip-main", text: main }), ev.note ? h("span", { class: "chip-note", text: ev.note }) : null];
      var url = safeUrl(ev.url);
      list.appendChild(h("li", null, url
        ? h("a", { class: "chip", href: url, target: "_blank", rel: "noopener noreferrer", "aria-label": main + ". Opens the game in a new tab." }, kids)
        : h("span", { class: "chip" }, kids)));
    });
    return h("div", { class: "evidence" }, h("span", { class: "evidence-label", text: "Games to review" }), list);
  }

  function renderViz(v, i) {
    if (v.type === "segments") return vizSegments(v, i);
    if (v.type === "compare") return vizCompare(v, i);
    return null;
  }

  function vizSegments(v, i) {
    var items = (v.items || []).filter(function (it) { return it.value > 0; });
    var total = items.reduce(function (a, it) { return a + it.value; }, 0) || 1;
    var label = v.title + ": " + items.map(function (it) {
      return it.label + " " + it.value + " (" + Math.round(100 * it.value / total) + "%)";
    }).join(", ");
    var bar = h("div", { class: "segbar", role: "img", "aria-label": label });
    items.forEach(function (it) {
      var share = it.value / total;
      var seg = h("div", { class: "seg tone-" + it.tone, style: "flex:" + it.value + ";--i:" + i, tabindex: "0",
        "aria-label": it.label + ": " + it.value + " (" + Math.round(100 * share) + "%)" },
        share >= 0.12 ? h("span", { text: Math.round(100 * share) + "%" }) : null);
      bindTip(seg, function () {
        return { head: v.title, rows: [{ value: int(it.value), label: it.label + ", " + Math.round(100 * share) + "%" }] };
      });
      bar.appendChild(seg);
    });
    var legend = h("ul", { class: "viz-legend" });
    items.forEach(function (it) {
      legend.appendChild(h("li", null, h("span", { class: "swatch tone-" + it.tone }), it.label + " " + int(it.value)));
    });
    return h("div", { class: "viz" }, h("p", { class: "viz-title", text: v.title }), bar, legend);
  }

  function vizCompare(v, i) {
    var wrap = h("div", { class: "viz", role: "group", "aria-label": "Comparison" });
    var clamp = function (x) { return Math.max(0, Math.min(100, Number(x) || 0)); };
    var marked = false;
    (v.items || []).forEach(function (it) {
      var hasExp = it.expected !== null && it.expected !== undefined;
      marked = marked || hasExp;
      wrap.appendChild(h("div", { class: "cmp-row" },
        h("span", { class: "cmp-label" }, it.label,
          hasExp ? h("span", { class: "cmp-sub", text: "ratings predict " + pct(it.expected) }) : null),
        h("div", { class: "cmp-track", "aria-hidden": "true" },
          h("div", { class: "cmp-bar tone-" + it.tone, style: "--w:" + clamp(it.value) + "%;--i:" + i }),
          hasExp ? h("span", { class: "cmp-target", style: "--x:" + clamp(it.expected) + "%" }) : null),
        h("span", { class: "cmp-value", text: pct(it.value) })));
    });
    if (marked) {
      wrap.appendChild(h("p", { class: "cmp-note" }, h("span", { class: "cmp-key", "aria-hidden": "true" }),
        "Each line marks the score your opponents' ratings predict."));
    }
    return wrap;
  }

  function renderStrengths(r) {
    if (!r.strengths || !r.strengths.length) return null;
    var list = h("ul", { class: "strength-list" });
    r.strengths.forEach(function (s) {
      list.appendChild(h("li", { class: "strength" },
        h("div", { class: "leak-glyph good", "aria-hidden": "true", text: "!" }),
        h("div", null,
          h("h3", { text: s.title }),
          h("p", { class: "leak-metric" },
            h("strong", { class: "metric-value", text: s.headline }),
            h("span", { class: "metric-label", text: s.headline_label })),
          h("p", { class: "leak-detail", text: s.detail }))));
    });
    return h("section", { id: "strengths", class: "block", "aria-labelledby": "strengths-title" },
      blockHead("strengths", "What's working"), list);
  }

  // ------------------------------------------------------------- the numbers
  function panel(title, sub, body, wide, foot) {
    return h("div", { class: "panel" + (wide ? " wide" : "") },
      h("h3", { text: title }),
      sub ? h("p", { class: "panel-sub", text: sub }) : null,
      h("div", { class: "panel-body" }, body),
      foot ? h("p", { class: "panel-foot", text: foot }) : null);
  }

  function wdlRows(rows, opts) {
    opts = opts || {};
    var wrap = h("div", { class: "rows" });
    (rows || []).filter(function (r) { return r.games > 0; }).forEach(function (r, i) {
      var sub = h("span", { class: "row-sub" },
        h("span", { class: "nw", text: int(r.games) + " games," }), " ",
        h("span", { class: "nw", text: r.win + "–" + r.draw + "–" + r.loss }));
      if (opts.expected && r.expected_pct !== null && r.expected_pct !== undefined) {
        sub.appendChild(document.createTextNode(", "));
        sub.appendChild(h("span", { class: "nw", text: "ratings predict " + pct(r.expected_pct) }));
      }
      var bar = h("div", { class: "row-bar", tabindex: "0", role: "img", style: "--i:" + i,
        "aria-label": r.label + ": " + pct(r.score_pct) + " score from " + r.games + " games, " +
          r.win + " wins, " + r.draw + " draws, " + r.loss + " losses" });
      [["win", "m-win"], ["draw", "m-draw"], ["loss", "m-loss"]].forEach(function (p) {
        if (r[p[0]] > 0) bar.appendChild(h("span", { class: p[1], style: "flex:" + r[p[0]] }));
      });
      bindTip(bar, function () {
        var t = r.games || 1;
        var rowsOut = [
          { value: pct(r.score_pct), label: "score" },
          { value: int(r.win), label: "wins, " + Math.round(100 * r.win / t) + "%", key: "var(--win)" },
          { value: int(r.draw), label: "draws, " + Math.round(100 * r.draw / t) + "%", key: "var(--draw)" },
          { value: int(r.loss), label: "losses, " + Math.round(100 * r.loss / t) + "%", key: "var(--loss)" }
        ];
        if (r.expected_pct !== null && r.expected_pct !== undefined) rowsOut.push({ value: pct(r.expected_pct), label: "predicted by ratings" });
        return { head: r.label, rows: rowsOut };
      });
      wrap.appendChild(h("div", { class: "row" },
        h("div", null, h("span", { class: "row-name", text: r.label }), sub),
        bar,
        h("span", { class: "row-value", text: pct(r.score_pct) })));
    });
    return wrap;
  }

  function mirror(terms) {
    var wins = {}, losses = {}, labels = {};
    (terms.wins || []).forEach(function (t) { wins[t.key] = t.count; labels[t.key] = t.label; });
    (terms.losses || []).forEach(function (t) { losses[t.key] = t.count; labels[t.key] = t.label; });
    var keys = Object.keys(labels).sort(function (a, b) {
      return ((wins[b] || 0) + (losses[b] || 0)) - ((wins[a] || 0) + (losses[a] || 0));
    });
    var max = Math.max.apply(null, keys.map(function (k) { return Math.max(wins[k] || 0, losses[k] || 0); }).concat([1]));
    var wrap = h("div", { class: "mirror", role: "group", "aria-label": "How your wins and losses ended" },
      h("div", { class: "mrow mhead" }, h("span", { class: "left", text: "Losses" }), h("span"), h("span", { text: "Wins" })));
    keys.forEach(function (k, i) {
      var l = losses[k] || 0, w = wins[k] || 0;
      wrap.appendChild(h("div", { class: "mrow" },
        h("div", { class: "mside left", "aria-label": labels[k] + ": " + l + " losses" },
          l ? h("span", { class: "mbar m-loss", style: "width:" + (100 * l / max) + "%;--i:" + i }) : null,
          h("span", { class: "mcount", text: l ? int(l) : "" })),
        h("span", { class: "mlabel", text: labels[k] }),
        h("div", { class: "mside right", "aria-label": labels[k] + ": " + w + " wins" },
          w ? h("span", { class: "mbar m-win", style: "width:" + (100 * w / max) + "%;--i:" + i }) : null,
          h("span", { class: "mcount", text: w ? int(w) : "" }))));
    });
    return wrap;
  }

  function openingTables(openings) {
    var cols = h("div", { class: "op-cols" });
    ["white", "black"].forEach(function (color) {
      var rows = (openings || {})[color] || [];
      var col = h("div", null, h("h4", { text: "As " + color.charAt(0).toUpperCase() + color.slice(1) }));
      if (!rows.length) {
        col.appendChild(h("p", { class: "panel-sub", text: "Not enough games with " + color + " yet." }));
        cols.appendChild(col);
        return;
      }
      var tbody = h("tbody");
      rows.forEach(function (r) {
        var mark = r.mark === "leak" ? h("span", { class: "mark sev-medium", title: "Flagged as a leak", text: "?" })
          : r.mark === "strength" ? h("span", { class: "mark good", title: "Flagged as a strength", text: "!" }) : null;
        tbody.appendChild(h("tr", null,
          h("td", null, h("div", { class: "op-name" }, h("span", { text: r.name }), mark), h("span", { class: "op-eco", text: r.eco })),
          h("td", { class: "num", text: int(r.games) }),
          h("td", { class: "col-results" }, thinWdl(r, "op-bar")),
          h("td", { class: "num", text: pct(r.score_pct) }),
          h("td", { class: "num", text: r.delta_pts === null ? "-" : signed(r.delta_pts) })));
      });
      col.appendChild(h("div", { class: "table-wrap" }, h("table", { class: "table" },
        h("thead", null, h("tr", null,
          h("th", { scope: "col", text: "Opening" }), h("th", { scope: "col", class: "num", text: "Games" }),
          h("th", { scope: "col", class: "col-results", text: "Results" }), h("th", { scope: "col", class: "num", text: "Score" }),
          h("th", { scope: "col", class: "num", text: "vs. avg" }))),
        tbody)));
      cols.appendChild(col);
    });
    return cols;
  }

  function clockTable(rows) {
    var tbody = h("tbody");
    rows.forEach(function (r) {
      tbody.appendChild(h("tr", null,
        h("td", { text: r.label + (r.line_seconds ? " (under " + r.line_seconds + "s)" : "") }),
        h("td", { class: "num", text: int(r.games) }),
        h("td", { class: "num", text: pct(r.time_trouble_pct) }),
        h("td", { class: "num", text: pct(r.score_time_trouble) }),
        h("td", { class: "num", text: pct(r.score_calm) })));
    });
    return h("div", { class: "table-wrap" }, h("table", { class: "table" },
      h("thead", null, h("tr", null,
        h("th", { scope: "col", text: "Time control" }), h("th", { scope: "col", class: "num", text: "Games" }),
        h("th", { scope: "col", class: "num", text: "Time trouble" }), h("th", { scope: "col", class: "num", text: "Score in it" }),
        h("th", { scope: "col", class: "num", text: "Otherwise" }))),
      tbody));
  }

  function renderNumbers(r) {
    var c = r.charts || {};
    var key = h("div", { class: "wdl-key", "aria-hidden": "true" },
      h("span", null, h("span", { class: "swatch m-win" }), "Win"),
      h("span", null, h("span", { class: "swatch m-draw" }), "Draw"),
      h("span", null, h("span", { class: "swatch m-loss" }), "Loss"));
    var panels = h("div", { class: "panels" });

    if (c.rating && c.rating.length) {
      var legend = h("ul", { class: "chart-legend" });
      c.rating.forEach(function (sr) {
        legend.appendChild(h("li", null, h("span", { class: "line-key", style: "background:var(--tc-" + sr.key + ")" }),
          sr.label + " (" + int(sr.games) + " games)"));
      });
      panels.appendChild(panel("Rating over time", "Your rating at the end of each day you played.",
        [legend, h("div", { class: "line-chart", id: "rating-chart" })], true));
    }
    panels.appendChild(panel("By color", null, wdlRows(c.by_color, { expected: true })));
    panels.appendChild(panel("By time control", null, wdlRows(c.by_time_class)));
    if (c.terminations) {
      var draws = (c.terminations.draws || []).map(function (d) { return int(d.count) + " " + d.label.toLowerCase(); }).join(", ");
      panels.appendChild(panel("How your games end", "Wins on the right, losses on the left.", mirror(c.terminations), true,
        draws ? "Draws: " + draws + "." : null));
    }
    if (c.openings) {
      panels.appendChild(panel("Openings", c.openings_adjusted
        ? "Your most-played openings by family. “vs. avg” compares each with your overall result for that color, after allowing for how strong your opponents were."
        : "Your most-played openings by family. “vs. avg” compares each with your overall score for that color.",
        openingTables(c.openings), true));
    }
    panels.appendChild(panel("After a result", "Your score in the next game of the same sitting.", wdlRows(c.after_result, { expected: true })));
    panels.appendChild(panel("Long sittings", "Games closer than an hour apart count as one sitting.", wdlRows(c.session_position, { expected: true })));
    panels.appendChild(panel("Time of day", "In " + (r.meta.tz || "UTC").replace(/_/g, " ") + " time.", wdlRows(c.time_of_day, { expected: true })));
    panels.appendChild(panel("Opponent strength", "Against the Elo prediction from both ratings.", wdlRows(c.opponents, { expected: true })));
    panels.appendChild(panel("Game length", null, wdlRows(c.by_length)));
    if (c.clock && c.clock.length) {
      panels.appendChild(panel("Clock", "How often your clock fell under 10% of the starting time (at least 10 seconds).", clockTable(c.clock)));
    }
    return h("section", { id: "numbers", class: "block", "aria-labelledby": "numbers-title" },
      blockHead("numbers", "The numbers", key),
      h("p", { class: "block-note", text: "Every game in the period. Hover or tab through a chart for exact values." }),
      panels);
  }

  function renderMethod(r) {
    var m = r.method || {};
    var items = [
      ["Where the data comes from", "Games are downloaded from the public Chess.com and Lichess APIs. Variants, games from custom positions and unfinished games are left out."],
      ["Winning positions", "You count as winning once you're " + (m.winning_edge || 3) + "+ points of material ahead (a piece or more) and stay there for two full moves, so trades in progress don't count. No engine needed."],
      ["Allowing for opponents", m.rating_adjusted
        ? "Every game is scored against what the Elo formula predicts from both players' ratings. So a stretch of tougher opponents, like the later rounds of a tournament, isn't mistaken for a bad habit."
        : "Most of these games have no ratings, so results are compared as plain scores, without allowing for how strong each opponent was."],
      ["When something counts as a leak", "Each habit is compared with your own games where it doesn't happen. Five habits are checked for everyone, so each has to clear the 1% significance level, which keeps false alarms to about 1 player in 20. Openings are tested together with a false-discovery-rate correction (" + int(m.opening_tests || 0) + " tested), so one unlucky line isn't flagged by chance."],
      ["Points dropped", "Estimates how many more points you'd have scored if those games had gone like the rest" + (m.rating_adjusted ? ", against the same opponents" : "") + ". Leaks can overlap (a late-night tilt game counts in both), so the totals don't add up."],
      ["Sittings", "Games less than " + (m.session_gap_minutes || 60) + " minutes apart belong to one sitting. Tilt and fatigue are measured inside sittings only."],
      ["What it can't see", "Without an engine it can't judge individual moves. The command line has an optional Stockfish pass for centipawn loss and blunders by phase."]
    ];
    var grid = h("div", { class: "method-grid" });
    items.forEach(function (it) { grid.appendChild(h("div", null, h("h3", { text: it[0] }), h("p", { text: it[1] }))); });
    return h("section", { id: "method", class: "block", "aria-labelledby": "method-title" }, blockHead("method", "How this works"), grid);
  }

  // ------------------------------------------------------------- line charts
  function niceStep(span, count) {
    var raw = span / Math.max(count, 1);
    var mag = Math.pow(10, Math.floor(Math.log10(raw)));
    var norm = raw / mag;
    return (norm < 1.5 ? 1 : norm < 3 ? 2 : norm < 7 ? 5 : 10) * mag;
  }

  function drawLayoutCharts(r) {
    var c = r.charts || {};
    var box = document.getElementById("rating-chart");
    if (box && c.rating && c.rating.length) drawRating(box, c.rating);
    document.querySelectorAll("[data-spark]").forEach(function (node) {
      var series = (c.rating || []).filter(function (s) { return s.key === node.getAttribute("data-spark"); })[0];
      if (series) drawSpark(node, series);
    });
  }

  function drawSpark(node, series) {
    node.replaceChildren();
    var pts = series.points;
    if (pts.length < 2) return;
    var W = Math.max(80, node.clientWidth), H = 34;
    var ys = pts.map(function (p) { return p[1]; });
    var lo = Math.min.apply(null, ys), hi = Math.max.apply(null, ys);
    var span = Math.max(hi - lo, 10);
    var x = function (i) { return 3 + (W - 6) * i / (pts.length - 1); };
    var y = function (v) { return 4 + (H - 8) * (1 - (v - lo) / span); };
    var d = pts.map(function (p, i) { return (i ? "L" : "M") + x(i).toFixed(1) + " " + y(p[1]).toFixed(1); }).join(" ");
    var last = pts[pts.length - 1];
    node.appendChild(svg("svg", { width: W, height: H, viewBox: "0 0 " + W + " " + H },
      svg("path", { d: d, class: "series-line", style: "stroke:var(--ink-3);stroke-width:1.5" }),
      svg("circle", { cx: x(pts.length - 1), cy: y(last[1]), r: 4, class: "end-dot", style: "fill:var(--tc-" + series.key + ")" })));
  }

  function drawRating(box, series) {
    box.replaceChildren();
    var W = Math.max(280, box.clientWidth);
    var narrow = W < 560;
    var H = narrow ? 230 : 280;
    var m = { t: 14, r: narrow ? 50 : 96, b: 30, l: 46 };
    var all = [];
    var data = series.map(function (s) {
      var pts = s.points.map(function (p) { return { t: parseDay(p[0]).getTime(), v: p[1], iso: p[0] }; });
      all = all.concat(pts);
      return { key: s.key, label: s.label, pts: pts };
    });
    var t0 = Math.min.apply(null, all.map(function (p) { return p.t; }));
    var t1 = Math.max.apply(null, all.map(function (p) { return p.t; }));
    if (t1 === t0) t1 = t0 + 86400000;
    var vlo = Math.min.apply(null, all.map(function (p) { return p.v; }));
    var vhi = Math.max.apply(null, all.map(function (p) { return p.v; }));
    var pad = Math.max(12, (vhi - vlo) * 0.08);
    var step = niceStep(vhi - vlo + 2 * pad, narrow ? 3 : 4);
    var ylo = Math.floor((vlo - pad) / step) * step, yhi = Math.ceil((vhi + pad) / step) * step;
    var pw = W - m.l - m.r, ph = H - m.t - m.b;
    var x = function (t) { return m.l + pw * (t - t0) / (t1 - t0); };
    var y = function (v) { return m.t + ph * (1 - (v - ylo) / (yhi - ylo)); };

    var root = svg("svg", { width: W, height: H, viewBox: "0 0 " + W + " " + H, role: "img", tabindex: "0",
      "aria-label": "Rating over time. " + data.map(function (s) {
        return s.label + " from " + s.pts[0].v + " to " + s.pts[s.pts.length - 1].v;
      }).join(". ") + ". Use the arrow keys to step through dates." });
    var axis = svg("g", { class: "axis" });
    for (var v = ylo; v <= yhi + 0.001; v += step) {
      axis.appendChild(svg("line", { class: "gridline", x1: m.l, x2: W - m.r, y1: y(v), y2: y(v) }));
      axis.appendChild(svg("text", { x: m.l - 8, y: y(v) + 4, "text-anchor": "end", text: String(Math.round(v)) }));
    }
    var d0 = new Date(t0), months = [];
    var cursor = new Date(Date.UTC(d0.getUTCFullYear(), d0.getUTCMonth() + 1, 1));
    while (cursor.getTime() <= t1) { months.push(cursor.getTime()); cursor = new Date(Date.UTC(cursor.getUTCFullYear(), cursor.getUTCMonth() + 1, 1)); }
    var every = months.length > (narrow ? 4 : 8) ? 2 : 1;
    months.forEach(function (t, i) {
      if (i % every) return;
      axis.appendChild(svg("text", { x: x(t), y: H - 8, "text-anchor": "middle",
        text: new Date(t).toLocaleDateString("en-US", { month: "short", timeZone: "UTC" }) }));
    });
    axis.appendChild(svg("line", { class: "baseline", x1: m.l, x2: W - m.r, y1: H - m.b, y2: H - m.b }));
    root.appendChild(axis);

    var ends = [];
    data.forEach(function (s) {
      var d = s.pts.map(function (p, i) { return (i ? "L" : "M") + x(p.t).toFixed(1) + " " + y(p.v).toFixed(1); }).join(" ");
      root.appendChild(svg("path", { d: d, class: "series-line", style: "stroke:var(--tc-" + s.key + ")" }));
      var last = s.pts[s.pts.length - 1];
      ends.push({ s: s, x: x(last.t), y: y(last.v), v: last.v });
    });
    ends.forEach(function (e) {
      root.appendChild(svg("circle", { cx: e.x, cy: e.y, r: 4, class: "end-dot", style: "fill:var(--tc-" + e.s.key + ")" }));
    });
    // direct end labels only when they won't collide; the legend always names the lines
    var sorted = ends.slice().sort(function (a, b) { return a.y - b.y; });
    var clear = ends.length <= 4 && sorted.every(function (e, i) { return i === 0 || e.y - sorted[i - 1].y >= 16; });
    if (clear) {
      ends.forEach(function (e) {
        root.appendChild(svg("text", { class: "end-label", x: e.x + 9, y: e.y + 4, text: narrow ? String(e.v) : e.s.label + " " + e.v }));
      });
    }

    // hover / keyboard layer: a crosshair that snaps to the nearest day
    var days = [];
    var seen = {};
    all.forEach(function (p) { if (!seen[p.t]) { seen[p.t] = true; days.push(p.t); } });
    days.sort(function (a, b) { return a - b; });
    var hair = svg("line", { class: "crosshair", y1: m.t, y2: H - m.b, visibility: "hidden" });
    var dots = svg("g", { visibility: "hidden" });
    root.appendChild(hair);
    root.appendChild(dots);
    var hit = svg("rect", { x: m.l, y: m.t, width: pw, height: ph, fill: "transparent" });
    root.appendChild(hit);
    var active = -1;

    function valueAt(s, t) {
      var best = null;
      for (var i = 0; i < s.pts.length; i++) { if (s.pts[i].t <= t) best = s.pts[i]; else break; }
      return best;
    }
    function focusDay(idx, evt) {
      active = Math.max(0, Math.min(days.length - 1, idx));
      var t = days[active];
      hair.setAttribute("x1", x(t)); hair.setAttribute("x2", x(t)); hair.setAttribute("visibility", "visible");
      dots.replaceChildren(); dots.setAttribute("visibility", "visible");
      var rows = [];
      data.forEach(function (s) {
        var p = valueAt(s, t);
        if (!p) return;
        dots.appendChild(svg("circle", { cx: x(p.t), cy: y(p.v), r: 4, class: "end-dot", style: "fill:var(--tc-" + s.key + ")" }));
        rows.push({ value: String(p.v), label: s.label, key: "var(--tc-" + s.key + ")" });
      });
      var fake = evt || { type: "focus", currentTarget: { getBoundingClientRect: function () {
        var b = root.getBoundingClientRect(); return { left: b.left + x(t) - 1, width: 2, top: b.top + m.t }; } } };
      showTip(fake, { head: new Date(t).toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric", timeZone: "UTC" }), rows: rows });
    }
    function clearFocus() {
      hair.setAttribute("visibility", "hidden"); dots.setAttribute("visibility", "hidden"); hideTip();
    }
    hit.addEventListener("pointermove", function (e) {
      var b = root.getBoundingClientRect();
      var t = t0 + (e.clientX - b.left - m.l) / pw * (t1 - t0);
      var idx = 0, bestGap = Infinity;
      for (var i = 0; i < days.length; i++) { var g = Math.abs(days[i] - t); if (g < bestGap) { bestGap = g; idx = i; } }
      focusDay(idx, e);
    });
    hit.addEventListener("pointerleave", clearFocus);
    root.addEventListener("keydown", function (e) {
      if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
        e.preventDefault();
        focusDay(active < 0 ? days.length - 1 : active + (e.key === "ArrowRight" ? 1 : -1));
      } else if (e.key === "Escape") { clearFocus(); }
    });
    root.addEventListener("blur", clearFocus);
    box.appendChild(root);
  }

  // ------------------------------------------------------------- download a standalone copy
  function downloadReport() {
    if (!state.report) return;
    var btn = $("#download-btn");
    btn.disabled = true;
    function asDataUrl(path) {
      return fetch(path).then(function (r) { return r.blob(); }).then(function (blob) {
        return new Promise(function (resolve) {
          var reader = new FileReader();
          reader.onload = function () { resolve(reader.result); };
          reader.readAsDataURL(blob);
        });
      });
    }
    Promise.all([
      fetch("styles.css").then(function (r) { return r.text(); }),
      fetch("app.js").then(function (r) { return r.text(); }),
      asDataUrl("fonts/literata.woff2"),
      asDataUrl("fonts/schibsted-grotesk.woff2")
    ])
      .then(function (files) {
        // inline the fonts so the saved file looks right offline, e.g. as an email attachment
        files[0] = files[0]
          .replace('url("fonts/literata.woff2")', 'url("' + files[2].replace(/^data:[^;]*;/, "data:font/woff2;") + '")')
          .replace('url("fonts/schibsted-grotesk.woff2")', 'url("' + files[3].replace(/^data:[^;]*;/, "data:font/woff2;") + '")');
        var data = JSON.stringify(state.report).replace(/</g, "\\u003c");
        var name = state.report.meta.username;
        var esc = function (s) { return String(s).replace(/[&<>"]/g, function (ch) { return { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[ch]; }); };
        var html = "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">" +
          "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">" +
          "<title>" + esc(name) + ": chess leak report</title>" +
          "<style>" + files[0] + "</style></head><body>" +
          "<header class=\"topbar\"><div class=\"topbar-inner\"><span class=\"brand\"><span class=\"brand-mark\" aria-hidden=\"true\">??</span>" +
          "<span class=\"brand-name\">Chess Leak Detector</span></span>" +
          "<nav class=\"report-nav\" aria-label=\"Report sections\"><a href=\"#leaks\">Leaks</a><a href=\"#strengths\">Strengths</a><a href=\"#numbers\">Numbers</a><a href=\"#method\">Method</a></nav>" +
          "<div class=\"topbar-actions\"><button type=\"button\" id=\"theme-btn\" class=\"icon-btn\" aria-label=\"Switch between light and dark theme\">" +
          "<svg viewBox=\"0 0 24 24\" width=\"20\" height=\"20\" aria-hidden=\"true\"><path d=\"M12 3a9 9 0 1 0 9 9 7 7 0 0 1-9-9Z\" fill=\"currentColor\"/></svg></button></div></div></header>" +
          "<main id=\"main\"><section id=\"report\" class=\"report\"></section></main>" +
          "<footer class=\"site-footer\"><div class=\"footer-inner\"><p>Built by Daniel Opeyemi. Game data comes from the public Chess.com and Lichess APIs.</p>" +
          "<p class=\"footer-legal\">Not affiliated with or endorsed by Chess.com or Lichess.</p></div></footer>" +
          "<div id=\"tooltip\" class=\"tooltip\" role=\"tooltip\" hidden></div>" +
          "<script>window.__REPORT__=" + data + ";<\/script><script>" + files[1].replace(/<\/script/gi, "<\\/script") + "<\/script></body></html>";
        var blob = new Blob([html], { type: "text/html" });
        var a = document.createElement("a");
        a.href = URL.createObjectURL(blob);
        a.download = "chess-leaks-" + name.replace(/[^A-Za-z0-9_-]/g, "") + "-" + state.report.meta.generated_at.slice(0, 10) + ".html";
        document.body.appendChild(a);
        a.click();
        setTimeout(function () { URL.revokeObjectURL(a.href); a.remove(); }, 1000);
      })
      .catch(function () { alertNote("Couldn't build the download. Try again with the server running."); })
      .then(function () { btn.disabled = false; });
  }

  function alertNote(msg) {
    var r = $("#report");
    if (r) r.insertBefore(h("p", { class: "note", role: "alert", text: msg }), r.firstChild);
  }

  // ------------------------------------------------------------- wiring
  function init() {
    initTheme();
    if (window.__REPORT__) {
      state.snapshot = true;
      setReport(window.__REPORT__);
    }
    if (STATIC && !state.snapshot) {
      document.querySelectorAll("[data-static-text]").forEach(function (n) {
        n.textContent = n.getAttribute("data-static-text");
      });
      if (FROM_FILE) {
        var note = $("#form-error");
        if (note) { note.textContent = FILE_MESSAGE; note.hidden = false; }
      } else if (window.Worker) {
        getWorker();  // start loading the engine while the visitor types
      }
    }
    var form = $("#analyze-form");
    if (form) {
      form.addEventListener("submit", function (e) {
        e.preventDefault();
        var input = $("#username");
        var username = input.value.trim().replace(/^@/, "");
        var err = $("#form-error");
        if (!/^[A-Za-z0-9][A-Za-z0-9_-]{1,39}$/.test(username)) {
          input.setAttribute("aria-invalid", "true");
          err.textContent = username ? "Usernames use letters, numbers, - and _ only." : "Enter the username you play under.";
          err.hidden = false;
          input.focus();
          return;
        }
        input.removeAttribute("aria-invalid");
        err.hidden = true;
        form.querySelector(".btn-primary").disabled = true;
        var site = form.querySelector("input[name=site]:checked").value;
        startAnalysis(site, username, Number($("#months").value));
      });
      $("#username").addEventListener("input", function () { this.removeAttribute("aria-invalid"); });
    }
    var demo = $("#demo-btn"); if (demo) demo.addEventListener("click", loadDemo);
    var cancel = $("#cancel-btn");
    if (cancel) cancel.addEventListener("click", function () {
      closeSource();
      if (state.worker) {  // stop the work in flight, keep a fresh engine warming up
        state.worker.terminate();
        state.worker = null;
        getWorker();
      }
      var submit = document.querySelector("#analyze-form .btn-primary"); if (submit) submit.disabled = false;
      showView("intro");
    });
    var nb = $("#new-btn");
    if (nb) nb.addEventListener("click", function () {
      if (window.history && history.replaceState) history.replaceState(null, "", window.location.pathname);
      document.title = "Chess Leak Detector";
      showView("intro");
      var u = $("#username"); if (u) u.focus();
    });
    var dl = $("#download-btn"); if (dl) dl.addEventListener("click", downloadReport);

    window.addEventListener("resize", function () {
      clearTimeout(state.resizeTimer);
      state.resizeTimer = setTimeout(function () { if (state.report && !$("#report").hidden) drawLayoutCharts(state.report); }, 150);
    });

    if (!state.snapshot && form) {
      var params = new URLSearchParams(window.location.search);
      var user = params.get("user");
      if (params.get("demo") === "1") { loadDemo(); return; }
      if (user && /^[A-Za-z0-9][A-Za-z0-9_-]{1,39}$/.test(user)) {
        var site = params.get("site") === "lichess" ? "lichess" : "chesscom";
        var months = Math.min(24, Math.max(1, Number(params.get("months")) || 6));
        $("#username").value = user;
        form.querySelector("input[value=" + site + "]").checked = true;
        var opt = $("#months");
        if (!Array.prototype.some.call(opt.options, function (o) { return Number(o.value) === months; })) {
          opt.appendChild(h("option", { value: String(months), text: "Last " + months + " months" }));
        }
        opt.value = String(months);
        startAnalysis(site, user, months);
      }
    }
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", init);
  else init();
})();
