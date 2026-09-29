//! access/rate-limit-sign-in — throttling of guessable credentials.
//!
//! Several doors take something from someone without an identity: the
//! first-run setup code, device pairing codes, passkey sign-ins,
//! new-device sign-in requests, recovery links and CalDAV app
//! passwords. Each counts failed attempts per account when one is typed
//! (the email as typed, never looked up: an unknown address is
//! throttled exactly like a known one) and per client address, in
//! memory (one server process). Past a free budget the key is locked
//! for a delay that doubles on every further failure, up to a cap.
//! While a key is locked, attempts are refused (429 + `Retry-After`)
//! before the secret is even checked: the right one does not get in
//! either.
//!
//! Buckets are per door: a calendar app polling with a revoked app
//! password locks CalDAV for its address, not passkey sign-in for the
//! same household.
//!
//! **Reserve, then verify.** The web doors count the attempt *before*
//! the check runs (a check-then-record limiter lets a burst of parallel
//! guesses through), and give it back on success or on an error that
//! says nothing about the secret. CalDAV
//! only checks the lock first and counts afterwards: app passwords are
//! random and cheap to verify, and calendar apps fire parallel
//! authenticated requests that a reservation would refuse.
//!
//! The journal gets one `sign_in_locked` row when a lockout episode
//! starts, never one per refused attempt.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::http::HeaderMap;
use serde_json::json;
use sqlx::PgPool;

use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};

/// The door an attempt knocks on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Surface {
    Setup,
    Pairing,
    AppPassword,
    /// access/sign-in-without-password — failed passkey sign-ins.
    Passkey,
    /// access/sign-in-without-password — new-device sign-in requests:
    /// every creation counts, so a flood of approval prompts is capped.
    DeviceRequest,
    /// access/sign-in-without-password — recovery links (per address).
    Recovery,
    /// access/manage-household — household invitation codes (per address).
    Invitation,
}

impl Surface {
    pub fn as_wire_str(self) -> &'static str {
        match self {
            Self::Setup => "setup",
            Self::Pairing => "pairing",
            Self::AppPassword => "app_password",
            Self::Passkey => "passkey",
            Self::DeviceRequest => "device_request",
            Self::Recovery => "recovery",
            Self::Invitation => "invitation",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scope {
    Account,
    Address,
}

impl Scope {
    fn as_wire_str(self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::Address => "address",
        }
    }
}

/// How many failures a key gets for free, and how long it is locked
/// after that.
#[derive(Debug, Clone, Copy)]
pub struct Policy {
    /// The failure that reaches this count arms the first lock.
    pub free: u32,
    /// First lock; each further failure doubles it.
    pub base: Duration,
    pub cap: Duration,
    /// A key with no failure for this long is forgotten.
    pub idle: Duration,
}

impl Policy {
    fn lock_for(&self, failures: u32) -> Duration {
        let doublings = failures.saturating_sub(self.free).min(16);
        (self.base * 2u32.pow(doublings)).min(self.cap)
    }
}

/// One person mistyping: five tries, then 30 s, 1 min, 2 min… 15 min.
pub const ACCOUNT_POLICY: Policy = Policy {
    free: 5,
    base: Duration::from_secs(30),
    cap: Duration::from_secs(15 * 60),
    idle: Duration::from_secs(30 * 60),
};

/// A household shares one public address: a wider budget, same delays.
pub const ADDRESS_POLICY: Policy = Policy {
    free: 20,
    base: Duration::from_secs(30),
    cap: Duration::from_secs(15 * 60),
    idle: Duration::from_secs(30 * 60),
};

/// Tracked keys, all doors together. Past it, stale keys are dropped;
/// a flood of fresh ones is simply not tracked (the address key, which
/// already exists, still holds).
const MAX_ENTRIES: usize = 50_000;

/// Longest account key kept (an email address is at most 254).
const MAX_ACCOUNT_CHARS: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Subject {
    Account(String),
    Address(IpAddr),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Key {
    surface: Surface,
    subject: Subject,
}

impl Key {
    fn scope(&self) -> Scope {
        match self.subject {
            Subject::Account(_) => Scope::Account,
            Subject::Address(_) => Scope::Address,
        }
    }
}

#[derive(Debug)]
struct Entry {
    failures: u32,
    locked_until: Option<Instant>,
    last: Instant,
    /// This episode's lockout is already in the journal.
    reported: bool,
}

impl Entry {
    fn fresh(now: Instant) -> Self {
        Self {
            failures: 0,
            locked_until: None,
            last: now,
            reported: false,
        }
    }

    fn remaining(&self, now: Instant) -> Option<Duration> {
        self.locked_until
            .and_then(|t| t.checked_duration_since(now))
            .filter(|d| !d.is_zero())
    }

    fn is_stale(&self, now: Instant, policy: &Policy) -> bool {
        self.remaining(now).is_none() && now.duration_since(self.last) > policy.idle
    }
}

/// Refused: the key is locked for this long still.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Locked {
    pub retry_after: Duration,
}

impl Locked {
    pub fn retry_after_secs(&self) -> u64 {
        // Round up: a client retrying after the advertised delay must
        // find the lock gone.
        let d = self.retry_after;
        (d.as_secs() + u64::from(d.subsec_nanos() > 0)).max(1)
    }
}

impl From<Locked> for AppError {
    fn from(l: Locked) -> Self {
        AppError::TooManyRequests {
            retry_after_secs: l.retry_after_secs(),
        }
    }
}

/// A lockout that just started, for the journal.
#[derive(Debug, Clone)]
pub struct Lockout {
    pub surface: Surface,
    pub scope: Scope,
    /// What was typed as the account (device request, app password).
    pub account: Option<String>,
    pub address: Option<IpAddr>,
    pub locked_for: Duration,
    pub failures: u32,
}

/// A trusted-proxy entry: an address or a CIDR block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cidr {
    net: IpAddr,
    prefix: u8,
}

