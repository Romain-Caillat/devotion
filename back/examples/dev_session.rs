//! Development helper: open a session for an account without a passkey,
//! so a browser can be driven in automated checks.
//!
//!     cargo run --example dev_session -- <email>
//!
//! Prints a refresh token; set it as the `refresh_token` cookie on
//! `/api/auth` and the app signs in on its next refresh. It needs the
//! database URL and the token key, i.e. the same access as
//! `devotion-server recover`. Examples are never part of a release
//! build or the Docker image.

use devotion_back::config::Config;
use devotion_back::services::auth;
use sqlx::postgres::PgPoolOptions;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let email = std::env::args()
        .nth(1)
        .ok_or("usage: dev_session <email>")?;
    let config = Config::from_env()?;
    let key = auth::configured_hmac_key(&config)?;
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&config.database_url)
        .await?;
    let user_id: uuid::Uuid = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind(&email)
        .fetch_one(&pool)
        .await?;
    let out = auth::open_session(&pool, &key, user_id, None)
        .await
        .map_err(|e| format!("{e:?}"))?;
    println!("{}", out.refresh_token);
    Ok(())
}
