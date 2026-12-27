//! What's on each page of the report.

use crate::charts::*;
use crate::state::Page;
use chess_leaks_core::analyze::{commas, n1};
use chess_leaks_core::dates::{short, days_from};
use chess_leaks_core::model::{Outcome, Side};
use chess_leaks_core::report::*;
use leptos::prelude::*;
use std::sync::Arc;

#[component]
pub fn PageView(page: Page, report: Arc<Report>) -> impl IntoView {
    match page {
        Page::Overview => view! { <Overview report /> }.into_any(),
        Page::Leaks => view! { <Leaks report /> }.into_any(),
        Page::Openings => view! { <Openings report /> }.into_any(),
        Page::Habits => view! { <Habits report /> }.into_any(),
        Page::Games => view! { <GamesPage report /> }.into_any(),
        Page::Method => view! { <Method report /> }.into_any(),
    }
}

/// One card of glass.
fn pane(class: impl Into<String>, title: &str, sub: &str, aside: AnyView, body: impl IntoView) -> impl IntoView {
    view! {
        <section class=format!("pane {}", class.into())>
            {(!title.is_empty()).then(|| view! { <div class="pane-head"><div><h3>{title.to_string()}</h3>{(!sub.is_empty()).then(|| view! { <p>{sub.to_string()}</p> })}</div>{aside}</div> })}
            {body}
        </section>
    }
}

/// A number card: the glyph chip, the figure, its change and its trend.
#[component]
fn Kpi(label: String, value: String, note: String, chip: &'static str, color: &'static str, #[prop(optional)] change: Option<(String, f64)>, #[prop(optional)] trend: Vec<f64>) -> impl IntoView {
    view! {
        <section class="pane kpi" style=format!("--c:var(--{color})")>
            <div class="kpi-top"><i class="chip" aria-hidden="true">{chip}</i><h3>{label}</h3>{change.map(|(t, up)| view! { <b class="delta" class:up={up >= 1.0} class:down={up <= -1.0}>{t}</b> })}</div>
            <strong><CountUp text=value /></strong>
            <p>{note}</p>
            <Spark values=trend color />
        </section>
    }
}

fn points(p: f64) -> String {
    format!("{} pts", n1(p))
}

