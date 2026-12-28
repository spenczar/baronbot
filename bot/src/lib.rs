//! Players for 1894 and the fair test that measures one against another.
//! docs/02-fair-test.md is the specification.

pub mod auction;
pub mod columns;
pub mod eval;
pub mod fair;
pub mod features;
pub mod net;
pub mod plans;
pub mod player;
pub mod rng;
pub mod search;
pub mod starts;
pub mod table;

/// The folder that holds `weights/` and `models/`: `BARONBOT_BOT` if set, so that a program
/// built here can run on another machine with those folders copied beside it, and otherwise
/// the `bot/` folder it was built from.
pub fn home() -> std::path::PathBuf {
    match std::env::var_os("BARONBOT_BOT") {
        Some(dir) => dir.into(),
        None => env!("CARGO_MANIFEST_DIR").into(),
    }
}
