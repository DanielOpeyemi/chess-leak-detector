//! Chess Leak Detector, the analysis: raw Chess.com or Lichess games in,
//! finished report out. No network and no browser in here, so the same code
//! runs in WebAssembly on the site and natively in the tests.

pub mod analyze;
pub mod dates;
pub mod demo;
pub mod model;
pub mod openings;
pub mod parse;
pub mod report;
pub mod stats;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
