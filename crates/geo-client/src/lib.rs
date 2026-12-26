//! Finds places by name and routes between them. Calls block, so run them off
//! the UI thread.
//!
//! Photon answers searches and OSRM routes. Both speak for OpenStreetMap, and
//! both can be hosted by ourselves: the public servers are for few people only
//! (docs/adr/0008-search-and-routes.md).

mod route;
mod search;

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

pub use route::{Route, TravelMode};
pub use search::{FoundPlace, Kind, Query};

/// The public servers allow one request a second.
const PAUSE: Duration = Duration::from_millis(1100);

#[derive(Debug, thiserror::Error)]
pub enum GeoClientError {
    #[error("the service can't be reached: {0}")]
    Unreachable(String),
    /// Too many requests. Later it works again.
    #[error("the service asks for a pause")]
    Busy,
    #[error("there is no route")]
    NoRoute,
    #[error("the service answered with status {0}")]
    Status(u16),
    #[error("the service's answer can't be read: {0}")]
    Malformed(String),
}

impl From<ureq::Error> for GeoClientError {
    fn from(error: ureq::Error) -> Self {
        match error {
            ureq::Error::StatusCode(429 | 503) => Self::Busy,
            ureq::Error::StatusCode(code) => Self::Status(code),
            ureq::Error::Json(error) => Self::Malformed(error.to_string()),
            other => Self::Unreachable(other.to_string()),
        }
    }
}

pub struct GeoClient {
    agent: ureq::Agent,
    search_url: String,
    route_url: String,
    last: Mutex<Option<Instant>>,
}

impl GeoClient {
    /// `user_agent` names the app, as both services ask.
    #[must_use]
    pub fn new(search_url: &str, route_url: &str, user_agent: &str) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(15)))
            .user_agent(user_agent)
            .build()
            .new_agent();
        let trimmed = |url: &str| url.trim_end_matches('/').to_owned();
        Self { agent, search_url: trimmed(search_url), route_url: trimmed(route_url), last: Mutex::new(None) }
    }

    /// Lets one request through at a time, and not sooner than allowed.
    fn wait_for_turn(&self) {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(last) = *last {
            std::thread::sleep(PAUSE.saturating_sub(last.elapsed()));
        }
        *last = Some(Instant::now());
    }
}
