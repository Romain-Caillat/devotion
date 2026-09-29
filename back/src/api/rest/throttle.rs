//! access/rate-limit-sign-in — the `Throttle` extractor: the server's
//! sign-in throttle plus the client address it counts against.
//!
//! The address is the socket peer (the server is served with
//! `ConnectInfo`), or what a trusted proxy forwarded
//! (`DEVOTION_TRUSTED_PROXIES`). A request without a peer address (an
//! in-process test) is counted per account only.

use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;
use axum::http::{Extensions, HeaderMap};

use crate::error::AppError;
use crate::services::throttle_service::{Locked, SignInThrottle, Surface, Ticket};

pub struct Throttle {
    pub throttle: SignInThrottle,
    pub address: Option<IpAddr>,
}

impl Throttle {
    pub fn from_request_bits(
        extensions: &Extensions,
        headers: &HeaderMap,
    ) -> Result<Self, AppError> {
        let throttle = extensions.get::<SignInThrottle>().cloned().ok_or_else(|| {
            AppError::internal("sign-in throttle missing", "extension not mounted")
        })?;
        let peer = extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip());
        let address = throttle.client_address(peer, headers);
        Ok(Self { throttle, address })
    }

    pub fn begin(&self, surface: Surface, account: Option<&str>) -> Result<Ticket, Locked> {
        self.throttle.begin(surface, account, self.address)
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Throttle {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Self::from_request_bits(&parts.extensions, &parts.headers)
    }
}
