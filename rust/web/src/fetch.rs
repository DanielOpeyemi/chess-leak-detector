//! Downloads games straight from Chess.com or Lichess into the visitor's
//! browser. Both sites allow this from any page; nothing passes through a
//! server of ours.

use crate::state::Site;
use chess_leaks_core::dates::{month_name, window_start, civil, DAY_MS};
use chess_leaks_core::model::Game;
use chess_leaks_core::parse::{from_chesscom, from_lichess, Skip};
use serde::Deserialize;
use serde_json::value::RawValue;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

const LICHESS_MAX: usize = 3000; // Lichess streams about 20 games a second

#[derive(Default)]
pub struct Download {
    pub games: Vec<Game>,
    pub skipped: Vec<(String, usize)>,
    pub fetched: usize,
    pub username: Option<String>,
    pub title: Option<String>,
    pub avatar: Option<String>,
    pub url: String,
}

impl Download {
    fn add(&mut self, parsed: Result<Game, Skip>) {
        self.fetched += 1;
        match parsed {
            Ok(g) => self.games.push(g),
            Err(Skip(why)) => match self.skipped.iter_mut().find(|(w, _)| w == why) {
                Some((_, n)) => *n += 1,
                None => self.skipped.push((why.into(), 1)),
            },
        }
    }
}

pub struct Failure(pub String);

/// Lets the page draw before carrying on.
pub async fn breathe(ms: i32) {
    let wait = js_sys::Promise::new(&mut |done, _| {
        let _ = leptos::prelude::window().set_timeout_with_callback_and_timeout_and_arguments_0(&done, ms);
    });
    let _ = JsFuture::from(wait).await;
}

async fn get(url: &str, site: Site, signal: &web_sys::AbortSignal, ndjson: bool) -> Result<web_sys::Response, Failure> {
    let name = site.label();
    for attempt in 0..4 {
        let init = web_sys::RequestInit::new();
        init.set_signal(Some(signal));
        if ndjson {
            if let Ok(h) = web_sys::Headers::new() {
                let _ = h.set("Accept", "application/x-ndjson");
                init.set_headers(&h);
            }
        }
        let resp: web_sys::Response = JsFuture::from(leptos::prelude::window().fetch_with_str_and_init(url, &init)).await
            .map_err(|_| Failure(format!("Couldn't reach {name}. Check your internet connection and try again.")))?.unchecked_into();
        match resp.status() {
            200..=299 => return Ok(resp),
            404 => return Err(Failure(format!("{name} has no player with that username."))),
            // Lichess asks clients to wait a full minute after a 429, so only Chess.com is retried quickly
            429 if site == Site::Lichess || attempt == 3 => return Err(Failure(format!("{name} is limiting requests right now. Wait a minute and try again."))),
            s if (s == 429 || s >= 500) && attempt < 3 => breathe(800 << attempt).await,
            s => return Err(Failure(format!("{name} returned an error (HTTP {s}). Try again in a moment."))),
        }
    }
    Err(Failure(format!("{name} isn't answering. Try again in a moment.")))
}

async fn text(resp: web_sys::Response) -> Result<String, Failure> {
    let broken = || Failure("The download was cut off. Try again.".into());
    let promise = resp.text().map_err(|_| broken())?;
    JsFuture::from(promise).await.map_err(|_| broken())?.as_string().ok_or_else(broken)
}

#[derive(Deserialize)]
struct Archives {
    #[serde(default)]
    archives: Vec<String>,
}
#[derive(Deserialize)]
struct Month<'a> {
    #[serde(borrow, default)]
    games: Vec<&'a RawValue>,
}
#[derive(Deserialize, Default)]
struct Profile {
    username: Option<String>,
    title: Option<String>,
    avatar: Option<String>,
    url: Option<String>,
}

fn encode(user: &str) -> String {
    js_sys::encode_uri_component(user).into()
}

/// Downloads and replays the last `months` of games. `say` gets a line of
/// text, a count of games so far and how far along we are from 0 to 1.
pub async fn games(site: Site, user: &str, months: u32, signal: &web_sys::AbortSignal, say: impl Fn(String, usize, f64)) -> Result<Download, Failure> {
    let since = window_start(js_sys::Date::now() as i64, months);
    match site {
        Site::Chesscom => chesscom(user, since, signal, say).await,
        Site::Lichess => lichess(user, since, signal, say).await,
    }
}

