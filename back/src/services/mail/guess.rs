//! The IMAP server for an address, when it can be told: Gmail, iCloud,
//! Fastmail and OVH, from the address's domain or, for a custom domain,
//! from where its mail is delivered (MX records). Free is deliberately
//! never guessed (the owner does not connect Free mailboxes).

use std::time::Duration;

use serde::Serialize;

/// The answer of `POST /api/mailboxes/guess`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Guess {
    /// `None`: unknown, the person types it.
    pub host: Option<String>,
    pub port: u16,
    pub provider: Option<&'static str>,
}

const IMAPS: u16 = 993;

struct Provider {
    name: &'static str,
    host: &'static str,
    domains: &'static [&'static str],
    /// Suffixes of the MX host names that deliver to this provider.
    mx: &'static [&'static str],
}

const PROVIDERS: &[Provider] = &[
    Provider {
        name: "gmail",
        host: "imap.gmail.com",
        domains: &["gmail.com", "googlemail.com"],
        mx: &[".google.com", ".googlemail.com"],
    },
    Provider {
        name: "icloud",
        host: "imap.mail.me.com",
        domains: &["icloud.com", "me.com", "mac.com"],
        mx: &[".mail.icloud.com"],
    },
    Provider {
        name: "fastmail",
        host: "imap.fastmail.com",
        domains: &["fastmail.com", "fastmail.fm"],
        mx: &[".messagingengine.com"],
    },
    Provider {
        // MX Plan (OVHcloud documentation: imap.mail.ovh.net, port 993,
        // SSL/TLS; ssl0.ovh.net is the same server).
        name: "ovh",
        host: "imap.mail.ovh.net",
        domains: &[],
        mx: &[".mail.ovh.net"],
    },
];

/// capture/send-mails — where a known provider's mailboxes send, from
/// their IMAP server: host, port and `tls` (from the first byte) or
/// `starttls` (iCloud accepts only 587 with STARTTLS).
pub(crate) fn smtp_for(imap_host: &str) -> Option<(&'static str, u16, &'static str)> {
    match imap_host {
        "imap.gmail.com" => Some(("smtp.gmail.com", 465, "tls")),
        "imap.mail.me.com" => Some(("smtp.mail.me.com", 587, "starttls")),
        "imap.fastmail.com" => Some(("smtp.fastmail.com", 465, "tls")),
        "imap.mail.ovh.net" | "ssl0.ovh.net" => Some(("ssl0.ovh.net", 465, "tls")),
        _ => None,
    }
}

/// capture/send-mails — providers that file nothing in Sent for a mail
/// sent over their SMTP, so Devotion files it (iCloud, measured 2 Oct
/// 2026). Gmail files its own; Fastmail and OVH are left as they are.
pub(crate) fn files_sent_for(imap_host: &str) -> bool {
    imap_host == "imap.mail.me.com"
}

/// Domains whose mailboxes are not connected: no guess, no MX lookup.
const NOT_GUESSED: &[&str] = &["free.fr", "freesbee.fr", "libertysurf.fr", "aliceadsl.fr"];

fn unknown() -> Guess {
    Guess {
        host: None,
        port: IMAPS,
        provider: None,
    }
}

fn known(p: &Provider) -> Guess {
    Guess {
        host: Some(p.host.to_string()),
        port: IMAPS,
        provider: Some(p.name),
    }
}

/// The guess from the domain alone. `None`: look further (MX).
pub(crate) fn by_domain(domain: &str) -> Option<Guess> {
    if NOT_GUESSED.contains(&domain) {
        return Some(unknown());
    }
    PROVIDERS
        .iter()
        .find(|p| p.domains.contains(&domain))
        .map(known)
}

/// The guess from the MX host names of the domain. A domain delivered
/// to Free is not guessed either.
pub(crate) fn by_mx(exchanges: &[String]) -> Guess {
    for mx in exchanges {
        let mx = mx.trim_end_matches('.').to_ascii_lowercase();
        if mx.ends_with(".free.fr") {
            return unknown();
        }
        if let Some(p) = PROVIDERS
            .iter()
            .find(|p| p.mx.iter().any(|suffix| mx.ends_with(suffix)))
        {
            return known(p);
        }
    }
    unknown()
}

/// `domain` is the lowercase domain of a checked address.
pub(crate) async fn guess(domain: &str) -> Guess {
    if let Some(g) = by_domain(domain) {
        return g;
    }
    by_mx(&mx_hosts(domain).await)
}

/// MX host names, best first; empty when the lookup fails or is slow.
async fn mx_hosts(domain: &str) -> Vec<String> {
    let Ok(builder) = hickory_resolver::Resolver::builder_tokio() else {
        return Vec::new();
    };
    let mut builder = builder;
    builder.options_mut().timeout = Duration::from_secs(2);
    builder.options_mut().attempts = 1;
    let Ok(resolver) = builder.build() else {
        return Vec::new();
    };
    // A trailing dot: the domain is absolute, never a search-list suffix.
    let fqdn = format!("{domain}.");
    match tokio::time::timeout(Duration::from_secs(4), resolver.mx_lookup(fqdn)).await {
        Ok(Ok(lookup)) => {
            let mut records: Vec<(u16, String)> = lookup
                .answers()
                .iter()
                .filter_map(|record| match &record.data {
                    hickory_resolver::proto::rr::RData::MX(mx) => {
                        Some((mx.preference, mx.exchange.to_ascii()))
                    }
                    _ => None,
                })
                .collect();
            records.sort();
            records.into_iter().map(|(_, host)| host).collect()
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_domains_are_guessed_and_free_is_not() {
        assert_eq!(
            by_domain("gmail.com").unwrap().host.as_deref(),
            Some("imap.gmail.com")
        );
        assert_eq!(by_domain("me.com").unwrap().provider, Some("icloud"));
        assert_eq!(by_domain("fastmail.fm").unwrap().provider, Some("fastmail"));
        assert_eq!(by_domain("free.fr"), Some(unknown()));
        assert_eq!(by_domain("example.org"), None);
    }

    #[test]
    fn only_icloud_has_its_sent_mails_filed_by_devotion() {
        assert!(files_sent_for("imap.mail.me.com"));
        for host in [
            "imap.gmail.com",
            "imap.fastmail.com",
            "ssl0.ovh.net",
            "127.0.0.1",
        ] {
            assert!(!files_sent_for(host), "{host}");
        }
    }

    #[test]
    fn custom_domains_are_recognised_by_their_mail_exchangers() {
        let g = by_mx(&["mx1.mail.ovh.net.".into(), "mx2.mail.ovh.net.".into()]);
        assert_eq!(g.host.as_deref(), Some("imap.mail.ovh.net"));
        assert_eq!(g.provider, Some("ovh"));
        assert_eq!(
            by_mx(&["aspmx.l.google.com.".into()]).provider,
            Some("gmail")
        );
        assert_eq!(
            by_mx(&["mx01.mail.icloud.com.".into()]).provider,
            Some("icloud")
        );
        assert_eq!(
            by_mx(&["in1-smtp.messagingengine.com.".into()]).provider,
            Some("fastmail")
        );
        assert_eq!(by_mx(&["mx1.free.fr.".into()]), unknown());
        assert_eq!(by_mx(&["mail.example.org.".into()]), unknown());
        // A look-alike is not the provider.
        assert_eq!(by_mx(&["evil-google.com.".into()]), unknown());
    }
}
