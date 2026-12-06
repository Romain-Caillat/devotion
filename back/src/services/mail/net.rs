//! The one way to reach a mail server: the address guard, then implicit
//! TLS with the certificate checked.
//!
//! - The host is resolved once; every address must be public (no
//!   loopback, private, link-local, CGNAT, unique-local…, the same rule
//!   as `outbound_http::is_public_ip`) unless the operator set
//!   `DEVOTION_MAILBOXES_ALLOW_PRIVATE=true`.
//! - The TCP connection goes to one of those checked addresses: no
//!   second resolution, so a DNS answer that changes in between (DNS
//!   rebinding) cannot point the server elsewhere.
//! - TLS from the first byte (port 993 style); no STARTTLS, no clear
//!   text, ever. The host name is the SNI and the name the certificate
//!   must carry; the roots are the Mozilla bundle (`webpki-roots`).
//! - The development certificate authority
//!   (`DEVOTION_MAILBOXES_DEV_CA_FILE`, or the fake mailbox of the tests)
//!   is added to the roots only when private addresses are allowed AND
//!   the address connected to is a loopback one. Nothing ever skips the
//!   certificate check.

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rustls::ClientConfig;
use rustls::pki_types::{CertificateDer, ServerName};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

use super::{ErrorCode, MailConfig};
use crate::services::outbound_http::is_public_ip;

pub(crate) type MailStream = tokio_rustls::client::TlsStream<TcpStream>;

const DNS_TIMEOUT: Duration = Duration::from_secs(10);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);

fn tls_config(extra_roots: &[CertificateDer<'static>]) -> Result<Arc<ClientConfig>, ErrorCode> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    for cert in extra_roots {
        roots.add(cert.clone()).map_err(|_| ErrorCode::Tls)?;
    }
    // rustls 0.23.48 deprecates the ring provider (no post-quantum key
    // exchange); ring is the only provider this crate builds with.
    #[allow(deprecated)]
    let config =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|_| ErrorCode::Tls)?
            .with_root_certificates(roots)
            .with_no_client_auth();
    Ok(Arc::new(config))
}

/// The configuration for public servers, built once.
fn public_tls_config() -> Result<Arc<ClientConfig>, ErrorCode> {
    static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    if let Some(c) = CONFIG.get() {
        return Ok(c.clone());
    }
    let c = tls_config(&[])?;
    Ok(CONFIG.get_or_init(|| c).clone())
}

/// Resolve and check. `PrivateAddress` when any address is not public
/// (and private ones are not allowed).
pub(crate) async fn checked_addresses(
    host: &str,
    port: u16,
    allow_private: bool,
) -> Result<Vec<SocketAddr>, ErrorCode> {
    let addrs: Vec<SocketAddr> = match host.parse::<IpAddr>() {
        Ok(ip) => vec![SocketAddr::new(ip, port)],
        Err(_) => tokio::time::timeout(DNS_TIMEOUT, tokio::net::lookup_host((host, port)))
            .await
            .map_err(|_| ErrorCode::Timeout)?
            .map_err(|_| ErrorCode::Unreachable)?
            .collect(),
    };
    if addrs.is_empty() {
        return Err(ErrorCode::Unreachable);
    }
    if !allow_private && addrs.iter().any(|a| !is_public_ip(&a.ip())) {
        return Err(ErrorCode::PrivateAddress);
    }
    Ok(addrs)
}

/// Open a TLS connection to `host:port` under the guard.
pub(crate) async fn connect(
    host: &str,
    port: u16,
    cfg: &MailConfig,
) -> Result<MailStream, ErrorCode> {
    let (tcp, peer) = connect_tcp(host, port, cfg).await?;
    start_tls(tcp, peer, host, cfg).await
}

/// A plain TCP connection to `host:port` under the guard: resolved once,
/// every address checked, the socket opened only to those addresses.
/// For a protocol that starts in clear and upgrades (SMTP STARTTLS).
pub(crate) async fn connect_tcp(
    host: &str,
    port: u16,
    cfg: &MailConfig,
) -> Result<(TcpStream, SocketAddr), ErrorCode> {
    ServerName::try_from(host.to_string()).map_err(|_| ErrorCode::InvalidAddress)?;
    let addrs = checked_addresses(host, port, cfg.allow_private).await?;
    let mut failure = ErrorCode::Unreachable;
    for addr in addrs {
        match tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(addr)).await {
            Ok(Ok(stream)) => return Ok((stream, addr)),
            Ok(Err(_)) => failure = ErrorCode::Unreachable,
            Err(_) => failure = ErrorCode::Timeout,
        }
    }
    Err(failure)
}

/// The TLS handshake on an open connection, the certificate checked for
/// `host` (the development authority only for a loopback peer, with
/// private addresses allowed).
pub(crate) async fn start_tls(
    tcp: TcpStream,
    peer: SocketAddr,
    host: &str,
    cfg: &MailConfig,
) -> Result<MailStream, ErrorCode> {
    let server_name =
        ServerName::try_from(host.to_string()).map_err(|_| ErrorCode::InvalidAddress)?;
    let config = if cfg.allow_private && peer.ip().is_loopback() && !cfg.dev_roots.is_empty() {
        tls_config(&cfg.dev_roots)?
    } else {
        public_tls_config()?
    };
    match tokio::time::timeout(
        HANDSHAKE_TIMEOUT,
        TlsConnector::from(config).connect(server_name, tcp),
    )
    .await
    {
        Err(_) => Err(ErrorCode::Timeout),
        Ok(Ok(stream)) => Ok(stream),
        Ok(Err(e)) => Err(classify_handshake(&e)),
    }
}

/// A refused certificate, a server that does not speak TLS on that port,
/// a protocol mismatch: `Tls`. A dropped connection: `Unreachable`.
fn classify_handshake(e: &std::io::Error) -> ErrorCode {
    let is_rustls = e
        .get_ref()
        .is_some_and(|inner| inner.downcast_ref::<rustls::Error>().is_some());
    if is_rustls || e.kind() == std::io::ErrorKind::InvalidData {
        ErrorCode::Tls
    } else {
        ErrorCode::Unreachable
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn private_and_loopback_addresses_are_refused_unless_allowed() {
        for host in [
            "127.0.0.1",
            "10.0.0.8",
            "192.168.1.2",
            "169.254.169.254",
            "100.64.0.1",
            "::1",
            "fd00::1",
        ] {
            assert_eq!(
                checked_addresses(host, 993, false).await,
                Err(ErrorCode::PrivateAddress),
                "{host}"
            );
        }
        assert!(checked_addresses("127.0.0.1", 993, true).await.is_ok());
        assert_eq!(
            checked_addresses("localhost", 993, false).await,
            Err(ErrorCode::PrivateAddress)
        );
    }
}