async fn chesscom(user: &str, since: i64, signal: &web_sys::AbortSignal, say: impl Fn(String, usize, f64)) -> Result<Download, Failure> {
    let site = Site::Chesscom;
    let base = format!("https://api.chess.com/pub/player/{}", encode(&user.to_lowercase()));
    say(format!("Looking up {user} on Chess.com"), 0, 0.02);
    let body = text(get(&format!("{base}/games/archives"), site, signal, false).await?).await?;
    let list: Archives = serde_json::from_str(&body).map_err(|_| Failure("Chess.com sent something unexpected. Try again in a moment.".into()))?;
    let (y0, m0, _) = civil(since);
    let wanted: Vec<(String, i64, u32)> = list.archives.into_iter().filter_map(|url| {
        let mut parts = url.trim_end_matches('/').rsplit('/');
        let (m, y) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
        ((y, m) >= (y0, m0)).then_some((url, y, m))
    }).collect();
    let mut out = Download { url: format!("https://www.chess.com/member/{}", encode(&user.to_lowercase())), ..Default::default() };
    for (i, (url, y, m)) in wanted.iter().enumerate() {
        say(format!("Downloading {} {y}", month_name(*m)), out.fetched, (i as f64 + 0.3) / wanted.len() as f64);
        let body = text(get(url, site, signal, false).await?).await?;
        let month: Month = serde_json::from_str(&body).map_err(|_| Failure("Chess.com sent something unexpected. Try again in a moment.".into()))?;
        let n = month.games.len();
        for (j, raw) in month.games.into_iter().enumerate() {
            out.add(from_chesscom(raw, user));
            if j % 100 == 99 {
                say(format!("Replaying {} {y}", month_name(*m)), out.fetched, (i as f64 + 0.3 + 0.7 * j as f64 / n as f64) / wanted.len() as f64);
                breathe(0).await;
            }
        }
    }
    if let Ok(resp) = get(&base, site, signal, false).await {
        let p: Profile = text(resp).await.ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        // The profile's own spelling lives in its page address: .../member/Hikaru
        out.username = p.url.as_deref().and_then(|u| u.rsplit('/').next()).filter(|n| n.eq_ignore_ascii_case(user)).map(Into::into).or(p.username);
        out.title = p.title;
        out.avatar = p.avatar.filter(|a| a.starts_with("https://images.chesscomfiles.com/"));
    }
    Ok(out)
}

async fn lichess(user: &str, since: i64, signal: &web_sys::AbortSignal, say: impl Fn(String, usize, f64)) -> Result<Download, Failure> {
    let site = Site::Lichess;
    let name = encode(user);
    say(format!("Looking up {user} on Lichess"), 0, 0.02);
    let url = format!("https://lichess.org/api/games/user/{name}?since={}&max={LICHESS_MAX}&clocks=true&opening=true&accuracy=true&moves=true&finished=true", since * DAY_MS);
    let resp = get(&url, site, signal, true).await?;
    let broken = |_: JsValue| Failure("The download from Lichess was cut off. Try again.".into());
    let mut out = Download { url: format!("https://lichess.org/@/{name}"), ..Default::default() };
    let mut pending: Vec<u8> = vec![];
    let take = |line: &[u8], out: &mut Download| {
        if let Ok(raw) = serde_json::from_slice::<&RawValue>(line.trim_ascii()) {
            out.add(from_lichess(raw, user));
        }
    };
    if let Some(body) = resp.body() {
        let reader: web_sys::ReadableStreamDefaultReader = body.get_reader().unchecked_into();
        loop {
            let chunk = JsFuture::from(reader.read()).await.map_err(broken)?;
            if js_sys::Reflect::get(&chunk, &"done".into()).map_err(broken)?.is_truthy() {
                break;
            }
            let bytes: js_sys::Uint8Array = js_sys::Reflect::get(&chunk, &"value".into()).map_err(broken)?.unchecked_into();
            pending.extend(bytes.to_vec());
            while let Some(cut) = pending.iter().position(|&b| b == b'\n') {
                let line: Vec<u8> = pending.drain(..=cut).collect();
                take(&line, &mut out);
            }
            // newest first, and we can't know the total: ease toward the end
            say("Lichess sends about 20 games a second".into(), out.fetched, 1.0 - 1.0 / (1.0 + out.fetched as f64 / 300.0));
        }
        take(&pending, &mut out);
    }
    if let Ok(resp) = get(&format!("https://lichess.org/api/user/{name}"), site, signal, false).await {
        let p: Profile = text(resp).await.ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        out.username = p.username;
        out.title = p.title;
    }
    Ok(out)
}
