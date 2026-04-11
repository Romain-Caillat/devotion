use std::env;

pub struct Config {
    pub database_url: String,
    pub port: u16,
}

impl Config {
    pub fn from_env() -> Result<Self, env::VarError> {
        let database_url = env::var("DATABASE_URL")?;
        let port = env::var("PORT")
            .unwrap_or_else(|_| "3333".to_string())
            .parse()
            .unwrap_or(3333);
        Ok(Self { database_url, port })
    }
}
