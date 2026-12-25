//! The HTTP routes, apart from the process that serves them, so tests call
//! them without a socket.

use std::time::{SystemTime, UNIX_EPOCH};

use axum::routing::get;
use axum::{Json, Router};
use mm_domain::ServiceStatus;

pub fn router() -> Router {
    Router::new().route("/healthz", get(|| async { "ok" })).route("/v1/status", get(status))
}

async fn status() -> Json<ServiceStatus> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    Json(ServiceStatus {
        service: env!("CARGO_PKG_NAME").to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        server_time_ms: u64::try_from(now.as_millis()).unwrap_or(u64::MAX),
    })
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    use super::*;

    #[tokio::test]
    async fn status_names_the_service() {
        let request = Request::get("/v1/status").body(Body::empty()).unwrap();
        let response = router().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let status: ServiceStatus = serde_json::from_slice(&body).unwrap();
        assert_eq!(status.service, "mm-api");
        assert!(status.server_time_ms > 1_700_000_000_000);
    }

    #[tokio::test]
    async fn unknown_paths_are_not_found() {
        let request = Request::get("/v1/trips/1").body(Body::empty()).unwrap();
        assert_eq!(router().oneshot(request).await.unwrap().status(), StatusCode::NOT_FOUND);
    }
}
