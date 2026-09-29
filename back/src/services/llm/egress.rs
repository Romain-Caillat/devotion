//! Where a model sends what it is given. `local` when the provider's
//! address stays on the machine, the home network or the NetBird mesh;
//! otherwise the provider's display name ("OpenRouter"), which screens
//! show as "sends excerpts to: OpenRouter". The owner may override the
//! label per model; the override is stored apart so a new address
//! re-derives the label of every model that was not overridden.
//!
//! Derived from the literal host only, never through DNS: a name that
//! resolves to a LAN address but is not recognisably local reads as
//! remote (the owner can override it).

use std::net::IpAddr;

use crate::services::outbound_http::is_public_ip;

pub const LOCAL: &str = "local";

/// Host suffixes that only resolve inside a home network or a mesh.
const LOCAL_SUFFIXES: [&str; 7] = [
    ".localhost",
    ".local",
    ".lan",
    ".internal",
    ".home.arpa",
    ".netbird.cloud",
    ".netbird.selfhosted",
];

/// True when `base_url` points at this machine, the home network or
/// the NetBird mesh (100.64.0.0/10).
pub fn is_local(base_url: &str) -> bool {
    let Ok(url) = url::Url::parse(base_url) else {
        return false;
    };
    let Some(host) = url.host() else { return false };
    match host {
        url::Host::Ipv4(ip) => !is_public_ip(&IpAddr::V4(ip)),
        url::Host::Ipv6(ip) => !is_public_ip(&IpAddr::V6(ip)),
        url::Host::Domain(name) => {
            let name = name.trim_end_matches('.').to_ascii_lowercase();
            name == "localhost"
                || !name.contains('.')
                || LOCAL_SUFFIXES.iter().any(|s| name.ends_with(s))
        }
    }
}

/// The label a model gets when the owner did not choose one.
pub fn derive(base_url: &str, provider_name: &str) -> String {
    if is_local(base_url) {
        LOCAL.to_string()
    } else {
        provider_name.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_and_mesh_addresses_stay_local_everything_else_names_the_provider() {
        for url in [
            "http://localhost:11434/v1",
            "http://127.0.0.1:1234/v1",
            "http://[::1]:8080",
            "http://192.168.1.20:11434/v1",
            "http://10.0.0.5/v1",
            "http://172.20.0.3:8000/v1",
            "http://100.101.102.103:11434/v1",
            "http://ollama:11434/v1",
            "http://gpu-box.local:1234/v1",
            "http://llm.home.arpa/v1",
            "http://pc.netbird.cloud:11434/v1",
            "http://[fd00::12]:11434",
        ] {
            assert_eq!(derive(url, "Mine"), LOCAL, "{url}");
        }
        for url in [
            "https://openrouter.ai/api/v1",
            "https://api.anthropic.com",
            "https://8.8.8.8/v1",
            "https://ollama.example.com/v1",
        ] {
            assert_eq!(derive(url, "OpenRouter"), "OpenRouter", "{url}");
        }
    }
}
