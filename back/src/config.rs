use std::env;

pub struct Config {
    pub database_url: String,
    pub port: u16,
    pub allowed_origins: Vec<String>,
    /// Story 4.1 — bootstrap-from-env user (created on first boot
    /// when the `users` table is empty). Absent in dev/test until the
    /// admin sets them up; logged as a warning on a fresh DB.
    pub bootstrap_user_email: Option<String>,
    pub bootstrap_user_password: Option<String>,
    /// Story 4.1 — HMAC-SHA256 key for token hashing (32 random bytes,
    /// base64-encoded). When the var is absent the auth module
    /// generates a per-process key + logs a warning (dev-mode
    /// convenience); production deployments must set this.
    pub token_hmac_key: Option<String>,
    /// Story 4.4 — origin used to build guest share-link URLs
    /// (`{frontend_origin}/share/{token}`). Defaults to the first
    /// `ALLOWED_ORIGINS` entry when unset.
    pub frontend_origin: Option<String>,
}

impl Config {
    pub fn from_env() -> Result<Self, Box<dyn std::error::Error>> {
        let database_url = env::var("DATABASE_URL")?;
        let port_str = env::var("PORT").unwrap_or_else(|_| "3333".to_string());
        let port: u16 = port_str
            .parse()
            .map_err(|_| format!("Invalid PORT value: '{port_str}' — must be a valid u16"))?;
        let allowed_origins = env::var("ALLOWED_ORIGINS")
            .unwrap_or_else(|_| {
                "http://localhost:3334,http://127.0.0.1:3334,tauri://localhost".to_string()
            })
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let bootstrap_user_email = env::var("DEVOTION_BOOTSTRAP_USER_EMAIL").ok();
        let bootstrap_user_password = env::var("DEVOTION_BOOTSTRAP_USER_PASSWORD").ok();
        let token_hmac_key = env::var("DEVOTION_TOKEN_HMAC_KEY").ok();
        let frontend_origin = env::var("DEVOTION_FRONTEND_ORIGIN").ok();
        Ok(Self {
            database_url,
            port,
            allowed_origins,
            bootstrap_user_email,
            bootstrap_user_password,
            token_hmac_key,
            frontend_origin,
        })
    }

    /// Story 4.4 — resolve the origin for guest share-link URLs.
    /// Falls back to the first allowed origin, then to a sensible
    /// localhost default (dev convenience).
    pub fn resolve_frontend_origin(&self) -> String {
        self.frontend_origin
            .clone()
            .or_else(|| self.allowed_origins.first().cloned())
            .unwrap_or_else(|| "http://localhost:3334".to_string())
    }
}