#[component]
fn Overview(report: Arc<Report>) -> impl IntoView {
    let (s, c) = (&report.summary, &report.charts);
    let weekly = |f: fn(&Week) -> f64| c.weeks.iter().filter(|w| w.games >= 3).map(f).collect::<Vec<f64>>();
    let main = s.time_classes.iter().find(|t| t.rating_end.is_some());
    let rating_trend: Vec<f64> = main.and_then(|t| c.rating.iter().find(|r| r.key == t.row.key)).map(|r| r.points.iter().map(|p| p.1 as f64).collect()).unwrap_or_default();
    let lost: f64 = report.leaks.iter().map(|l| l.points_lost).fold(0.0, f64::max);
    let serious = report.leaks.iter().filter(|l| l.severity == Severity::High).count();
    let vs = s.vs_expected_pts;
    let per_week = s.rate.games as f64 / ((s.last_day - s.first_day + 1) as f64 / 7.0).max(1.0);
    let mut openings: Vec<(Side, OpeningRow)> = c.openings_white.iter().map(|o| (Side::White, o.clone())).chain(c.openings_black.iter().map(|o| (Side::Black, o.clone()))).collect();
    openings.retain(|o| o.1.name != chess_leaks_core::openings::UNKNOWN);
    openings.sort_by_key(|o| std::cmp::Reverse(o.1.rate.games));
    let openings: Vec<Row> = openings.into_iter().take(5).map(|(side, o)| Row { key: o.eco, label: format!("{}, {}", o.name, side.title()), rate: o.rate }).collect();
    let series = c.rating.clone();
    let tab = RwSignal::new(0usize);
    let tabs = {
        let names: Vec<String> = series.iter().map(|s| s.label.clone()).collect();
        (names.len() > 1).then(|| view! { <div class="tabs-mini" role="group" aria-label="Time control">{names.into_iter().enumerate().map(|(i, n)| view! {
            <button type="button" class:on=move || tab.get() == i aria-pressed=move || (tab.get() == i).to_string() on:click=move |_| tab.set(i)>{n}</button> }).collect_view()}</div> }.into_any())
    };
    let (taken_w, taken_b) = (c.taken_white.clone(), c.taken_black.clone());
    view! {
        <Kpi label="Score".into() value=pct(s.rate.score_pct) chip="½" color="violet" trend=weekly(|w| w.score_pct)
            note=match s.rate.expected_pct { Some(e) => format!("ratings predict {}%", n1(e)), None => "of all points".into() }
            change=vs.map_or(("unrated".into(), 0.0), |v| (format!("{} pts", signed(v)), v)) />
        {match main {
            Some(t) => view! { <Kpi label=format!("{} rating", t.row.label) value=t.rating_end.unwrap_or(0).to_string() chip="↗" color="teal" trend=rating_trend
                note=format!("since {}", short(s.first_day)) change=(signed(t.rating_change as f64), t.rating_change as f64) /> }.into_any(),
            None => view! { <Kpi label="Rating".into() value="Unrated".into() chip="↗" color="teal" note="no rated games".into() /> }.into_any(),
        }}
        <Kpi label="Games".into() value=commas(s.rate.games) chip="♟" color="pink" note=format!("about {} a week", commas(per_week.round() as usize)) trend=weekly(|w| w.games as f64) />
        <Kpi label="Leaks found".into() value=report.leaks.len().to_string() chip="??" color="amber"
            note=if report.leaks.is_empty() { "nothing stood out".into() } else { format!("{serious} serious, biggest cost {}", points(lost)) } />

        {pane("w8 chart-pane", "Rating", "Where you ended each day you played", tabs.unwrap_or_else(|| ().into_any()), view! { 
            {if series.is_empty() { view! { <p class="empty">"Not enough rated games to draw this."</p> }.into_any() } else {
                view! { {move || series.get(tab.get()).cloned().map(|series| view! { <RatingChart series /> })} }.into_any() }}
         })}
        {pane("w4", "Results", "Every game in the period", ().into_any(), view! { 
            <div class="results"><Donut rate=s.rate.clone() /><ul class="legend">{legend(&s.rate)}</ul></div>
            <p class="strip-title"><span>{format!("Last {} games", c.recent.len())}</span><span>"newest on the right"</span></p>
            <Recent results=c.recent.clone() />
         })}

        {pane("w5", "Biggest leaks", "Ranked by the points each habit cost you", view! { <a class="more" href="#leaks">"See all"</a> }.into_any(), view! { 
            {if report.leaks.is_empty() { view! { <NoLeaks report=report.clone() /> }.into_any() } else { view! {
                <ul class="leak-list">{report.leaks.iter().take(5).map(|l| view! {
                    <li><i class=format!("chip {}", l.severity.class()) aria-hidden="true">{l.severity.glyph()}</i><div><strong>{l.title.clone()}</strong><span>{format!("{} {}", l.headline, l.headline_label)}</span></div><b>{points(l.points_lost)}</b></li>
                }).collect_view()}</ul> }.into_any() }}
         })}
        {pane("w4", "Score by opening", "Your five most played", ().into_any(), view! { <ScoreRows rows=openings color="teal" /> })}
        <BoardPane class="w3" white=taken_w black=taken_b />
    }
}

#[component]
fn NoLeaks(report: Arc<Report>) -> impl IntoView {
    let n = report.meta.games_analyzed;
    view! { <div class="empty"><strong>"No leaks stood out."</strong><p>{if n >= 500 {
        format!("Nothing in these {} games crossed the bar for a reliable pattern.{}", commas(n), if report.rating_adjusted { " Once opponents' ratings are allowed for, no sitting length, time of day, color or opening stands out." } else { "" })
    } else { "Nothing in these games crossed the bar for a reliable pattern. A longer period gives the tests more games to work with.".into() }}</p></div> }
}

#[component]
fn BoardPane(class: &'static str, white: Vec<u32>, black: Vec<u32>) -> impl IntoView {
    let as_black = RwSignal::new(white.iter().sum::<u32>() == 0);
    let toggle = view! { <div class="tabs-mini" role="group" aria-label="Your color">{[("White", false), ("Black", true)].map(|(n, b)| view! {
        <button type="button" class:on=move || as_black.get() == b aria-pressed=move || (as_black.get() == b).to_string() on:click=move |_| as_black.set(b)>{n}</button> }).collect_view()}</div> }.into_any();
    view! {
        {pane(format!("{class} board-pane"), "Where your pieces get taken", "", toggle, view! { 
            {move || { let b = as_black.get(); view! { <Board squares=if b { black.clone() } else { white.clone() } black=b /> } }}
         })}
    }
}

