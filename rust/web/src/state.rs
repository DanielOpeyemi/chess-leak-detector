//! What the app knows right now, and the actions that change it.

use crate::fetch;
use chess_leaks_core::analyze::{build, LocalTime};
use chess_leaks_core::dates::{window_start, DAY_MS};
use chess_leaks_core::demo;
use chess_leaks_core::model::Game;
use chess_leaks_core::report::{Meta, Report};
use leptos::prelude::*;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Site {
    Chesscom,
    Lichess,
}

impl Site {
    pub fn label(self) -> &'static str {
        match self { Site::Chesscom => "Chess.com", Site::Lichess => "Lichess" }
    }
    pub fn key(self) -> &'static str {
        match self { Site::Chesscom => "chesscom", Site::Lichess => "lichess" }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Landing,
    Working,
    Report,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Overview,
    Leaks,
    Openings,
    Habits,
    Games,
    Method,
}

impl Page {
    pub const ALL: [Page; 6] = [Page::Overview, Page::Leaks, Page::Openings, Page::Habits, Page::Games, Page::Method];
    pub fn key(self) -> &'static str {
        match self {
            Page::Overview => "overview", Page::Leaks => "leaks", Page::Openings => "openings",
            Page::Habits => "habits", Page::Games => "games", Page::Method => "method",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Page::Overview => "Overview", Page::Leaks => "Leaks", Page::Openings => "Openings",
            Page::Habits => "Habits", Page::Games => "Games", Page::Method => "How it works",
        }
    }
    pub fn from_hash(hash: &str) -> Option<Page> {
        Page::ALL.into_iter().find(|p| p.key() == hash.trim_start_matches('#'))
    }
}

#[derive(Clone, Default, PartialEq)]
pub struct Progress {
    pub title: String,
    pub line: String,
    pub games: usize,
    pub done: f64,
}

/// The games behind the report on screen, kept so a shorter period is instant.
struct Loaded {
    games: Vec<Game>,
    meta: Meta,
    site: Option<Site>,
    months: u32,
}

#[derive(Clone, PartialEq)]
pub struct Tip {
    pub x: f64,
    pub y: f64,
    pub head: String,
    /// (value, what it is)
    pub rows: Vec<(String, String)>,
}

#[derive(Clone, Copy)]
pub struct App {
    pub view: RwSignal<View>,
    pub page: RwSignal<Page>,
    pub report: RwSignal<Option<Arc<Report>>>,
    pub progress: RwSignal<Progress>,
    pub error: RwSignal<Option<String>>,
    pub tip: RwSignal<Option<Tip>>,
    pub site: RwSignal<Site>,
    pub months: RwSignal<u32>,
    pub username: RwSignal<String>,
    loaded: StoredValue<Option<Loaded>>,
    abort: StoredValue<Option<web_sys::AbortController>, LocalStorage>,
    run: StoredValue<u32>,
}

/// Weekday (Monday = 0) and hour on the visitor's own clock.
fn browser_time(ms: i64) -> (u32, u32) {
    let d = js_sys::Date::new(&(ms as f64).into());
    ((d.get_day() + 6) % 7, d.get_hours())
}

