//! Chess Leak Detector, the website. Everything here is Rust compiled to
//! WebAssembly: the interface (Leptos), the downloads and the analysis.

mod charts;
mod export;
mod fetch;
mod icons;
mod landing;
mod pages;
mod shell;
mod state;

use leptos::prelude::*;
use state::{valid_username, App, Page, Site, View};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    if let Some(boot) = document().get_element_by_id("boot") {
        boot.remove();
    }
    mount_to_body(Root);
}

#[component]
fn Root() -> impl IntoView {
    let app = App::new();
    provide_context(app);
    let turn = move || if let Some(p) = window().location().hash().ok().and_then(|h| Page::from_hash(&h)) { app.page.set(p) };
    window_event_listener(leptos::ev::hashchange, move |_| {
        turn();
        window().scroll_to_with_x_and_y(0.0, 0.0);
    });
    open_link(app);
    view! {
        <Defs />
        <div class="aurora" aria-hidden="true" data-at=move || match app.view.get() { View::Landing => "landing", View::Working => "overview", View::Report => app.page.get().key() }>
            <i class="violet"></i><i class="teal"></i><i class="magenta"></i>
        </div>
        {move || if app.view.get() == View::Landing { view! { <landing::Landing /> }.into_any() } else { view! { <shell::Shell /> }.into_any() }}
        <charts::Tooltip />
    }
}

/// Opens the report a link points at: ?demo=1 or ?site=lichess&user=name&months=6
fn open_link(app: App) {
    let Some(q) = window().location().search().ok().and_then(|s| web_sys::UrlSearchParams::new_with_str(&s).ok()) else { return };
    if q.get("demo").is_some() {
        return app.demo();
    }
    if let Some(user) = q.get("user").filter(|u| valid_username(u)) {
        let site = if q.get("site").as_deref() == Some("lichess") { Site::Lichess } else { Site::Chesscom };
        app.analyze(site, user, q.get("months").and_then(|m| m.parse().ok()).unwrap_or(6).clamp(1, 24));
    }
}

/// Gradients the charts share.
#[component]
fn Defs() -> impl IntoView {
    view! {
        <svg class="defs" width="0" height="0" aria-hidden="true"><defs>
            {["violet", "teal", "pink", "amber", "green"].map(|c| view! {
                <linearGradient id=format!("fade-{c}") x1="0" y1="0" x2="0" y2="1">
                    <stop offset="0" style=format!("stop-color:var(--{c});stop-opacity:.38") /><stop offset="1" style=format!("stop-color:var(--{c});stop-opacity:0") />
                </linearGradient>
            }).collect_view()}
        </defs></svg>
    }
}
