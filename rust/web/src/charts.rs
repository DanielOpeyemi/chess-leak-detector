//! The charts, drawn as SVG and HTML by hand. Lines stretch with their card
//! (no redraw on resize); every label is real text beside them.

use crate::state::{App, Tip};
use chess_leaks_core::analyze::{commas, n1};
use chess_leaks_core::dates::{civil, days_from, long, month_name, short};
use chess_leaks_core::model::Outcome;
use chess_leaks_core::report::*;
use leptos::prelude::*;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

/// Set around the saved copy of a report, where nothing may move.
#[derive(Clone, Copy)]
pub struct Still;

pub fn is_still() -> bool {
    use_context::<Still>().is_some()
        || window().match_media("(prefers-reduced-motion: reduce)").ok().flatten().is_some_and(|m| m.matches())
}

pub fn pct(v: Option<f64>) -> String {
    v.map_or("n/a".into(), |v| format!("{}%", n1(v)))
}
pub fn signed(v: f64) -> String {
    let t = n1(v.abs());
    if t == "0" { t } else if v > 0.0 { format!("+{t}") } else { format!("\u{2212}{t}") }
}

// ---------------------------------------------------------------- tooltip

type Rows = Vec<(String, String)>;

/// Handlers that show a tooltip on hover, tap or keyboard focus.
pub fn tip_on(head: String, rows: Rows) -> (impl Fn(web_sys::PointerEvent) + Clone, impl Fn(web_sys::PointerEvent) + Clone) {
    let app = expect_context::<App>();
    let over = move |e: web_sys::PointerEvent| app.tip.set(Some(Tip { x: f64::from(e.client_x()), y: f64::from(e.client_y()), head: head.clone(), rows: rows.clone() }));
    let out = move |_: web_sys::PointerEvent| app.tip.set(None);
    (over, out)
}

#[component]
pub fn Tooltip() -> impl IntoView {
    let app = expect_context::<App>();
    move || app.tip.get().map(|t| {
        let wide = window().inner_width().ok().and_then(|w| w.as_f64()).unwrap_or(1200.0);
        let flip = if t.x > wide - 220.0 { "calc(-100% - 14px)" } else { "14px" };
        let rise = if t.y < 130.0 { "18px" } else { "calc(-100% - 14px)" };
        view! {
            <div class="tooltip" role="tooltip" style=format!("left:{}px;top:{}px;transform:translate({flip},{rise})", t.x, t.y)>
                <strong>{t.head}</strong>
                {t.rows.into_iter().map(|(v, l)| view! { <span><b>{v}</b>" "{l}</span> }).collect_view()}
            </div>
        }
    })
}

// ---------------------------------------------------------------- counting up

fn next_frame(f: impl FnOnce(f64) + 'static) {
    let f = Closure::once_into_js(f);
    let _ = window().request_animation_frame(f.unchecked_ref());
}

/// "1,505" or "84.4%" that counts up when it appears.
#[component]
pub fn CountUp(#[prop(into)] text: String) -> impl IntoView {
    let start = text.find(|c: char| c.is_ascii_digit()).unwrap_or(0);
    let len = text[start..].find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',').unwrap_or(text.len() - start);
    let number: Option<f64> = text[start..start + len].replace(',', "").parse().ok();
    let (still, shown) = (is_still(), RwSignal::new(text.clone()));
    if let (false, Some(target)) = (still, number) {
        let (before, after) = (text[..start].to_string(), text[start + len..].to_string());
        let (decimals, grouped) = (text[start..start + len].split_once('.').map_or(0, |d| d.1.len()), text[start..start + len].contains(','));
        let draw = move |k: f64| {
            let v = target * k;
            let mid = if decimals > 0 { format!("{v:.decimals$}") } else if grouped { commas(v.round() as usize) } else { format!("{v:.0}") };
            format!("{before}{mid}{after}")
        };
        shown.set(draw(0.0));
        fn step(t0: Option<f64>, draw: impl Fn(f64) -> String + 'static, shown: RwSignal<String>, full: String) {
            next_frame(move |now| {
                let t0 = t0.unwrap_or(now + 260.0); // the card arrives first
                let k = ((now - t0) / 900.0).clamp(0.0, 1.0);
                let done = k >= 1.0;
                let text = if done { full.clone() } else { draw(1.0 - (1.0 - k).powi(4)) };
                if shown.try_set(text).is_none() && !done {
                    step(Some(t0), draw, shown, full);
                }
            });
        }
        step(None, draw, shown, text.clone());
    }
    view! { <span class="count" aria-label=text><span aria-hidden="true">{shown}</span></span> }
}