pub fn valid_username(name: &str) -> bool {
    let n = name.len();
    (2..=40).contains(&n) && name.as_bytes()[0].is_ascii_alphanumeric()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

impl App {
    pub fn new() -> Self {
        App {
            view: RwSignal::new(View::Landing), page: RwSignal::new(Page::Overview), report: RwSignal::new(None),
            progress: RwSignal::new(Progress::default()), error: RwSignal::new(None), tip: RwSignal::new(None),
            site: RwSignal::new(Site::Chesscom), months: RwSignal::new(6), username: RwSignal::new(String::new()),
            loaded: StoredValue::new(None), abort: StoredValue::new_local(None), run: StoredValue::new(0),
        }
    }

    pub fn is_demo(&self) -> bool {
        self.report.with(|r| r.as_ref().is_some_and(|r| r.meta.demo))
    }

    /// Builds a report from the loaded games, cut to the chosen period.
    fn show(&self, months: u32) {
        let report = self.loaded.with_value(|l| {
            let l = l.as_ref()?;
            let local: LocalTime = if l.site.is_none() { &demo::local } else { &browser_time };
            let mut meta = l.meta.clone();
            meta.months = months;
            if months >= l.months {
                return build(&l.games, meta, local);
            }
            let now = if l.site.is_none() { l.games.last()?.end_ms } else { js_sys::Date::now() as i64 };
            let since = window_start(now, months) * DAY_MS;
            let cut: Vec<Game> = l.games.iter().filter(|g| g.end_ms >= since).cloned().collect();
            meta.skipped.clear();
            build(&cut, meta, local)
        });
        match report {
            Some(r) => {
                document().set_title(&format!("{}: chess leak report", r.meta.username));
                self.months.set(months);
                self.report.set(Some(Arc::new(r)));
                self.view.set(View::Report);
            }
            None => self.fail(format!("No games in the last {months} months. Try a longer period.")),
        }
    }

    fn fail(&self, message: String) {
        self.error.set(Some(message));
        self.view.set(View::Landing);
    }

    pub fn demo(&self) {
        self.stop();
        self.loaded.set_value(Some(Loaded { games: demo::generate(demo::SEED, 182, true), meta: demo::meta(), site: None, months: 6 }));
        self.error.set(None);
        self.page.set(Page::Overview);
        set_address("?demo=1");
        self.show(6);
    }

    /// Changes the period: instantly when the games are already here.
    pub fn period(&self, months: u32) {
        let (have, site, user) = self.loaded.with_value(|l| l.as_ref().map_or((0, None, String::new()), |l| (l.months, l.site, l.meta.username.clone())));
        match site {
            Some(site) if months > have => self.analyze(site, user, months),
            _ => {
                if let Some(site) = site {
                    set_address(&address(site, &user, months));
                }
                self.show(months);
            }
        }
    }

    pub fn analyze(&self, site: Site, user: String, months: u32) {
        self.stop();
        let app = *self;
        let run = self.run.get_value();
        let Ok(controller) = web_sys::AbortController::new() else { return };
        let signal = controller.signal();
        self.abort.set_value(Some(controller));
        self.site.set(site);
        self.months.set(months);
        self.username.set(user.clone());
        self.error.set(None);
        self.page.set(Page::Overview);
        self.progress.set(Progress { title: user.clone(), line: format!("Connecting to {}", site.label()), games: 0, done: 0.0 });
        self.view.set(View::Working);
        set_address(&address(site, &user, months));
        leptos::task::spawn_local(async move {
            let started = js_sys::Date::now();
            let say = |line: String, games: usize, done: f64| {
                if app.run.get_value() == run {
                    app.progress.update(|p| { p.line = line; p.games = games; p.done = done.max(p.done); });
                }
            };
            let got = fetch::games(site, &user, months, &signal, say).await;
            if app.run.get_value() != run {
                return; // cancelled, or another analysis took over
            }
            let d = match got {
                Ok(d) => d,
                Err(fetch::Failure(why)) => return app.fail(why),
            };
            if d.fetched == 0 {
                return app.fail(format!("No games found for {user} on {} in the last {months} months. Try a longer period.", site.label()));
            }
            if d.games.is_empty() {
                return app.fail(format!("Found {} games, but none were standard chess we can analyze.", d.fetched));
            }
            app.progress.update(|p| { p.line = "Looking for leaks".into(); p.games = d.fetched; p.done = 1.0; });
            let shown = js_sys::Date::now() - started;
            fetch::breathe((700.0 - shown).clamp(120.0, 700.0) as i32).await; // long enough to read, never a flash
            if app.run.get_value() != run {
                return;
            }
            let meta = Meta {
                username: d.username.unwrap_or(user), site_label: site.label().into(), profile_url: Some(d.url), avatar: d.avatar,
                title: d.title, months, games_analyzed: 0, skipped: d.skipped, demo: false,
            };
            let mut games = d.games;
            games.sort_by_key(|g| g.end_ms);
            app.loaded.set_value(Some(Loaded { games, meta, site: Some(site), months }));
            app.show(months);
        });
    }

    /// Stops whatever is downloading.
    pub fn stop(&self) {
        self.run.update_value(|n| *n += 1);
        self.abort.update_value(|a| if let Some(a) = a.take() { a.abort() });
    }

    pub fn home(&self) {
        self.stop();
        self.view.set(View::Landing);
        self.error.set(None);
        document().set_title("Chess Leak Detector");
        set_address(&window().location().pathname().unwrap_or_else(|_| "/".into()));
    }
}

fn address(site: Site, user: &str, months: u32) -> String {
    format!("?site={}&user={}&months={months}", site.key(), js_sys::encode_uri_component(user))
}

fn set_address(to: &str) {
    if let Ok(h) = window().history() {
        let _ = h.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(to));
    }
}
