//! The frame around a report: sidebar, header and the cards' entrance.

use crate::charts::is_still;
use crate::icons::icon;
use crate::pages::PageView;
use crate::state::{valid_username, App, Page, Site, View};
use chess_leaks_core::analyze::commas;
use chess_leaks_core::dates::{long, short, civil};
use chess_leaks_core::report::Report;
use leptos::html;
use leptos::prelude::*;
use wasm_bindgen::JsCast;

#[component]
pub fn Shell() -> impl IntoView {
    let app = expect_context::<App>();
    view! {
        <a class="skip" href="#main">"Skip to the report"</a>
        <div class="shell">
            <Sidebar />
            <main id="main" class="main">
                {move || match app.view.get() {
                    View::Working => view! { <Working /> }.into_any(),
                    _ => app.report.get().map(|r| view! {
                        <Header report=r.clone() />
                        {move || { let page = app.page.get(); let r = r.clone(); view! { <Bento><PageView page report=r /></Bento> } }}
                    }).into_any(),
                }}
                <Footer />
            </main>
        </div>
        <Tabs />
    }
}

#[component]
pub fn Footer() -> impl IntoView {
    view! {
        <footer>
            <p>"Built by Daniel Opeyemi in Rust. Game data comes from the public Chess.com and Lichess APIs."</p>
            <p>"Not affiliated with or endorsed by Chess.com or Lichess. "<a href="privacy.html">"Privacy"</a>" "<a href="licenses.txt">"Licenses and source"</a></p>
        </footer>
    }
}

#[component]
pub fn Brand() -> impl IntoView {
    let app = expect_context::<App>();
    view! { <button type="button" class="brand" on:click=move |_| app.home()><span class="brand-mark" aria-hidden="true">"??"</span><span>"Chess Leaks"</span></button> }
}

fn report_pages() -> impl Iterator<Item = Page> {
    Page::ALL.into_iter().filter(|p| *p != Page::Method)
}

#[component]
fn NavLink(page: Page) -> impl IntoView {
    let app = expect_context::<App>();
    let here = move || app.page.get() == page;
    let leaks = move || (page == Page::Leaks && app.view.get() == View::Report).then(|| app.report.with(|r| r.as_ref().map(|r| r.leaks.len()))).flatten().filter(|n| *n > 0);
    view! {
        <a href=format!("#{}", page.key()) class="nav" class:on=here aria-current=move || here().then_some("page")>
            {icon(page.key())}<span>{page.label()}</span>
            {move || leaks().map(|n| view! { <b class="badge"><span class="sr">"leaks found: "</span>{n}</b> })}
        </a>
    }
}

#[component]
fn Sidebar() -> impl IntoView {
    let app = expect_context::<App>();
    view! {
        <aside class="sidebar">
            <Brand />
            <QuickSearch />
            <nav aria-label="Report" inert=move || app.view.get() == View::Working>
                <p>"Report"</p>
                {report_pages().map(|page| view! { <NavLink page /> }).collect_view()}
                <p>"About"</p>
                <NavLink page=Page::Method />
                <a class="nav" href="privacy.html">{icon("privacy")}<span>"Privacy"</span></a>
            </nav>
            {move || app.report.get().filter(|_| app.view.get() == View::Report).map(|r| view! { <PlayerCard report=r /> })}
        </aside>
    }
}

#[component]
fn Tabs() -> impl IntoView {
    let app = expect_context::<App>();
    view! { <nav class="tabs" aria-label="Report pages" inert=move || app.view.get() == View::Working>{report_pages().map(|page| view! { <NavLink page /> }).collect_view()}</nav> }
}

#[component]
fn PlayerCard(report: std::sync::Arc<Report>) -> impl IntoView {
    let m = report.meta.clone();
    let initial = m.username.chars().next().unwrap_or('?').to_uppercase().to_string();
    let site = m.site_label.clone();
    view! {
        <div class="player">
            {match m.avatar { Some(src) => view! { <img src=src alt="" referrerpolicy="no-referrer" /> }.into_any(), None => view! { <span class="initial" aria-hidden="true">{initial}</span> }.into_any() }}
            <div><strong>{m.username}</strong>{match m.profile_url {
                Some(url) => view! { <a href=url target="_blank" rel="noopener noreferrer">{format!("{site} profile")}</a> }.into_any(),
                None => view! { <span>{site}</span> }.into_any(),
            }}</div>
        </div>
    }
}

/// Another player from anywhere in the report. Ctrl or Cmd K jumps here.
#[component]
fn QuickSearch() -> impl IntoView {
    let app = expect_context::<App>();
    let input = NodeRef::<html::Input>::new();
    let bad = RwSignal::new(false);
    let mac = window().navigator().user_agent().is_ok_and(|u| u.contains("Mac"));
    let keys = window_event_listener(leptos::ev::keydown, move |e| if (e.meta_key() || e.ctrl_key()) && e.key().eq_ignore_ascii_case("k") {
        e.prevent_default();
        if let Some(i) = input.get() { let _ = i.focus(); }
    });
    on_cleanup(move || keys.remove());
    let go = move |e: web_sys::SubmitEvent| {
        e.prevent_default();
        let Some(i) = input.get() else { return };
        let name = i.value().trim().trim_start_matches('@').to_string();
        if !valid_username(&name) {
            return bad.set(true);
        }
        i.set_value("");
        app.analyze(app.site.get(), name, if app.is_demo() { 6 } else { app.months.get() });
    };
    view! {
        <form class="search" on:submit=go class:bad=bad>
            <label class="sr" for="quick">"Analyze another player"</label>
            {icon("search")}
            <input id="quick" node_ref=input type="text" placeholder=move || format!("{} player", app.site.get().label()) autocomplete="off" autocapitalize="off" spellcheck="false" maxlength="41" on:input=move |_| bad.set(false) aria-invalid=move || bad.get().then_some("true") />
            <button type="button" class="site-swap" title="Switch site" on:click=move |_| app.site.update(|s| *s = if *s == Site::Chesscom { Site::Lichess } else { Site::Chesscom })>
                <span class="sr">"Switch site, now "</span>{move || if app.site.get() == Site::Chesscom { "C" } else { "L" }}</button>
            <kbd aria-hidden="true">{if mac { "\u{2318}K" } else { "Ctrl K" }}</kbd>
        </form>
    }
}