impl Cidr {
    fn parse(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        let (addr, prefix) = match raw.split_once('/') {
            Some((a, p)) => (a.trim(), Some(p.trim().parse::<u8>().ok()?)),
            None => (raw, None),
        };
        let net: IpAddr = addr.parse().ok()?;
        let max = if net.is_ipv4() { 32 } else { 128 };
        let prefix = prefix.unwrap_or(max);
        (prefix <= max).then_some(Self {
            net: canonical(net),
            prefix,
        })
    }

    fn contains(&self, ip: IpAddr) -> bool {
        match (self.net, canonical(ip)) {
            (IpAddr::V4(n), IpAddr::V4(a)) => {
                let mask = if self.prefix == 0 {
                    0
                } else {
                    u32::MAX << (32 - self.prefix)
                };
                u32::from(n) & mask == u32::from(a) & mask
            }
            (IpAddr::V6(n), IpAddr::V6(a)) => {
                let mask = if self.prefix == 0 {
                    0
                } else {
                    u128::MAX << (128 - self.prefix)
                };
                u128::from(n) & mask == u128::from(a) & mask
            }
            _ => false,
        }
    }
}

/// IPv4-mapped IPv6 (`::ffff:1.2.3.4`) is the IPv4 address.
fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(ip),
        v4 => v4,
    }
}

/// The bucket an address counts in: IPv4 as is, IPv6 by its /64 (one
/// subscriber gets a whole /64 and can rotate within it for free).
fn bucket(ip: IpAddr) -> IpAddr {
    match canonical(ip) {
        IpAddr::V6(v6) => IpAddr::V6(Ipv6Addr::from(u128::from(v6) & (u128::MAX << 64))),
        v4 => v4,
    }
}

type Clock = Arc<dyn Fn() -> Instant + Send + Sync>;

struct Inner {
    entries: Mutex<HashMap<Key, Entry>>,
    trusted_proxies: Vec<Cidr>,
    account: Policy,
    address: Policy,
    clock: Clock,
}

impl Inner {
    fn policy(&self, key: &Key) -> &Policy {
        match key.scope() {
            Scope::Account => &self.account,
            Scope::Address => &self.address,
        }
    }

