//! The app's typed client for the Miles & Memories API. Calls block, so run
//! them off the UI thread.

use std::time::Duration;

use mm_domain::ServiceStatus;

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    /// Nothing answered: the app stays on local data and tries again later.
    #[error("the server can't be reached: {0}")]
    Unreachable(String),
    #[error("the server answered with status {0}")]
    Status(u16),
    #[error("the server's answer can't be read: {0}")]
    Malformed(String),
}

impl From<ureq::Error> for ApiError {
    fn from(error: ureq::Error) -> Self {
        match error {
            ureq::Error::StatusCode(code) => Self::Status(code),
            ureq::Error::Json(error) => Self::Malformed(error.to_string()),
            other => Self::Unreachable(other.to_string()),
        }
    }
}

#[derive(Clone)]
pub struct ApiClient {
    agent: ureq::Agent,
    base_url: String,
}

impl ApiClient {
    #[must_use]
    pub fn new(base_url: &str) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(10)))
            .user_agent(concat!("MilesAndMemories/", env!("CARGO_PKG_VERSION")))
            .build()
            .new_agent();
        Self { agent, base_url: base_url.trim_end_matches('/').to_owned() }
    }

    pub fn status(&self) -> Result<ServiceStatus, ApiError> {
        Ok(self.agent.get(format!("{}/v1/status", self.base_url)).call()?.body_mut().read_json()?)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    /// Answers one request with `response`, on a port of its own.
    fn serve(response: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 2048]);
            stream.write_all(response.as_bytes()).unwrap();
        });
        format!("http://{address}/")
    }

    #[test]
    fn reads_the_status() {
        let url = serve(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nconnection: close\r\n\r\n\
             {\"service\":\"mm-api\",\"version\":\"0.1.0\",\"server_time_ms\":1234}",
        );
        let status = ApiClient::new(&url).status().unwrap();
        assert_eq!((status.service.as_str(), status.server_time_ms), ("mm-api", 1234));
    }

    #[test]
    fn tells_failures_apart() {
        let url = serve("HTTP/1.1 503 Service Unavailable\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
        assert!(matches!(ApiClient::new(&url).status(), Err(ApiError::Status(503))));
        let url = serve("HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\n[]");
        assert!(matches!(ApiClient::new(&url).status(), Err(ApiError::Malformed(_))));
        let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        assert!(matches!(ApiClient::new(&format!("http://{closed}")).status(), Err(ApiError::Unreachable(_))));
    }
}
