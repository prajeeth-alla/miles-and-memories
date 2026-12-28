//! The Miles & Memories app: it connects the UI to the map, the local database
//! and the API. The rules live in the crates that it calls.

#![allow(clippy::unwrap_used, clippy::expect_used, reason = "slint's generated code")]

mod account;
mod app;
mod backup;
mod explore;
mod guidance;
mod journal;
mod keepsakes;
mod location;
mod looks;
mod markers;
mod places;
mod plan;
mod stats;
mod trips;
mod vault;
mod wallet;

#[cfg(target_os = "android")]
mod android;

slint::include_modules!();

/// Runs the app where the system gives it no entry point of its own.
#[cfg(not(target_os = "android"))]
pub fn run_standalone() -> Result<(), Box<dyn std::error::Error>> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).ok_or("there is no home directory")?;
    // iOS backs Application Support up and leaves it alone when space is short.
    let data = if cfg!(target_vendor = "apple") {
        home.join("Library/Application Support/MilesAndMemories")
    } else {
        home.join(".local/share/miles-and-memories")
    };
    app::run(&data, std::time::Instant::now())
}