    fn now(&self) -> Instant {
        (self.clock)()
    }
}

/// The server's one throttle, shared by every door. Cheap to clone.
#[derive(Clone)]
pub struct SignInThrottle {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for SignInThrottle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignInThrottle")
            .field("trusted_proxies", &self.inner.trusted_proxies)
            .finish_non_exhaustive()
    }
}

impl Default for SignInThrottle {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl SignInThrottle {
    fn build(trusted_proxies: Vec<Cidr>, account: Policy, address: Policy, clock: Clock) -> Self {
        Self {
            inner: Arc::new(Inner {
                entries: Mutex::new(HashMap::new()),
                trusted_proxies,
                account,
                address,
                clock,
            }),
        }
    }

    fn new(trusted_proxies: Vec<Cidr>) -> Self {
        Self::build(
            trusted_proxies,
            ACCOUNT_POLICY,
            ADDRESS_POLICY,
            Arc::new(Instant::now),
        )
    }

    /// `DEVOTION_TRUSTED_PROXIES`: comma-separated addresses or CIDR
    /// blocks of the reverse proxy in front of the server. Only a
    /// request coming *from* one of them has its `X-Forwarded-For`
    /// read. Unset: nobody is trusted, the socket peer is the client.
    pub fn from_env() -> Self {
        Self::with_trusted_proxies(std::env::var("DEVOTION_TRUSTED_PROXIES").ok().as_deref())
    }

    pub fn with_trusted_proxies(raw: Option<&str>) -> Self {
        let mut trusted = Vec::new();
        for part in raw
            .unwrap_or("")
            .split(',')
            .map(str::trim)
            .filter(|p| !p.is_empty())
        {
            match Cidr::parse(part) {
                Some(c) => trusted.push(c),
                None => tracing::warn!(
                    value = part,
                    "DEVOTION_TRUSTED_PROXIES: ignoring an entry that is not an address or CIDR block"
                ),
            }
        }
        Self::new(trusted)
    }

    /// Custom policies and clock, for tests.
    #[allow(dead_code)]
    pub fn with_policies(
        trusted_proxies: Option<&str>,
        account: Policy,
        address: Policy,
        clock: Arc<dyn Fn() -> Instant + Send + Sync>,
    ) -> Self {
        let base = Self::with_trusted_proxies(trusted_proxies);
        Self::build(base.inner.trusted_proxies.clone(), account, address, clock)
    }

    /// The client's address: the socket peer, or, when the peer is a
    /// trusted proxy, the last address it appended to
    /// `X-Forwarded-For` (what the proxy itself saw; anything to its
    /// left was written by the client and proves nothing).
    pub fn client_address(&self, peer: Option<IpAddr>, headers: &HeaderMap) -> Option<IpAddr> {
        let peer = peer.map(canonical)?;
        if !self.inner.trusted_proxies.iter().any(|c| c.contains(peer)) {
            return Some(peer);
        }
        let forwarded = headers
            .get_all("x-forwarded-for")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(','))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .next_back()
            .and_then(|s| s.parse::<IpAddr>().ok())
            .map(canonical);
        Some(forwarded.unwrap_or(peer))
    }

    fn keys(surface: Surface, account: Option<&str>, address: Option<IpAddr>) -> Vec<Key> {
        let mut keys = Vec::with_capacity(2);
        // Bounded: an email is at most 254 characters, and the key must
        // not store whatever a client chose to send.
        let account = account
            .map(|a| {
                a.trim()
                    .chars()
                    .take(MAX_ACCOUNT_CHARS)
                    .collect::<String>()
                    .to_lowercase()
            })
            .filter(|a| !a.is_empty());
        if let Some(a) = account {
            keys.push(Key {
                surface,
                subject: Subject::Account(a),
            });
        }
        if let Some(ip) = address {
            keys.push(Key {
                surface,
                subject: Subject::Address(bucket(ip)),
            });
        }
        keys
    }

