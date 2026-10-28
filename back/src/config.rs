use std::env;

pub struct Config {
    pub database_url: String,
    pub port: u16,
    pub allowed_origins: Vec<String>,
    /// Story 4.1 — HMAC-SHA256 key for token hashing (32 random bytes,
    /// base64-encoded). When the var is absent the auth module
    /// generates a per-process key + logs a warning (dev-mode
    /// convenience); production deployments must set this.
    pub token_hmac_key: Option<String>,
    /// Story 4.4 — origin used to build guest share-link URLs
    /// (`{frontend_origin}/share/{token}`). Defaults to the first
    /// `ALLOWED_ORIGINS` entry when unset.
    pub frontend_origin: Option<String>,
    /// access/sign-in-without-password — the WebAuthn relying party.
    /// `DEVOTION_WEBAUTHN_ORIGINS`: comma-separated origins the app is
    /// opened from (default: the frontend origin). `DEVOTION_WEBAUTHN_RP_ID`:
    /// the domain passkeys are bound to (default: the first origin's
    /// host). See `docs/passkeys.md`.
    pub webauthn_origins: Vec<String>,
    pub webauthn_rp_id: Option<String>,
    /// intelligence/open-to-external-agents — `Host` values `/api/mcp`
    /// accepts (`DEVOTION_MCP_ALLOWED_HOSTS`, comma-separated, `host` or
    /// `host:port`). Empty: see `resolve_mcp_allowed_hosts`.
    pub mcp_allowed_hosts: Vec<String>,
}

impl Config {
    pub fn from_env() -> Result<Self, Box<dyn std::error::Error>> {
        let database_url = env::var("DATABASE_URL")?;
        let port_str = env::var("PORT").unwrap_or_else(|_| "3333".to_string());
        let port: u16 = port_str
            .parse()
            .map_err(|_| format!("Invalid PORT value: '{port_str}' — must be a valid u16"))?;
        // The installed app's pages: `tauri://localhost` (macOS, iOS,
        // Linux) and `http://tauri.localhost` (Windows, Android). CORS
        // never allows credentials: the app sends its bearer token and
        // its refresh token in the body, no cookie.
        let allowed_origins = env::var("ALLOWED_ORIGINS")
            .unwrap_or_else(|_| {
                "http://localhost:3334,http://127.0.0.1:3334,tauri://localhost,http://tauri.localhost"
                    .to_string()
            })
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let token_hmac_key = env::var("DEVOTION_TOKEN_HMAC_KEY").ok();
        let frontend_origin = env::var("DEVOTION_FRONTEND_ORIGIN").ok();
        let webauthn_origins = env::var("DEVOTION_WEBAUTHN_ORIGINS")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let webauthn_rp_id = env::var("DEVOTION_WEBAUTHN_RP_ID")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let mcp_allowed_hosts = env::var("DEVOTION_MCP_ALLOWED_HOSTS")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        Ok(Self {
            database_url,
            port,
            allowed_origins,
            token_hmac_key,
            frontend_origin,
            webauthn_origins,
            webauthn_rp_id,
            mcp_allowed_hosts,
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

    /// access/sign-in-without-password — the origins passkeys are used
    /// from: `DEVOTION_WEBAUTHN_ORIGINS`, else the frontend origin.
    pub fn resolve_webauthn_origins(&self) -> Vec<String> {
        if self.webauthn_origins.is_empty() {
            vec![self.resolve_frontend_origin()]
        } else {
            self.webauthn_origins.clone()
        }
    }

    /// intelligence/open-to-external-agents — the hosts `/api/mcp`
    /// answers on (the Streamable HTTP transport's DNS-rebinding guard).
    /// `DEVOTION_MCP_ALLOWED_HOSTS` when set; otherwise loopback plus the
    /// hosts of the frontend origin and `ALLOWED_ORIGINS`, which the API
    /// is served behind.
    pub fn resolve_mcp_allowed_hosts(&self) -> Vec<String> {
        if !self.mcp_allowed_hosts.is_empty() {
            return self.mcp_allowed_hosts.clone();
        }
        let mut hosts: Vec<String> = vec!["localhost".into(), "127.0.0.1".into(), "::1".into()];
        let origins = self
            .frontend_origin
            .iter()
            .chain(self.allowed_origins.iter());
        for origin in origins {
            if let Ok(url) = url::Url::parse(origin)
                && let Some(host) = url.host_str()
                && !hosts.iter().any(|h| h == host)
            {
                hosts.push(host.to_string());
            }
        }
        hosts
    }
}
