/* Static-site engine: downloads games in the browser and runs the Python
   analysis (the chess_leaks package) inside Pyodide, off the main thread.
   Used only by the no-server build (scripts/build_static.py). */
"use strict";

var DEFAULT_PYODIDE = "https://cdn.jsdelivr.net/npm/pyodide@0.29.5/";  // used only with --pyodide-cdn
var engine = null;   // Promise of a ready Pyodide with chess_leaks importable

function post(type, data) { self.postMessage(Object.assign({ type: type }, data || {})); }

function UserError(message, status) { this.message = message; this.status = status || 400; }

function boot(indexURL) {
  importScripts(indexURL + "pyodide.js");
  return loadPyodide({ indexURL: indexURL }).then(function (py) {
    return fetch("py/manifest.json").then(function (r) { return r.json(); }).then(function (manifest) {
      var sitePackages = py.runPython("import site; site.getsitepackages()[0]");
      var files = manifest.wheels.concat([manifest.package]);
      return Promise.all(files.map(function (name) {
        return fetch("py/" + name).then(function (r) {
          if (!r.ok) throw new Error("missing " + name);
          return r.arrayBuffer();
        });
      })).then(function (buffers) {
        buffers.forEach(function (buf) { py.unpackArchive(buf, "zip", { extractDir: sitePackages }); });
        py.runPython("import chess_leaks.browser");
        return py;
      });
    });
  });
}

function start(indexURL) {
  if (!engine) {
    engine = boot(indexURL || DEFAULT_PYODIDE);
    engine.catch(function () { engine = null; });  // allow a retry after a failed load
  }
  return engine;
}

// ------------------------------------------------------------------ downloads

function wait(ms) { return new Promise(function (resolve) { setTimeout(resolve, ms); }); }

function getJSON(url, site, attempt) {
  attempt = attempt || 0;
  return fetch(url).catch(function () {
    throw new UserError("Couldn't reach " + site + ". Check your internet connection and try again.", 502);
  }).then(function (resp) {
    if (resp.status === 404) throw new UserError(site + " has no player with that username.", 404);
    // Lichess asks clients to wait a full minute after a 429, so only Chess.com is retried quickly.
    if (((resp.status === 429 && site !== "Lichess") || resp.status >= 500) && attempt < 3) {
      return wait(800 * Math.pow(2, attempt)).then(function () { return getJSON(url, site, attempt + 1); });
    }
    if (resp.status === 429) throw new UserError(site + " is rate-limiting requests right now. Wait a minute and try again.", 429);
    if (!resp.ok) throw new UserError(site + " returned an error (HTTP " + resp.status + "). Try again in a moment.", 502);
    return resp.json();
  });
}

function windowStart(months) {
  var now = new Date();
  var index = now.getUTCFullYear() * 12 + now.getUTCMonth() - (months - 1);
  return [Math.floor(index / 12), (index % 12) + 1];
}

function fetchChesscom(username, months, progress) {
  var user = encodeURIComponent(username.toLowerCase());
  var base = "https://api.chess.com/pub/player/" + user;
  progress("fetch", "Looking up " + username + " on Chess.com", 0);
  return getJSON(base + "/games/archives", "Chess.com").then(function (data) {
    var first = windowStart(months);
    var wanted = (data.archives || []).map(function (url) {
      var parts = url.replace(/\/$/, "").split("/");
      return { url: url, year: Number(parts[parts.length - 2]), month: Number(parts[parts.length - 1]) };
    }).filter(function (a) {
      return a.year > first[0] || (a.year === first[0] && a.month >= first[1]);
    });
    var games = [];
    var chain = Promise.resolve();
    wanted.forEach(function (a, i) {
      chain = chain.then(function () {
        return getJSON(a.url, "Chess.com").then(function (month) {
          var batch = month.games || [];
          games = games.concat(batch);
          var label = new Date(Date.UTC(a.year, a.month - 1, 1)).toLocaleDateString("en-US", { month: "short", year: "numeric", timeZone: "UTC" });
          progress("fetch", label + ": " + batch.length + " games", (i + 1) / wanted.length);
        });
      });
    });
    return chain.then(function () {
      return getJSON(base, "Chess.com").then(function (p) {
        return { username: p.username || username, name: p.name, avatar: p.avatar, title: p.title,
                 url: p.url || "https://www.chess.com/member/" + user };
      }).catch(function () {
        return { username: username, url: "https://www.chess.com/member/" + user };
      }).then(function (profile) { return { games: games, profile: profile }; });
    });
  });
}