    /// Refuse if any key is locked (the longest remaining delay wins).
    fn refusal(
        &self,
        entries: &mut HashMap<Key, Entry>,
        keys: &[Key],
        now: Instant,
    ) -> Option<Locked> {
        keys.iter()
            .filter_map(|k| {
                let entry = entries.get(k)?;
                entry.remaining(now)
            })
            .max()
            .map(|retry_after| Locked { retry_after })
    }

    /// The entry for `key`, reset when stale; `None` when the table is
    /// full of live keys.
    fn entry<'a>(
        inner: &Inner,
        entries: &'a mut HashMap<Key, Entry>,
        key: &Key,
        now: Instant,
    ) -> Option<&'a mut Entry> {
        let policy = inner.policy(key);
        if !entries.contains_key(key) && entries.len() >= MAX_ENTRIES {
            entries.retain(|k, e| !e.is_stale(now, inner.policy(k)));
            if entries.len() >= MAX_ENTRIES {
                tracing::warn!("sign-in throttle table full; not tracking a new key");
                return None;
            }
        }
        let entry = entries
            .entry(key.clone())
            .or_insert_with(|| Entry::fresh(now));
        if entry.is_stale(now, policy) {
            *entry = Entry::fresh(now);
        }
        Some(entry)
    }

    /// Count one failure; returns the lock it armed, if any.
    fn bump(
        inner: &Inner,
        entries: &mut HashMap<Key, Entry>,
        key: &Key,
        now: Instant,
    ) -> Option<(Instant, u32, Duration)> {
        let policy = *inner.policy(key);
        let entry = Self::entry(inner, entries, key, now)?;
        entry.failures = entry.failures.saturating_add(1);
        entry.last = now;
        if entry.failures >= policy.free {
            let d = policy.lock_for(entry.failures);
            let until = now + d;
            entry.locked_until = Some(until);
            Some((until, entry.failures, d))
        } else {
            None
        }
    }

    /// Reserve an attempt before checking the secret (setup, recovery,
    /// pairing). Settle the ticket with `succeeded`, `failed`, or let it
    /// drop to give the attempt back.
    pub fn begin(
        &self,
        surface: Surface,
        account: Option<&str>,
        address: Option<IpAddr>,
    ) -> Result<Ticket, Locked> {
        let keys = Self::keys(surface, account, address);
        let now = self.inner.now();
        let mut entries = self.inner.entries.lock().expect("throttle lock");
        if let Some(locked) = self.refusal(&mut entries, &keys, now) {
            return Err(locked);
        }
        let mut reserved = Vec::with_capacity(keys.len());
        for key in keys {
            if let Some(armed) = Self::bump(&self.inner, &mut entries, &key, now) {
                reserved.push((key, Some(armed)));
            } else if entries.contains_key(&key) {
                reserved.push((key, None));
            }
        }
        drop(entries);
        Ok(Ticket {
            throttle: self.clone(),
            surface,
            account: account.map(|a| a.trim().to_string()),
            address,
            reserved,
            settled: false,
        })
    }

    /// CalDAV: refuse only if already locked; nothing is reserved.
    pub fn check(
        &self,
        surface: Surface,
        account: Option<&str>,
        address: Option<IpAddr>,
    ) -> Result<(), Locked> {
        let keys = Self::keys(surface, account, address);
        let now = self.inner.now();
        let mut entries = self.inner.entries.lock().expect("throttle lock");
        match self.refusal(&mut entries, &keys, now) {
            Some(l) => Err(l),
            None => Ok(()),
        }
    }

    /// CalDAV: count a failure after the fact.
    pub fn record_failure(
        &self,
        surface: Surface,
        account: Option<&str>,
        address: Option<IpAddr>,
    ) -> Vec<Lockout> {
        let keys = Self::keys(surface, account, address);
        let now = self.inner.now();
        let mut entries = self.inner.entries.lock().expect("throttle lock");
        let mut out = Vec::new();
        for key in keys {
            if let Some((_, failures, d)) = Self::bump(&self.inner, &mut entries, &key, now) {
                if let Some(l) =
                    Self::report(&mut entries, &key, surface, account, address, failures, d)
                {
                    out.push(l);
                }
            }
        }
        out
    }

    /// CalDAV: a good password clears its account.
    pub fn record_success(&self, surface: Surface, account: Option<&str>) {
        let keys = Self::keys(surface, account, None);
        let mut entries = self.inner.entries.lock().expect("throttle lock");
        for key in keys {
            entries.remove(&key);
        }
    }

    /// A journal line for a lockout, once per episode.
    fn report(
        entries: &mut HashMap<Key, Entry>,
        key: &Key,
        surface: Surface,
        account: Option<&str>,
        address: Option<IpAddr>,
        failures: u32,
        locked_for: Duration,
    ) -> Option<Lockout> {
        let entry = entries.get_mut(key)?;
        if entry.reported {
            return None;
        }
        entry.reported = true;
        Some(Lockout {
            surface,
            scope: key.scope(),
            account: account.map(|a| a.trim().to_string()),
            address,
            locked_for,
            failures,
        })
    }
}