// ---------------------------------------------------------------- lines

/// A smooth path through every point that never overshoots (monotone cubic).
fn smooth(p: &[(f64, f64)]) -> String {
    let n = p.len();
    if n < 2 {
        return String::new();
    }
    let slope: Vec<f64> = p.windows(2).map(|w| (w[1].1 - w[0].1) / (w[1].0 - w[0].0).max(1e-9)).collect();
    let mut m = vec![slope[0]; n];
    m[n - 1] = slope[n - 2];
    for i in 1..n - 1 {
        m[i] = if slope[i - 1] * slope[i] <= 0.0 { 0.0 } else { 2.0 * slope[i - 1] * slope[i] / (slope[i - 1] + slope[i]) };
    }
    let mut d = format!("M{:.1} {:.1}", p[0].0, p[0].1);
    for i in 0..n - 1 {
        let h = (p[i + 1].0 - p[i].0) / 3.0;
        d += &format!("C{:.1} {:.1} {:.1} {:.1} {:.1} {:.1}", p[i].0 + h, p[i].1 + m[i] * h, p[i + 1].0 - h, p[i + 1].1 - m[i + 1] * h, p[i + 1].0, p[i + 1].1);
    }
    d
}

/// A small trend line for a number card.
#[component]
pub fn Spark(values: Vec<f64>, color: &'static str) -> impl IntoView {
    let (lo, hi) = values.iter().fold((f64::MAX, f64::MIN), |(a, b), &v| (a.min(v), b.max(v)));
    let n = values.len().max(2) as f64 - 1.0;
    let p: Vec<(f64, f64)> = values.iter().enumerate().map(|(i, v)| (100.0 * i as f64 / n, 36.0 - 30.0 * (v - lo) / (hi - lo).max(1e-6))).collect();
    let last = p.last().copied().unwrap_or((100.0, 20.0));
    let line = smooth(&p);
    let area = format!("{line}L100 40L0 40Z");
    (values.len() > 2).then(|| view! {
        <div class="spark" aria-hidden="true" style=format!("--c:var(--{color})")>
            <svg viewBox="0 0 100 40" preserveAspectRatio="none">
                <path class="area" d=area fill=format!("url(#fade-{color})") />
                <path class="line" d=line />
            </svg>
            <i style=format!("top:{:.1}%", 100.0 * last.1 / 40.0)></i>
        </div>
    })
}

fn nice_step(span: f64, count: f64) -> f64 {
    let raw = (span / count).max(1.0);
    let mag = 10f64.powf(raw.log10().floor());
    let norm = raw / mag;
    mag * if norm < 1.5 { 1.0 } else if norm < 3.0 { 2.0 } else if norm < 7.0 { 5.0 } else { 10.0 }
}

pub fn class_color(key: &str) -> &'static str {
    match key { "blitz" => "violet", "bullet" => "amber", "rapid" => "teal", "classical" => "green", _ => "pink" }
}