function fetchLichess(username, months, maxGames, progress) {
  var first = windowStart(months);
  var since = Date.UTC(first[0], first[1] - 1, 1);
  var user = encodeURIComponent(username);
  var url = "https://lichess.org/api/games/user/" + user + "?since=" + since + "&max=" + maxGames +
    "&clocks=true&opening=true&accuracy=true&moves=true&finished=true";
  progress("fetch", "Streaming games from Lichess", 0);
  return fetch(url, { headers: { Accept: "application/x-ndjson" } }).catch(function () {
    throw new UserError("Couldn't reach Lichess. Check your internet connection and try again.", 502);
  }).then(function (resp) {
    if (resp.status === 404) throw new UserError("Lichess has no player with that username.", 404);
    if (resp.status === 429) throw new UserError("Lichess is rate-limiting requests right now. Wait a minute and try again.", 429);
    if (!resp.ok) throw new UserError("Lichess returned an error (HTTP " + resp.status + "). Try again in a moment.", 502);
    var games = [];
    var buffer = "";
    var decoder = new TextDecoder();
    function take(line) {
      line = line.trim();
      if (!line) return;
      try { games.push(JSON.parse(line)); } catch (e) { return; }
      if (games.length % 50 === 0) progress("fetch", games.length + " games so far", Math.min(games.length / maxGames, 0.99));
    }
    function pump(reader) {
      return reader.read().then(function (chunk) {
        if (chunk.done) { take(buffer); return; }
        buffer += decoder.decode(chunk.value, { stream: true });
        var cut;
        while ((cut = buffer.indexOf("\n")) >= 0) { take(buffer.slice(0, cut)); buffer = buffer.slice(cut + 1); }
        return pump(reader);
      });
    }
    return pump(resp.body.getReader()).then(function () {
      progress("fetch", games.length + " games downloaded", 1);
      return getJSON("https://lichess.org/api/user/" + user, "Lichess").then(function (p) {
        return { username: p.username || username, title: p.title, url: "https://lichess.org/@/" + user };
      }).catch(function () {
        return { username: username, url: "https://lichess.org/@/" + user };
      }).then(function (profile) { return { games: games, profile: profile }; });
    });
  });
}

// ------------------------------------------------------------------ messages

self.onmessage = function (event) {
  var msg = event.data || {};
  if (msg.type === "init") {
    start(msg.pyodideUrl).then(function () { post("ready"); }, function () { /* reported on use */ });
    return;
  }
  if (msg.type !== "analyze") return;
  var id = msg.id;
  function progress(stage, message, fraction) {
    post("progress", { id: id, stage: stage, message: message, fraction: fraction === undefined ? null : fraction });
  }
  var ready = start(msg.pyodideUrl);
  var download = msg.site === "lichess"
    ? fetchLichess(msg.username, msg.months, msg.maxGames || 1500, progress)
    : fetchChesscom(msg.username, msg.months, progress);

  download.then(function (fetched) {
    if (!fetched.games.length) {
      throw new UserError("No games found for " + msg.username + " on " + (msg.site === "lichess" ? "Lichess" : "Chess.com") +
        " in the last " + msg.months + " month" + (msg.months === 1 ? "" : "s") + ". Try a longer period.", 404);
    }
    progress("parse", "Starting the analysis engine", 0);
    return ready.catch(function () {
      throw new UserError("Couldn't load the analysis engine. Check your connection and reload the page.", 503);
    }).then(function (py) {
      var browser = py.pyimport("chess_leaks.browser");
      var out = browser.analyze(JSON.stringify(fetched.games), msg.site, msg.username, msg.months, msg.tz || "UTC",
        JSON.stringify(fetched.profile), progress);
      browser.destroy();
      var parsed = JSON.parse(out);
      if (parsed.error) throw new UserError(parsed.error, parsed.status);
      post("result", { id: id, report: parsed.report });
    });
  }).catch(function (err) {
    var message = err instanceof UserError ? err.message : "Something went wrong while analyzing these games. Please try again.";
    if (!(err instanceof UserError)) console.error(err);
    post("failure", { id: id, error: message, status: err.status || 500 });
  });
};
