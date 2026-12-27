//! "Save report": the whole report as one HTML file that works offline.

use crate::charts::Still;
use crate::fetch::breathe;
use crate::pages::PageView;
use crate::state::{App, Page};
use chess_leaks_core::dates::{day_of, iso};
use chess_leaks_core::report::Report;
use leptos::mount::mount_to;
use leptos::prelude::*;
use std::sync::Arc;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

async fn bytes(url: &str) -> Option<Vec<u8>> {
    let resp: web_sys::Response = JsFuture::from(window().fetch_with_str(url)).await.ok()?.unchecked_into();
    let buf = JsFuture::from(resp.array_buffer().ok()?).await.ok()?;
    Some(js_sys::Uint8Array::new(&buf).to_vec())
}

fn base64(data: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    data.chunks(3).flat_map(|c| {
        let n = u32::from(c[0]) << 16 | u32::from(*c.get(1).unwrap_or(&0)) << 8 | u32::from(*c.get(2).unwrap_or(&0));
        (0..4).map(move |i| if i <= c.len() { ABC[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' })
    }).collect()
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[component]
fn Everything(report: Arc<Report>, app: App) -> impl IntoView {
    provide_context(app);
    provide_context(Still);
    Page::ALL.map(|page| view! {
        <section class="saved-page" id=page.key()><h2>{page.label()}</h2><div class="bento"><PageView page report=report.clone() /></div></section>
    }).collect_view()
}

pub async fn save(report: Arc<Report>) {
    let app = App::new();
    let Ok(holder) = document().create_element("div") else { return };
    let holder: web_sys::HtmlElement = holder.unchecked_into();
    let _ = holder.style().set_property("display", "none");
    let _ = document().body().map(|b| b.append_child(&holder));
    let r = report.clone();
    let mounted = mount_to(holder.clone(), move || view! { <Everything report=r app /> });
    breathe(30).await;
    let body = holder.inner_html();
    drop(mounted);
    holder.remove();

    let css = bytes("styles.css").await.and_then(|b| String::from_utf8(b).ok()).unwrap_or_default();
    let font = bytes("fonts/geist.woff2").await.map(|b| format!("data:font/woff2;base64,{}", base64(&b)));
    let css = font.map_or(css.clone(), |f| css.replace("fonts/geist.woff2", &f));
    let defs = document().query_selector(".defs").ok().flatten().map(|d| d.outer_html()).unwrap_or_default();
    let (m, s) = (&report.meta, &report.summary);
    let name = escape(&m.username);
    let today = iso(day_of(js_sys::Date::now() as i64));
    let html = format!("<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>{name}: chess leak report</title><style>{css}</style></head>\
        <body class=\"saved\">{defs}<div class=\"aurora\" data-at=\"overview\"><i class=\"violet\"></i><i class=\"teal\"></i><i class=\"magenta\"></i></div>\
        <main class=\"main\"><header class=\"top\"><div class=\"who\"><h1>{name}</h1><p>{}, {} games, {} to {}. Saved {today}.</p></div></header>{body}\
        <footer><p>Made with Chess Leak Detector by Daniel Opeyemi. Not affiliated with or endorsed by Chess.com or Lichess.</p></footer></main></body></html>",
        escape(&m.site_label), m.games_analyzed, iso(s.first_day), iso(s.last_day));
    let kind = web_sys::BlobPropertyBag::new();
    kind.set_type("text/html");
    let Ok(blob) = web_sys::Blob::new_with_str_sequence_and_options(&js_sys::Array::of1(&JsValue::from_str(&html)), &kind) else { return };
    let Ok(url) = web_sys::Url::create_object_url_with_blob(&blob) else { return };
    if let Ok(a) = document().create_element("a") {
        let a: web_sys::HtmlAnchorElement = a.unchecked_into();
        a.set_href(&url);
        a.set_download(&format!("chess-leaks-{}-{today}.html", m.username));
        a.click();
    }
    breathe(1500).await;
    let _ = web_sys::Url::revoke_object_url(&url);
}
