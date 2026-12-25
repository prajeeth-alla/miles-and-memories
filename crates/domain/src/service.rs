use serde::{Deserialize, Serialize};

/// What the backend says about itself at `GET /v1/status`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceStatus {
    pub service: String,
    pub version: String,
    /// Milliseconds since the Unix epoch, by the server's clock.
    pub server_time_ms: u64,
}
