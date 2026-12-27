//! Line icons, drawn for this app on a 24-pixel grid.
use leptos::prelude::*;

pub fn icon(name: &str) -> impl IntoView {
    let d = match name {
        "overview" => "M4 11.5 12 5l8 6.5V19a1 1 0 0 1-1 1h-4.5v-5h-5v5H5a1 1 0 0 1-1-1z",
        "leaks" => "M12 3.5s6 6.6 6 11a6 6 0 0 1-12 0c0-4.400 6-11 6-11zM9.200 14.800a2.800 2.800 0 0 0 2.800 2.700",
        "openings" => "M12 6.500C10.200 5 7.500 4.500 4 4.500v13c3.500 0 6.200.5 8 2 1.800-1.500 4.500-2 8-2v-13c-3.500 0-6.200.5-8 2zM12 6.500v13",
        "habits" => "M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16zM12 7.500V12l3 2",
        "games" => "M4.500 4.500h15v15h-15zM12 4.500v15M4.500 12h15M4.500 4.500 4.500 4.500M14 6.500h3.500v3.500M6.500 14v3.500H10",
        "method" => "M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16zM12 11v5M12 8v.2",
        "privacy" => "M12 3.500 5 6v5.500c0 4.300 3 7.300 7 9 4-1.700 7-4.700 7-9V6zM9.200 12l2 2 3.800-4",
        "search" => "M11 5a6 6 0 1 0 0 12 6 6 0 0 0 0-12zM15.500 15.500 20 20",
        "calendar" => "M5 6.500h14v13H5zM5 10.500h14M8.500 4v4M15.500 4v4",
        "save" => "M12 4v10.500M7.500 10.500 12 15l4.500-4.500M5 19.500h14",
        "close" => "M6 6l12 12M18 6 6 18",
        _ => "",
    };
    view! { <svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><path d=d /></svg> }
}