/// A reserved attempt. Dropping it unsettled gives the attempt back
/// (an error that says nothing about the secret).
pub struct Ticket {
    throttle: SignInThrottle,
    surface: Surface,
    account: Option<String>,
    address: Option<IpAddr>,
    /// Each key counted, with the lock this attempt armed on it.
    reserved: Vec<(Key, Option<(Instant, u32, Duration)>)>,
    settled: bool,
}

impl Ticket {
    /// The secret was right: the account starts over, the address gets
    /// its attempt back (someone with a valid account must not wash the
    /// address budget between guesses at other accounts).
    pub fn succeeded(mut self) {
        self.settled = true;
        let mut entries = self.throttle.inner.entries.lock().expect("throttle lock");
        for (key, armed) in &self.reserved {
            match key.scope() {
                Scope::Account => {
                    entries.remove(key);
                }
                Scope::Address => Self::give_back(&mut entries, key, *armed),
            }
        }
    }

    /// The secret was wrong: the attempt stays counted. Returns the
    /// lockouts this failure started, for the journal.
    pub fn failed(mut self) -> Vec<Lockout> {
        self.settled = true;
        let mut entries = self.throttle.inner.entries.lock().expect("throttle lock");
        let mut out = Vec::new();
        for (key, armed) in &self.reserved {
            if let Some((_, failures, d)) = armed {
                if let Some(l) = SignInThrottle::report(
                    &mut entries,
                    key,
                    self.surface,
                    self.account.as_deref(),
                    self.address,
                    *failures,
                    *d,
                ) {
                    out.push(l);
                }
            }
        }
        out
    }

    fn give_back(
        entries: &mut HashMap<Key, Entry>,
        key: &Key,
        armed: Option<(Instant, u32, Duration)>,
    ) {
        if let Some(entry) = entries.get_mut(key) {
            entry.failures = entry.failures.saturating_sub(1);
            if let Some((until, _, _)) = armed {
                if entry.locked_until == Some(until) {
                    entry.locked_until = None;
                }
            }
        }
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        if self.settled {
            return;
        }
        if let Ok(mut entries) = self.throttle.inner.entries.lock() {
            for (key, armed) in &self.reserved {
                Self::give_back(&mut entries, key, *armed);
            }
        }
    }
}