#[component]
fn Leaks(report: Arc<Report>) -> impl IntoView {
    view! {
        {report.leaks.is_empty().then(|| view! { {pane("w12", "", "", ().into_any(), view! { <NoLeaks report=report.clone() /> })} })}
        {report.leaks.iter().cloned().map(|l| view! { <LeakPane leak=l /> }).collect_view()}
        {(!report.strengths.is_empty()).then(|| view! { <h2 class="divider">"What's working"</h2> })}
        {report.strengths.iter().cloned().map(|s| view! {
            {pane("w6 strength", "", "", ().into_any(), view! { <i class="chip good" aria-hidden="true">"!"</i><div><h3>{s.title}</h3><p class="figure"><strong>{s.headline}</strong>" "{s.headline_label}</p><p>{s.detail}</p></div> })}
        }).collect_view()}
    }
}

fn day(iso: &str) -> String {
    let mut p = iso.split('-').filter_map(|x| x.parse::<i64>().ok());
    match (p.next(), p.next(), p.next()) { (Some(y), Some(m), Some(d)) => short(days_from(y, m as u32, d as u32)), _ => iso.into() }
}

#[component]
fn LeakPane(leak: Leak) -> impl IntoView {
    let l = leak;
    view! {
        <section class=format!("pane w12 leak {}", l.severity.class())>
            <div class="leak-main">
                <div class="leak-title"><i class=format!("chip big {}", l.severity.class()) aria-hidden="true">{l.severity.glyph()}</i><div><h3>{l.title}</h3><p>{l.severity.name()}{(l.points_lost > 0.0).then(|| format!(", about {} dropped", points(l.points_lost)))}</p></div></div>
                <p class="figure"><strong><CountUp text=l.headline /></strong>" "{l.headline_label}</p>
                <p class="detail">{l.detail}</p>
                <div class="advice"><h4>"What to do"</h4><p>{l.advice}</p></div>
            </div>
            <div class="leak-side">
                {l.viz.map(|viz| view! { <VizChart viz /> })}
                {(!l.evidence.is_empty()).then(|| view! {
                    <h4>"Games to review"</h4>
                    <ul class="evidence">{l.evidence.into_iter().map(|e| {
                        let word = match e.outcome { Outcome::Win => "Won", Outcome::Draw => "Drew", Outcome::Loss => "Lost" };
                        let who = format!("{word} vs {}{}", e.opponent, e.opp_rating.map(|r| format!(" ({r})")).unwrap_or_default());
                        let body = view! { <span>{who}</span><small>{format!("{}. {}", e.note, day(&e.date))}</small> };
                        let ours = e.url.starts_with("https://www.chess.com/") || e.url.starts_with("https://lichess.org/");
                        view! { <li>{if ours { view! { <a href=e.url target="_blank" rel="noopener noreferrer">{body}</a> }.into_any() } else { view! { <div>{body}</div> }.into_any() }}</li> }
                    }).collect_view()}</ul> })}
            </div>
        </section>
    }
}

#[component]
fn Openings(report: Arc<Report>) -> impl IntoView {
    let c = &report.charts;
    let sub = if report.rating_adjusted { "The last column allows for how strong your opponents were" } else { "The last column is against your score with this color" };
    let table = |rows: &Vec<OpeningRow>| if rows.is_empty() { view! { <p class="empty">"Not enough games with this color yet."</p> }.into_any() } else { view! { <OpeningTable rows=rows.clone() /> }.into_any() };
    let score = |i: usize| c.by_color.get(i).map(|r| view! { <div class="head-figure"><strong>{pct(r.rate.score_pct)}</strong><span>{format!("{} games", commas(r.rate.games))}</span></div> }.into_any()).unwrap_or_else(|| ().into_any());
    view! {
        {pane("w6", "As White", sub, score(0), view! { {table(&c.openings_white)} })}
        {pane("w6", "As Black", sub, score(1), view! { {table(&c.openings_black)} })}
        {pane("w12 foot", "", "", ().into_any(), view! { <p>{format!("Openings are grouped by family, so forty different Italian lines count as one Italian Game. {} had enough games to test. ? marks one that costs you points, ! one that earns them, after correcting for how many were tested.", report.opening_tests)}</p> })}
    }
}

