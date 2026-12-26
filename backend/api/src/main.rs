use std::net::SocketAddr;
use std::sync::Arc;

use mm_api::{App, Limits, MIGRATIONS, Mailer, limited};
use sqlx::postgres::PgPoolOptions;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    let address: SocketAddr = std::env::var("MM_API_ADDRESS").unwrap_or_else(|_| "127.0.0.1:8080".into()).parse()?;
    let setting = |name: &str| std::env::var(name).map_err(|_| format!("{name} is missing: see docs/setup.md"));
    let mailer = Arc::new(
        Mailer::new(&setting("MM_MAIL")?, std::env::var("MM_MAIL_FROM").ok().as_deref())
            .map_err(|error| error.to_string())?,
    );
    let database = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(std::time::Duration::from_secs(5))
        .connect(&setting("DATABASE_URL")?)
        .await?;
    MIGRATIONS.run(&database).await?;

    let listener = tokio::net::TcpListener::bind(address).await?;
    tracing::info!(address = %listener.local_addr()?, "listening");
    let limits = Limits::new(std::env::var("MM_BEHIND_PROXY").is_ok_and(|value| value == "1"));
    let router = limited(mm_api::router(App { database, mailer }), Arc::new(limits));
    axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>())
        .with_graceful_shutdown(stopped())
        .await?;
    Ok(())
}

/// Ctrl+C, or what Docker and systemd send.
async fn stopped() {
    #[cfg(unix)]
    if let Ok(mut terminate) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        tokio::select! {
            _ = terminate.recv() => {}
            _ = tokio::signal::ctrl_c() => {}
        }
        return;
    }
    let _ = tokio::signal::ctrl_c().await;
}