/// Write the lockouts to the journal (best-effort, like every event).
pub async fn record_lockouts(pool: &PgPool, lockouts: Vec<Lockout>) {
    for l in lockouts {
        tracing::warn!(
            surface = l.surface.as_wire_str(),
            scope = l.scope.as_wire_str(),
            address = ?l.address,
            locked_secs = l.locked_for.as_secs(),
            "sign-in attempts locked"
        );
        let actor = match (&l.scope, &l.account) {
            (Scope::Account, Some(a)) => Actor::anonymous(a),
            _ => Actor::anonymous(""),
        };
        audit_service::record(
            pool,
            AuditEvent::SignInLocked,
            actor,
            None,
            json!({
                "surface": l.surface.as_wire_str(),
                "scope": l.scope.as_wire_str(),
                "address": l.address.map(|a| a.to_string()),
                "failures": l.failures,
                "lockedSeconds": l.locked_for.as_secs(),
            }),
        )
        .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    struct TestClock(Mutex<Instant>);

    fn throttle(account_free: u32, address_free: u32) -> (SignInThrottle, Arc<TestClock>) {
        let clock = Arc::new(TestClock(Mutex::new(Instant::now())));
        let c = clock.clone();
        let policy = |free| Policy {
            free,
            base: Duration::from_secs(30),
            cap: Duration::from_secs(15 * 60),
            idle: Duration::from_secs(30 * 60),
        };
        let t = SignInThrottle::with_policies(
            Some("172.16.0.0/12"),
            policy(account_free),
            policy(address_free),
            Arc::new(move || *c.0.lock().unwrap()),
        );
        (t, clock)
    }

    fn advance(clock: &TestClock, d: Duration) {
        let mut g = clock.0.lock().unwrap();
        *g += d;
    }

    fn ip(s: &str) -> Option<IpAddr> {
        Some(s.parse().unwrap())
    }

    #[test]
    fn locks_after_the_free_budget_then_doubles_and_reports_once() {
        let (t, clock) = throttle(3, 100);
        let a = ip("203.0.113.9");
        let mut reports = 0;
        for _ in 0..3 {
            reports += t
                .begin(Surface::DeviceRequest, Some("Me@x.org"), a)
                .unwrap()
                .failed()
                .len();
        }
        assert_eq!(reports, 1, "the lockout is journaled when it starts");
        // Same account, other case and another address: still locked.
        let locked = t
            .begin(
                Surface::DeviceRequest,
                Some(" me@X.org"),
                ip("198.51.100.1"),
            )
            .err()
            .unwrap();
        assert_eq!(locked.retry_after_secs(), 30);
        // Another door is not locked by this one.
        assert!(t.begin(Surface::AppPassword, Some("me@x.org"), a).is_ok());

        advance(&clock, Duration::from_secs(31));
        let more = t
            .begin(Surface::DeviceRequest, Some("me@x.org"), a)
            .unwrap()
            .failed();
        assert!(
            more.is_empty(),
            "an escalation in the same episode is not journaled again"
        );
        assert_eq!(
            t.begin(Surface::DeviceRequest, Some("me@x.org"), a)
                .err()
                .unwrap()
                .retry_after_secs(),
            60
        );
    }

    #[test]
    fn a_correct_secret_is_refused_while_locked_and_success_resets_the_account() {
        let (t, clock) = throttle(2, 100);
        let a = ip("203.0.113.9");
        t.begin(Surface::DeviceRequest, Some("me@x.org"), a)
            .unwrap()
            .failed();
        // The attempt that reaches the budget arms the lock, but a right
        // password on it still clears everything.
        t.begin(Surface::DeviceRequest, Some("me@x.org"), a)
            .unwrap()
            .succeeded();
        assert!(
            t.begin(Surface::DeviceRequest, Some("me@x.org"), a)
                .unwrap()
                .failed()
                .is_empty()
        );
        t.begin(Surface::DeviceRequest, Some("me@x.org"), a)
            .unwrap()
            .failed();
        assert!(
            t.begin(Surface::DeviceRequest, Some("me@x.org"), a)
                .is_err()
        );
        advance(&clock, Duration::from_secs(29));
        assert!(
            t.begin(Surface::DeviceRequest, Some("me@x.org"), a)
                .is_err()
        );
    }

    #[test]
    fn dropped_tickets_give_the_attempt_back() {
        let (t, _clock) = throttle(2, 100);
        let a = ip("203.0.113.9");
        for _ in 0..10 {
            drop(t.begin(Surface::Setup, None, a).unwrap());
        }
        assert!(t.begin(Surface::Setup, None, a).is_ok());
    }

    #[test]
    fn reservation_refuses_a_parallel_burst() {
        let (t, _clock) = throttle(5, 100);
        let held: Vec<_> = (0..5)
            .map(|_| {
                t.begin(Surface::DeviceRequest, Some("me@x.org"), None)
                    .unwrap()
            })
            .collect();
        assert!(
            t.begin(Surface::DeviceRequest, Some("me@x.org"), None)
                .is_err()
        );
        drop(held);
    }

    #[test]
    fn address_budget_spans_accounts_and_ipv6_counts_by_64() {
        let (t, _clock) = throttle(100, 3);
        for i in 0..3 {
            let addr = ip(&format!("2001:db8:1:2::{i}"));
            t.begin(Surface::DeviceRequest, Some(&format!("u{i}@x.org")), addr)
                .unwrap()
                .failed();
        }
        assert!(
            t.begin(
                Surface::DeviceRequest,
                Some("fresh@x.org"),
                ip("2001:db8:1:2:ffff::1")
            )
            .is_err()
        );
        assert!(
            t.begin(
                Surface::DeviceRequest,
                Some("fresh@x.org"),
                ip("2001:db8:1:3::1")
            )
            .is_ok()
        );
    }

    #[test]
    fn idle_keys_are_forgotten() {
        let (t, clock) = throttle(3, 100);
        let a = ip("203.0.113.9");
        t.begin(Surface::DeviceRequest, Some("me@x.org"), a)
            .unwrap()
            .failed();
        t.begin(Surface::DeviceRequest, Some("me@x.org"), a)
            .unwrap()
            .failed();
        advance(&clock, Duration::from_secs(31 * 60));
        t.begin(Surface::DeviceRequest, Some("me@x.org"), a)
            .unwrap()
            .failed();
        t.begin(Surface::DeviceRequest, Some("me@x.org"), a)
            .unwrap()
            .failed();
        assert!(t.begin(Surface::DeviceRequest, Some("me@x.org"), a).is_ok());
    }

    #[test]
    fn caldav_counts_after_the_fact() {
        let (t, _clock) = throttle(2, 100);
        let a = ip("203.0.113.9");
        assert!(t.check(Surface::AppPassword, Some("me@x.org"), a).is_ok());
        assert!(
            t.record_failure(Surface::AppPassword, Some("me@x.org"), a)
                .is_empty()
        );
        assert_eq!(
            t.record_failure(Surface::AppPassword, Some("me@x.org"), a)
                .len(),
            1
        );
        assert!(t.check(Surface::AppPassword, Some("me@x.org"), a).is_err());
        assert!(t.check(Surface::DeviceRequest, Some("me@x.org"), a).is_ok());
    }

    #[test]
    fn forwarded_for_is_read_only_from_a_trusted_peer() {
        let (t, _clock) = throttle(5, 20);
        let mut h = HeaderMap::new();
        h.append(
            "x-forwarded-for",
            HeaderValue::from_static("6.6.6.6, 203.0.113.9"),
        );
        assert_eq!(t.client_address(ip("198.51.100.7"), &h), ip("198.51.100.7"));
        assert_eq!(t.client_address(ip("172.18.0.3"), &h), ip("203.0.113.9"));
        assert_eq!(
            t.client_address(ip("::ffff:172.18.0.3"), &h),
            ip("203.0.113.9")
        );
        assert_eq!(
            t.client_address(ip("172.18.0.3"), &HeaderMap::new()),
            ip("172.18.0.3")
        );
        assert_eq!(t.client_address(None, &h), None);
    }

    #[test]
    fn trusted_proxy_entries_parse() {
        assert!(
            Cidr::parse("10.0.0.0/8")
                .unwrap()
                .contains("10.9.8.7".parse().unwrap())
        );
        assert!(
            !Cidr::parse("10.0.0.0/8")
                .unwrap()
                .contains("11.0.0.1".parse().unwrap())
        );
        assert!(
            Cidr::parse("fd00::/8")
                .unwrap()
                .contains("fd12::1".parse().unwrap())
        );
        assert!(
            Cidr::parse("127.0.0.1")
                .unwrap()
                .contains("127.0.0.1".parse().unwrap())
        );
        assert!(Cidr::parse("10.0.0.0/33").is_none());
        assert!(Cidr::parse("server").is_none());
    }
}
