//! The HTTP routes, apart from the process that serves them, so tests call
//! them without a socket.

mod auth;
mod limit;
mod mail;

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::DefaultBodyLimit;
use axum::routing::get;
use axum::{Json, Router};
use mm_domain::ServiceStatus;
use sqlx::PgPool;

pub use limit::{Limits, limited};
pub use mail::Mailer;

/// What the handlers share.
#[derive(Clone)]
pub struct App {
    pub database: PgPool,
    pub mailer: Arc<Mailer>,
}

pub static MIGRATIONS: sqlx::migrate::Migrator = sqlx::migrate!();

pub fn router(app: App) -> Router {
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/v1/status", get(status))
        .merge(auth::routes())
        .layer(DefaultBodyLimit::max(16 * 1024))
        .with_state(app)
}

async fn status() -> Json<ServiceStatus> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    Json(ServiceStatus {
        service: env!("CARGO_PKG_NAME").to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        server_time_ms: u64::try_from(now.as_millis()).unwrap_or(u64::MAX),
    })
}