#[component]
fn Habits(report: Arc<Report>) -> impl IntoView {
    let c = &report.charts;
    let clock = if report.meta.demo { "In the player's local time" } else { "In your local time" };
    view! {
        {pane("w8", "When you play", clock, heat_key("Fewer", "More").into_any(), view! { <WeekMap hours=c.hours.clone() /> })}
        {pane("w4", "After a result", "Your score in the next game of the same sitting", ().into_any(), view! { <ScoreRows rows=c.after_result.clone() color="pink" /> })}
        {pane("w4", "Long sittings", "Games under an hour apart count as one sitting", ().into_any(), view! { <ScoreRows rows=c.session_position.clone() color="violet" /> })}
        {pane("w4", "Time of day", clock, ().into_any(), view! { <ScoreRows rows=c.time_of_day.clone() color="amber" /> })}
        {pane("w4", "Opponent strength", "Against what the ratings predict", ().into_any(), view! { <ScoreRows rows=c.opponents.clone() color="teal" /> })}
        {pane("w12 foot", "", "", ().into_any(), view! { <p class="marker-note"><u></u>"marks the score your opponents' ratings predict. A bar short of its marker is where you underperform."</p> })}
    }
}

#[component]
fn GamesPage(report: Arc<Report>) -> impl IntoView {
    let c = &report.charts;
    let draws = c.terminations.draws.iter().map(|d| format!("{} by {}", commas(d.count), d.label.to_lowercase())).collect::<Vec<_>>().join(", ");
    view! {
        <BoardPane class="w5 tall" white=c.taken_white.clone() black=c.taken_black.clone() />
        {pane("w7", "How your games end", "", ().into_any(), view! { <EndingBars ends=c.terminations.clone() />{(!draws.is_empty()).then(|| view! { <p class="small">{format!("Draws: {draws}.")}</p> })} })}
        {pane("w7", "Clock", "Time trouble is under 10% of your starting time, at least 10 seconds", ().into_any(), view! { 
            {if c.clock.is_empty() { view! { <p class="empty">"No clock data in these games."</p> }.into_any() } else { view! {
                <div class="table-wrap"><table class="clock"><thead><tr><th scope="col">"Time control"</th><th scope="col" class="num">"In time trouble"</th><th scope="col" class="num">"Score in it"</th><th scope="col" class="num">"Otherwise"</th></tr></thead>
                <tbody>{c.clock.iter().map(|r| view! { <tr><th scope="row">{r.label.clone()}<small>{r.line_seconds.map(|s| format!("under {s}s"))}</small></th><td class="num">{pct(Some(r.time_trouble_pct))}</td><td class="num strong">{pct(r.score_time_trouble)}</td><td class="num strong">{pct(r.score_calm)}</td></tr> }).collect_view()}</tbody></table></div> }.into_any() }}
         })}
        {pane("w4", "By color", "", ().into_any(), view! { <ScoreRows rows=c.by_color.clone() color="violet" /> })}
        {pane("w4", "By time control", "", ().into_any(), view! { <ScoreRows rows=c.by_time_class.clone() color="teal" /> })}
        {pane("w4", "Game length", "", ().into_any(), view! { <ScoreRows rows=c.by_length.clone() color="amber" /> })}
    }
}

#[component]
fn Method(report: Arc<Report>) -> impl IntoView {
    let skipped = report.meta.skipped.iter().map(|(k, n)| format!("{} {k}", commas(*n))).collect::<Vec<_>>().join(", ");
    let texts: [(&str, String); 6] = [
        ("Where the data comes from", format!("Your browser downloads games from the public Chess.com and Lichess APIs and analyzes them right here. Variants, games from custom positions and unfinished games are left out.{}", if skipped.is_empty() { String::new() } else { format!(" In this report: {skipped}.") })),
        ("Winning positions", "Every game is replayed move by move. You count as winning once you're 3 or more points of material ahead (a piece or more) and stay there for two full moves, so trades in progress don't count.".into()),
        ("Allowing for opponents", if report.rating_adjusted { "Every game is scored against what the Elo formula predicts from both players' ratings. So a stretch of tougher opponents, like the later rounds of a tournament, isn't mistaken for a bad habit.".into() } else { "Most of these games have no ratings, so results are compared as plain scores, without allowing for how strong each opponent was.".into() }),
        ("When something counts as a leak", format!("Each habit is compared with your own games where it doesn't happen. Five habits are checked for everyone, so each has to clear the 1% significance level, which keeps false alarms to about 1 player in 20. Openings are tested together with a false-discovery-rate correction ({} here), so one unlucky line is rarely flagged.", report.opening_tests)),
        ("Points dropped", "An estimate of how many more points you'd have scored if those games had gone like the rest. Leaks can overlap (a late-night game after a loss counts in both), so the totals don't add up.".into()),
        ("What it can't see", "It doesn't use a chess engine, so it can't judge single moves. It finds patterns across hundreds of games; for one game, use your site's own review.".into()),
    ];
    texts.map(|(t, body)| view! { {pane("w4 text", t, "", ().into_any(), view! { <p>{body}</p> })} }).collect_view()
}
