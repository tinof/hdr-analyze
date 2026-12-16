//! display_sim's shared code (ROADMAP WS7): libplacebo 7.387.0's tone curves (`lp`, `curves`),
//! the histogram-domain comparison (`sim`), the analyzer's PQ histogram dump (`hist`) and the L1
//! streams and shot lists (`l1`). The `display_sim` binary (`src/main.rs`) is built on it, and so
//! is `display_preview` (`src/bin/display_preview.rs`, module `preview`).

pub mod curves;
pub mod hist;
pub mod l1;
pub mod lp;
pub mod preview;
pub mod sim;
