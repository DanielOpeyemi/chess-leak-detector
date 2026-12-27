//! The front page: enter a username, with a real demo report behind it.

use crate::charts::Still;
use crate::icons::icon;
use crate::pages::PageView;
use crate::shell::Footer;
use crate::state::{valid_username, App, Page, Site};
use chess_leaks_core::{analyze, demo};
use leptos::context::Provider;
use leptos::html;
use leptos::prelude::*;
use std::sync::Arc;

#[component]
pub fn Landing() -> impl IntoView {
    let app = expect_context::<App>();
    let input = NodeRef::<html::Input>::new();
    let wrong = RwSignal::new(None::<&'static str>);
    let go = move |e: web_sys::SubmitEvent| {
        e.prevent_default();
        let Some(i) = input.get() else { return };
        let name = i.value().trim().trim_start_matches('@').to_string();
        if !valid_username(&name) {
            app.error.set(None);
            wrong.set(Some(if name.is_empty() { "Enter the username you play under." } else { "Usernames use letters, numbers, - and _ only." }));
            let _ = i.focus();
            return;
        }
        app.analyze(app.site.get(), name, app.months.get());
    };
    let message = move || wrong.get().map(String::from).or_else(|| app.error.get());
    let pick = move |s: Site| view! {
        <label class:on=move || app.site.get() == s><input type="radio" name="site" prop:checked=move || app.site.get() == s on:change=move |_| app.site.set(s) /><span>{s.label()}</span></label>
    };
    view! {
        <main id="main" class="landing">
            <section class="hero">
                <div class="hero-copy">
                    <p class="wordmark"><span class="brand-mark" aria-hidden="true">"??"</span>"Chess Leak Detector"</p>
                    <h1>"Where your rating leaks."</h1>
                    <p class="lede">"Reads every game you've played on Chess.com or Lichess and finds the habits that keep costing you points: clock trouble, thrown wins, a weak opening, tilt."</p>
                    <form class="pane start" on:submit=go novalidate>
                        <fieldset class="toggle"><legend class="sr">"Where you play"</legend>{pick(Site::Chesscom)}{pick(Site::Lichess)}</fieldset>
                        <div class="fields">
                            <label class="field"><span>"Username"</span>
                                <input node_ref=input type="text" name="username" autocomplete="off" autocapitalize="off" spellcheck="false" maxlength="41" prop:value=app.username.get_untracked()
                                    aria-invalid=move || wrong.get().map(|_| "true") aria-describedby="form-error" on:input=move |_| wrong.set(None) /></label>
                            <label class="field period-field"><span>"Period"</span>
                                <select on:change=move |e| app.months.set(event_target_value(&e).parse().unwrap_or(6))>
                                    {[3u32, 6, 12].map(|n| view! { <option value=n.to_string() selected=move || app.months.get() == n>{format!("Last {n} months")}</option> }).collect_view()}
                                </select></label>
                        </div>
                        <p id="form-error" class="error" role="alert">{message}</p>
                        <div class="actions"><button type="submit" class="btn big">"Analyze games"</button><button type="button" class="btn quiet big" on:click=move |_| app.demo()>"See a demo report"</button></div>
                    </form>
                </div>
                <Preview />
            </section>
            <ol class="steps">
                <li>{icon("save")}<div><strong>"Downloads your games"</strong><p>"Straight from the public Chess.com or Lichess API into your browser. No login, and nothing passes through a server."</p></div></li>
                <li>{icon("games")}<div><strong>"Replays every move"</strong><p>"Tracks material and the clock through each game, so it knows when you were winning and when you were short on time."</p></div></li>
                <li>{icon("method")}<div><strong>"Tests each pattern"</strong><p>"Flags a habit only when it holds up statistically and stronger opponents don't explain it."</p></div></li>
            </ol>
            <Footer />
        </main>
    }
}

/// The demo player's actual report, standing in the hero.
#[component]
fn Preview() -> impl IntoView {
    let app = expect_context::<App>();
    let report = analyze::build(&demo::generate(demo::SEED, 182, true), demo::meta(), &demo::local).map(Arc::new);
    view! {
        <div class="stage">
            <div class="stage-glass" inert=true aria-hidden="true"><div class="bento"><Provider value=Still>{report.map(|report| view! { <PageView page=Page::Overview report /> })}</Provider></div></div>
            <button type="button" class="stage-open" on:click=move |_| app.demo()><span class="sr">"Open the demo report"</span></button>
        </div>
    }
}
