mod auth;
mod config;
mod domain;
mod error;
mod integrations;
mod models;
mod routes;
mod services;
mod state;
mod util;

use std::{sync::Arc, time::Duration};

use sqlx::{postgres::PgPoolOptions, PgPool};
use tracing_subscriber::EnvFilter;

use crate::{config::Config, integrations::sms::Sms, state::AppState};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn")))
        .init();

    let cfg = Config::from_env()?;
    let db = PgPoolOptions::new()
        .max_connections(cfg.db_max_connections)
        .acquire_timeout(Duration::from_secs(10))
        .connect(&cfg.database_url)
        .await?;
    sqlx::migrate!("./migrations").run(&db).await?;
    ensure_admins(&db, &cfg.admin_phones).await?;

    let sms = Sms::from_provider(&cfg.sms_provider)?;
    if cfg.dev_login {
        tracing::warn!("DEV_LOGIN is ON: anyone can log in as a demo admin/worker/customer. Never use this in production.");
    }
    if cfg.anthropic_api_key.is_empty() {
        tracing::warn!("ANTHROPIC_API_KEY is not set: the AI agent is off and every chat goes to the team.");
    } else {
        tracing::info!(model = %cfg.ai_model, effort = %cfg.ai_effort, "AI agent ready");
    }
    let bind = cfg.bind_addr.clone();
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(180))
        .build()?;
    let state = AppState {
        db: db.clone(),
        cfg: Arc::new(cfg),
        sms,
        http,
        agent_busy: Default::default(),
    };

    tokio::spawn(cleanup_loop(db));
    tokio::spawn(services::inbox::background_loop(state.clone()));
    tokio::spawn(services::vacancy::daily_loop(state.clone()));

    let listener = tokio::net::TcpListener::bind(&bind).await?;
    tracing::info!("Janata Service Point API listening on {bind}");
    axum::serve(listener, routes::router(state))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

/// Phones in ADMIN_PHONES always exist as active admins (bootstraps the first admin login).
async fn ensure_admins(db: &PgPool, phones: &[String]) -> anyhow::Result<()> {
    for phone in phones {
        sqlx::query(
            "INSERT INTO users (phone, name, role) VALUES ($1, 'Admin', 'admin') \
             ON CONFLICT (phone) DO UPDATE SET role = 'admin', status = 'active'",
        )
        .bind(phone)
        .execute(db)
        .await?;
    }
    if !phones.is_empty() {
        tracing::info!(count = phones.len(), "admin accounts ensured");
    }
    Ok(())
}

/// Data retention (DB doc §5). Runs hourly.
async fn cleanup_loop(db: PgPool) {
    let mut tick = tokio::time::interval(Duration::from_secs(3600));
    loop {
        tick.tick().await;
        let jobs = [
            "DELETE FROM otp_codes WHERE created_at < now() - interval '24 hours'",
            "DELETE FROM refresh_tokens WHERE expires_at < now() - interval '1 day'",
            "DELETE FROM location_pings p USING bookings b WHERE p.booking_id = b.id \
             AND b.status IN ('completed','cancelled') \
             AND COALESCE(b.completed_at, b.cancelled_at) < now() - interval '30 days'",
            "DELETE FROM notifications WHERE created_at < now() - interval '180 days'",
        ];
        for sql in jobs {
            if let Err(e) = sqlx::query(sql).execute(&db).await {
                tracing::warn!(error = %e, "cleanup failed");
            }
        }
    }
}