fn span_text(a: i64, b: i64) -> String {
    if civil(a).0 == civil(b).0 { format!("{} to {}", short(a), long(b)) } else { format!("{} to {}", long(a), long(b)) }
}

#[component]
fn Header(report: std::sync::Arc<Report>) -> impl IntoView {
    let app = expect_context::<App>();
    let (m, s) = (report.meta.clone(), &report.summary);
    let games = format!("{} games, {}", commas(m.games_analyzed), span_text(s.first_day, s.last_day));
    let skipped = m.skipped.iter().map(|x| x.1).sum::<usize>();
    let left_out = (skipped > 0).then(|| format!(". {} left out", commas(skipped)));
    let demo = m.demo;
    let name = m.username.clone();
    let choices: Vec<u32> = { let mut v = vec![1, 3, 6]; if !demo { v.push(12) } if !v.contains(&m.months) { v.push(m.months) } v.sort_unstable(); v };
    let months = m.months;
    let saving = RwSignal::new(false);
    let r = report.clone();
    view! {
        <header class="top">
            <div class="who">
                <h1>{move || match app.page.get() {
                    Page::Overview => view! { <span>{name.clone()}</span>{m.title.clone().map(|t| view! { <b class="title-tag">{t}</b> })} }.into_any(),
                    p => p.label().into_any(),
                }}</h1>
                <p>{demo.then_some("Demo data from a simulated player. ")}{games}{left_out}</p>
            </div>
            <div class="top-actions">
                <label class="period">{icon("calendar")}<span class="sr">"Period"</span>
                    <select on:change=move |e| app.period(event_target_value(&e).parse().unwrap_or(6))>
                        {choices.into_iter().map(|n| view! { <option value=n.to_string() selected=n == months>{if n == 1 { "This month".to_string() } else { format!("Last {n} months") }}</option> }).collect_view()}
                    </select>
                </label>
                <button type="button" class="btn quiet new" on:click=move |_| app.home()>"New player"</button>
                <button type="button" class="btn" disabled=saving on:click=move |_| { saving.set(true); let r = r.clone(); leptos::task::spawn_local(async move { crate::export::save(r).await; saving.set(false); }) }>
                    {icon("save")}<span>"Save report"</span></button>
            </div>
        </header>
        {(m.games_analyzed < 60).then(|| view! { <p class="note">{format!("Only {} games in this period. Patterns need more games to be trusted; try a longer period.", m.games_analyzed)}</p> })}
    }
}

/// The grid of cards. They arrive as one pane of glass that splits apart.
#[component]
pub fn Bento(children: Children) -> impl IntoView {
    let grid = NodeRef::<html::Div>::new();
    let still = is_still();
    Effect::new(move |_| {
        let Some(el) = grid.get() else { return };
        let tall = window().inner_height().ok().and_then(|h| h.as_f64()).unwrap_or(900.0);
        let wide = window().inner_width().ok().and_then(|h| h.as_f64()).unwrap_or(1200.0);
        if still || wide < 900.0 {
            return;
        }
        let all = el.get_bounding_client_rect();
        let bottom = all.bottom().min(tall - 24.0);
        let Ok(panes) = el.query_selector_all(".pane") else { return };
        for i in 0..panes.length() {
            let Some(p) = panes.item(i).map(|n| n.unchecked_into::<web_sys::HtmlElement>()) else { continue };
            let r = p.get_bounding_client_rect();
            if r.top() > bottom {
                continue; // below the fold: it only fades in
            }
            let inset = format!("{:.0}px {:.0}px {:.0}px {:.0}px", all.top() - r.top(), r.right() - all.right(), r.bottom() - bottom, all.left() - r.left());
            let _ = p.style().set_property("--from", &inset);
            let _ = p.style().set_property("--n", &i.to_string());
        }
        let _ = el.class_list().add_1("split");
    });
    view! { <div class="bento" node_ref=grid class:enter=!still>{children()}</div> }
}

#[component]
fn Working() -> impl IntoView {
    let app = expect_context::<App>();
    let p = app.progress;
    view! {
        <header class="top"><div class="who"><h1>{move || p.with(|p| p.title.clone())}</h1><p>{move || format!("{}, last {} months", app.site.get().label(), app.months.get())}</p></div></header>
        <div class="bento working"><section class="pane whole">
            <div class="load">
                <strong class="load-count">{move || p.with(|p| commas(p.games))}</strong>
                <span>"games replayed"</span>
                <div class="load-track" role="progressbar" aria-label="Analysis progress" aria-valuemin="0" aria-valuemax="100" aria-valuenow=move || p.with(|p| format!("{:.0}", 100.0 * p.done))><i style=move || p.with(|p| format!("transform:scaleX({:.3})", p.done.max(0.02)))></i></div>
                <p aria-live="polite">{move || p.with(|p| p.line.clone())}</p>
                <button type="button" class="btn quiet" on:click=move |_| app.home()>"Cancel"</button>
            </div>
        </section></div>
    }
}