/// Rating over time for one time control, with the peak marked.
#[component]
pub fn RatingChart(series: RatingSeries) -> impl IntoView {
    let app = expect_context::<App>();
    let color = class_color(&series.key);
    let pts = StoredValue::new(series.points.clone());
    let (d0, d1) = (series.points[0].0, series.points[series.points.len() - 1].0.max(series.points[0].0 + 1));
    let (lo, hi) = series.points.iter().fold((i64::MAX, i64::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
    let pad = ((hi - lo) as f64 * 0.12).max(10.0);
    let step = nice_step((hi - lo) as f64 + 2.0 * pad, 4.0);
    let (y0, y1) = (((lo as f64 - pad) / step).floor() * step, ((hi as f64 + pad) / step).ceil() * step);
    let x = move |day: i64| 1000.0 * (day - d0) as f64 / (d1 - d0) as f64;
    let y = move |v: f64| 300.0 * (1.0 - (v - y0) / (y1 - y0));
    let path: Vec<(f64, f64)> = series.points.iter().map(|p| (x(p.0), y(p.1 as f64))).collect();
    let line = smooth(&path);
    let area = format!("{line}L1000 300L0 300Z");
    let ticks: Vec<f64> = (0..).map(|i| y0 + step * f64::from(i)).take_while(|v| *v <= y1 + 0.01).collect();
    let mut months = vec![];
    let (mut yy, mut mm, _) = civil(d0);
    loop {
        (yy, mm) = if mm == 12 { (yy + 1, 1) } else { (yy, mm + 1) };
        let day = days_from(yy, mm, 1);
        if day > d1 { break }
        months.push((x(day) / 10.0, month_name(mm)));
    }
    let every = if months.len() > 7 { 2 } else { 1 };
    let peak = *series.points.iter().max_by_key(|p| (p.1, -p.0)).unwrap_or(&series.points[0]);
    let (px, py) = (x(peak.0) / 10.0, y(peak.1 as f64) / 3.0);
    let at = RwSignal::new(None::<usize>);
    let show = move |i: usize, sx: f64, sy: f64| {
        let i = i.min(pts.with_value(Vec::len) - 1);
        let (day, v) = pts.with_value(|p| p[i]);
        at.set(Some(i));
        app.tip.set(Some(Tip { x: sx, y: sy, head: long(day), rows: vec![(v.to_string(), "at the end of the day".into())] }));
    };
    let hover = move |e: web_sys::PointerEvent| {
        let Some(el) = e.current_target().map(|t| t.unchecked_into::<web_sys::Element>()) else { return };
        let r = el.get_bounding_client_rect();
        let day = d0 as f64 + (f64::from(e.client_x()) - r.left()) / r.width() * (d1 - d0) as f64;
        let i = pts.with_value(|p| (0..p.len()).min_by_key(|&i| ((p[i].0 as f64 - day).abs() * 10.0) as i64).unwrap_or(0));
        show(i, f64::from(e.client_x()), f64::from(e.client_y()));
    };
    let clear = move || { at.set(None); app.tip.set(None) };
    let keys = move |e: web_sys::KeyboardEvent| {
        let n = pts.with_value(Vec::len);
        let i = match e.key().as_str() {
            "ArrowLeft" => at.get().map_or(n - 1, |i| i.saturating_sub(1)),
            "ArrowRight" => at.get().map_or(n - 1, |i| (i + 1).min(n - 1)),
            _ => return,
        };
        e.prevent_default();
        let Some(el) = e.current_target().map(|t| t.unchecked_into::<web_sys::Element>()) else { return };
        let r = el.get_bounding_client_rect();
        let (day, v) = pts.with_value(|p| p[i]);
        show(i, r.left() + r.width() * x(day) / 1000.0, r.top() + r.height() * y(v as f64) / 300.0);
    };
    let label = format!("{} rating from {} on {} to {} on {}, peak {}. Use the left and right arrow keys to step through days.", series.label,
        series.points[0].1, short(d0), series.points[series.points.len() - 1].1, short(d1), peak.1);
    view! {
        <div class="rating" style=format!("--c:var(--{color})")>
            <div class="y-axis" aria-hidden="true">{ticks.iter().map(|v| view! { <span style=format!("top:{:.2}%", y(*v) / 3.0)>{format!("{v:.0}")}</span> }).collect_view()}</div>
            <div class="plot" tabindex="0" role="img" aria-label=label on:pointermove=hover on:pointerdown=hover on:pointerleave=move |_| clear() on:blur=move |_| clear() on:keydown=keys>
                <svg viewBox="0 0 1000 300" preserveAspectRatio="none" aria-hidden="true">
                    {ticks.iter().map(|v| view! { <line class="grid" x1="0" x2="1000" y1=y(*v) y2=y(*v) /> }).collect_view()}
                    <g class="reveal"><path class="area" d=area fill=format!("url(#fade-{color})") /><path class="line" d=line /></g>
                </svg>
                <div class="peak" style=format!("left:{px:.2}%;top:{py:.2}%") class:left={px > 88.0} class:right={px < 12.0}><span>{format!("Peak {}", peak.1)}</span></div>
                {move || at.get().map(|i| {
                    let (day, v) = pts.with_value(|p| p[i]);
                    view! { <i class="hair" style=format!("left:{:.2}%", x(day) / 10.0)></i><i class="dot" style=format!("left:{:.2}%;top:{:.2}%", x(day) / 10.0, y(v as f64) / 3.0)></i> }
                })}
            </div>
            <div class="x-axis" aria-hidden="true">{months.into_iter().step_by(every).map(|(at, m)| view! { <span style=format!("left:{at:.2}%")>{m}</span> }).collect_view()}</div>
        </div>
    }
}

// ---------------------------------------------------------------- results

const WDL: [(&str, &str); 3] = [("win", "Wins"), ("draw", "Draws"), ("loss", "Losses")];

fn wdl(r: &Rate) -> [usize; 3] {
    [r.win, r.draw, r.loss]
}

/// Wins, draws and losses as a ring, with the score in the middle.
#[component]
pub fn Donut(rate: Rate) -> impl IntoView {
    let total = rate.games.max(1) as f64;
    let mut from = 0.0;
    let arcs = WDL.iter().zip(wdl(&rate)).filter(|(_, n)| *n > 0).map(|((key, _), n)| {
        let share = 100.0 * n as f64 / total;
        let (start, len) = (from, (share - 1.2).max(0.4));
        from += share;
        view! { <circle class=format!("arc {key}") cx="60" cy="60" r="50" pathLength="100" stroke-dasharray=format!("{len:.2} 100") stroke-dashoffset=format!("{:.2}", -start) /> }
    }).collect_view();
    view! {
        <div class="donut">
            <svg viewBox="0 0 120 120" role="img" aria-label=format!("{} wins, {} draws, {} losses", rate.win, rate.draw, rate.loss)>
                <circle class="track" cx="60" cy="60" r="50" />
                <g>{arcs}</g>
            </svg>
            <div class="donut-text"><strong><CountUp text=pct(rate.score_pct) /></strong><span>"score"</span></div>
        </div>
    }
}

pub fn legend(rate: &Rate) -> impl IntoView {
    let total = rate.games.max(1) as f64;
    WDL.iter().zip(wdl(rate)).map(|((key, label), n)| view! {
        <li><i class=format!("key {key}")></i><span>{*label}</span><b>{commas(n)}</b><em>{format!("{:.0}%", 100.0 * n as f64 / total)}</em></li>
    }).collect_view()
}

/// The newest results as a strip, oldest on the left.
#[component]
pub fn Recent(results: Vec<Outcome>) -> impl IntoView {
    let count = |o| results.iter().filter(|r| **r == o).count();
    let label = format!("Last {} games: {} wins, {} draws, {} losses", results.len(), count(Outcome::Win), count(Outcome::Draw), count(Outcome::Loss));
    view! {
        <div class="recent" role="img" aria-label=label>
            {results.iter().enumerate().map(|(i, r)| {
                let c = match r { Outcome::Win => "win", Outcome::Draw => "draw", Outcome::Loss => "loss" };
                view! { <i class=c style=format!("--i:{i}")></i> }
            }).collect_view()}
        </div>
    }
}

fn thin(rate: &Rate) -> impl IntoView {
    view! { <div class="wdl" aria-hidden="true">{WDL.iter().zip(wdl(rate)).filter(|(_, n)| *n > 0).map(|((k, _), n)| view! { <i class=*k style=format!("flex:{n}")></i> }).collect_view()}</div> }
}

/// Rows of "in these games you score this much", with a marker at what the
/// ratings predicted.
#[component]
pub fn ScoreRows(rows: Vec<Row>, #[prop(default = "violet")] color: &'static str) -> impl IntoView {
    view! {
        <ul class="score-rows" style=format!("--c:var(--{color})")>
            {rows.into_iter().enumerate().map(|(i, r)| {
                let (rate, score) = (r.rate.clone(), r.rate.score_pct.unwrap_or(0.0));
                let mut tips = vec![(pct(rate.score_pct), "score".into()), (format!("{}\u{2013}{}\u{2013}{}", rate.win, rate.draw, rate.loss), "won, drew, lost".into())];
                if rate.expected_pct.is_some() { tips.push((pct(rate.expected_pct), "predicted by ratings".into())) }
                let (over, out) = tip_on(r.label.clone(), tips);
                let down = over.clone();
                view! {
                    <li style=format!("--i:{i}") on:pointermove=over on:pointerdown=down on:pointerleave=out>
                        <span class="row-label">{r.label}</span>
                        <b>{pct(rate.score_pct)}</b>
                        <div class="track"><i style=format!("width:{score:.1}%")></i>{rate.expected_pct.map(|e| view! { <u style=format!("left:{e:.1}%")></u> })}</div>
                        <small>{format!("{} games", commas(rate.games))}{rate.expected_pct.map(|e| format!(", ratings predict {}%", n1(e)))}</small>
                    </li>
                }
            }).collect_view()}
        </ul>
    }
}

/// How a leak's games split, or how two groups of games compare.
#[component]
pub fn VizChart(viz: Viz) -> impl IntoView {
    let tone = |t: Tone| match t { Tone::Bad => "bad", Tone::Good => "good", Tone::Neutral => "neutral", Tone::Neutral2 => "neutral2", Tone::Muted => "muted" };
    match viz {
        Viz::Segments { title, items } => {
            let total = items.iter().map(|s| s.value).sum::<usize>().max(1) as f64;
            view! {
                <figure class="viz">
                    <figcaption>{title}</figcaption>
                    <div class="segments" aria-hidden="true">{items.iter().filter(|s| s.value > 0).map(|s| {
                        view! { <i class=tone(s.tone) style=format!("flex:{}", s.value)></i> }
                    }).collect_view()}</div>
                    <ul class="legend">{items.iter().map(|s| view! {
                        <li><i class=format!("key {}", tone(s.tone))></i><span>{s.label.clone()}</span><b>{commas(s.value)}</b><em>{format!("{:.0}%", 100.0 * s.value as f64 / total)}</em></li>
                    }).collect_view()}</ul>
                </figure>
            }.into_any()
        }
        Viz::Compare { items } => {
            let marked = items.iter().any(|b| b.expected.is_some());
            view! {
                <figure class="viz">
                    <ul class="score-rows">{items.into_iter().enumerate().map(|(i, b)| view! {
                        <li class=tone(b.tone) style=format!("--i:{i}")>
                            <span class="row-label">{b.label}</span><b>{pct(Some(b.value))}</b>
                            <div class="track"><i style=format!("width:{:.1}%", b.value)></i>{b.expected.map(|e| view! { <u style=format!("left:{e:.1}%")></u> })}</div>
                            {b.expected.map(|e| view! { <small>{format!("ratings predict {}%", n1(e))}</small> })}
                        </li>
                    }).collect_view()}</ul>
                    {marked.then(|| view! { <figcaption class="marker-note"><u></u>"marks the score your opponents' ratings predict"</figcaption> })}
                </figure>
            }.into_any()
        }
    }
}

// ---------------------------------------------------------------- heat

/// Violet to pink to amber as `t` goes from 0 to 1.
fn heat(t: f64) -> String {
    const STOPS: [(f64, [f64; 4]); 5] = [(0.0, [112.0, 92.0, 230.0, 0.0]), (0.18, [112.0, 88.0, 235.0, 0.42]), (0.45, [150.0, 80.0, 240.0, 0.8]),
        (0.75, [240.0, 80.0, 143.0, 0.95]), (1.0, [255.0, 198.0, 92.0, 1.0])];
    let t = t.clamp(0.0, 1.0);
    let i = STOPS.windows(2).position(|w| t <= w[1].0).unwrap_or(3);
    let ((a, ca), (b, cb)) = (STOPS[i], STOPS[i + 1]);
    let k = (t - a) / (b - a);
    let c: Vec<f64> = (0..4).map(|j| ca[j] + (cb[j] - ca[j]) * k).collect();
    format!("rgba({:.0},{:.0},{:.0},{:.2})", c[0], c[1], c[2], c[3])
}

pub fn heat_key(low: &'static str, high: &'static str) -> impl IntoView {
    view! { <div class="heat-key" aria-hidden="true"><span>{low}</span><i></i><span>{high}</span></div> }
}

/// A board glowing where the player's pieces get taken, seen from their side.
#[component]
pub fn Board(squares: Vec<u32>, black: bool) -> impl IntoView {
    let total = squares.iter().sum::<u32>().max(1) as f64;
    let most = squares.iter().copied().max().unwrap_or(1).max(1) as f64;
    let name = |sq: usize| format!("{}{}", (b'a' + (sq % 8) as u8) as char, sq / 8 + 1);
    let mut order: Vec<usize> = (0..64).collect();
    order.sort_by_key(|&s| std::cmp::Reverse(squares[s]));
    let top: Vec<usize> = order.into_iter().take(3).filter(|&s| squares[s] > 0).collect();
    let label = format!("Chessboard. You lose the most material on {}.", top.iter().map(|&s| name(s)).collect::<Vec<_>>().join(", "));
    view! {
        <div class="board" role="img" aria-label=label>
            {(0..64).map(|i| {
                let (row, col) = (i / 8, i % 8);
                let sq = if black { row * 8 + (7 - col) } else { (7 - row) * 8 + col };
                let t = (squares[sq] as f64 / most).powf(0.8);
                let (over, out) = tip_on(name(sq), vec![(format!("{:.1}%", 100.0 * squares[sq] as f64 / total), "of the material you lose".into())]);
                let down = over.clone();
                let light = (sq / 8 + sq % 8) % 2 == 1;
                view! {
                    <div class="sq" class:light=light class:hot={t > 0.62} style=format!("--h:{};--d:{}", heat(t), row + col) on:pointermove=over on:pointerdown=down on:pointerleave=out>
                        {top.contains(&sq).then(|| view! { <span>{name(sq)}</span> })}
                    </div>
                }
            }).collect_view()}
        </div>
    }
}

const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

pub fn hour_label(h: usize) -> String {
    match h { 0 => "12 am".into(), 12 => "12 pm".into(), h if h < 12 => format!("{h} am"), h => format!("{} pm", h - 12) }
}

/// Every hour of the week, brighter where more games were played.
#[component]
pub fn WeekMap(hours: Vec<Vec<Cell>>) -> impl IntoView {
    let most = hours.iter().flatten().map(|c| c.games).max().unwrap_or(1).max(1) as f64;
    let (d, h) = (0..7).flat_map(|d| (0..24).map(move |h| (d, h))).max_by_key(|&(d, h)| hours[d][h].games).unwrap_or((0, 0));
    let label = format!("Games by weekday and hour. Busiest: {} at {}, {} games.", DAYS[d], hour_label(h), hours[d][h].games);
    view! {
        <div class="week" role="img" aria-label=label>
            {hours.into_iter().enumerate().map(|(d, row)| view! {
                <span class="day">{DAYS[d]}</span>
                {row.into_iter().enumerate().map(|(h, c)| {
                    let t = (f64::from(c.games) / most).powf(0.65);
                    let n = f64::from(c.games.max(1));
                    let rows = if c.games == 0 { vec![("0".into(), "games".into())] } else { vec![
                        (c.games.to_string(), if c.games == 1 { "game" } else { "games" }.into()), (pct(Some(100.0 * c.points / n)), "score".into()),
                        (pct(Some(100.0 * c.expected / n)), "predicted by ratings".into())] };
                    let (over, out) = tip_on(format!("{}, {}", DAYS[d], hour_label(h)), rows);
                    let down = over.clone();
                    view! { <i class="hour" class:hot={t > 0.7} style=format!("--h:{};--d:{}", heat(t), h / 2 + d) on:pointermove=over on:pointerdown=down on:pointerleave=out></i> }
                }).collect_view()}
            }).collect_view()}
            <span></span>
            {(0..24).map(|h| view! { <span class="hour-name">{(h % 6 == 0).then(|| hour_label(h))}</span> }).collect_view()}
        </div>
    }
}

// ---------------------------------------------------------------- tables

/// Openings with their results and how each compares with the player's norm.
#[component]
pub fn OpeningTable(rows: Vec<OpeningRow>) -> impl IntoView {
    let widest = rows.iter().map(|r| r.delta_pts.abs()).fold(6.0, f64::max);
    view! {
        <div class="table-wrap"><table class="openings">
            <thead><tr><th scope="col">"Opening"</th><th scope="col" class="num">"Games"</th><th scope="col" class="hide-s">"Results"</th><th scope="col" class="num">"Score"</th><th scope="col">"vs. your average"</th></tr></thead>
            <tbody>{rows.into_iter().map(|r| {
                let w = 50.0 * r.delta_pts.abs() / widest;
                let up = r.delta_pts >= 0.0;
                view! {
                    <tr>
                        <th scope="row"><span class="op">{r.name}</span><small>{r.eco}</small>
                            {r.mark.map(|m| match m { Mark::Leak => view! { <b class="mark medium" title="Flagged as a leak">"?"</b> }, Mark::Strength => view! { <b class="mark good" title="Flagged as a strength">"!"</b> } })}</th>
                        <td class="num">{commas(r.rate.games)}</td>
                        <td class="hide-s">{thin(&r.rate)}</td>
                        <td class="num strong">{pct(r.rate.score_pct)}</td>
                        <td><div class="diverge" class:up=up><div><i style=format!("width:{w:.1}%;{}:50%", if up { "left" } else { "right" })></i></div><b>{signed(r.delta_pts)}</b></div></td>
                    </tr>
                }
            }).collect_view()}</tbody>
        </table></div>
    }
}

/// Wins on the right, losses on the left, by how the game ended.
#[component]
pub fn EndingBars(ends: Endings) -> impl IntoView {
    let mut keys: Vec<(String, usize, usize)> = vec![];
    for (list, won) in [(&ends.wins, true), (&ends.losses, false)] {
        for e in list {
            let i = keys.iter().position(|k| k.0 == e.label).unwrap_or_else(|| { keys.push((e.label.clone(), 0, 0)); keys.len() - 1 });
            if won { keys[i].1 = e.count } else { keys[i].2 = e.count }
        }
    }
    keys.sort_by_key(|k| std::cmp::Reverse(k.1 + k.2));
    let most = keys.iter().map(|k| k.1.max(k.2)).max().unwrap_or(1).max(1) as f64;
    view! {
        <ul class="mirror">
            <li class="mirror-head"><span>"Lost"</span><span></span><span>"Won"</span></li>
            {keys.into_iter().map(|(label, w, l)| view! {
                <li><div class="l"><b>{commas(l)}</b><i class="loss" style=format!("width:{:.1}%", 78.0 * l as f64 / most)></i></div><span>{label}</span><div class="w"><i class="win" style=format!("width:{:.1}%", 78.0 * w as f64 / most)></i><b>{commas(w)}</b></div></li>
            }).collect_view()}
        </ul>
    }
}
