//! calendar-server/serve-caldav, calendar-server/serve-carddav — the
//! CalDAV surface (RFC 4791, the read-only subset calendar apps need)
//! and the CardDAV surface (RFC 6352, read-write address books).
//!
//! These routes sit outside `/api` and are public in the middleware
//! (`middleware::auth::is_self_authenticated`) ONLY because they
//! authenticate themselves: HTTP Basic, the account email as username
//! and an app password (`services::app_password_service`) as password.
//! Every read then goes through `Access` for that user, exactly like the
//! REST routes: a database or entry the user cannot read is absent from
//! listings and answers 404, the same as one that does not exist.
//!
//! URL layout (hrefs are absolute paths):
//! - `/dav/`                                    service root
//! - `/dav/principals/{user}/`                  the signed-in user
//! - `/dav/calendars/{user}/`                   calendar home
//! - `/dav/calendars/{user}/{calendar}/`        one database × Date column
//! - `/dav/calendars/{user}/{calendar}/{entry}.ics`
//! - `/dav/addressbooks/{user}/`                address book home
//! - `/dav/addressbooks/{user}/{database}/`     one people database
//! - `/dav/addressbooks/{user}/{database}/{name}` one contact (vCard)
//!
//! `{user}` must be the caller: another user's home is a 404. Contacts
//! take PUT and DELETE (Editor role, like the REST entry routes: 403
//! when readable only, 404 when not readable). Every other write
//! (calendars, PROPPATCH, MKCOL…) answers 403 on anything the caller can
//! read, 404 otherwise.

use axum::Extension;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use quick_xml::events::Event as XmlEvent;
use quick_xml::name::{Namespace, ResolveResult};
use quick_xml::reader::NsReader;
use sqlx::PgPool;
use uuid::Uuid;

use crate::api::rest::access::Access;
use crate::api::rest::throttle::Throttle;
use crate::db::blocks::{self, BlockRow};
use crate::error::AppError;
use crate::services::app_password_service;
use crate::services::auth::AuthState;
use crate::services::caldav_service::{self, Calendar, Event};
use crate::services::carddav_service::{self, AddressBook, Card, VcardVersion};
use crate::services::permission_service::PermissionGraphExt;
use crate::services::throttle_service::{self, Surface};
use crate::services::wording;

/// Request bodies are small XML documents; a multiget of a few hundred
/// hrefs stays far below this.
pub const MAX_DAV_BODY: usize = 256 * 1024;
/// A contact PUT carries a vCard, photo included (the photo is dropped,
/// but the request must be read to be answered, or the app retries it
/// forever).
pub const MAX_VCARD_BODY: usize = 4 * 1024 * 1024;

const NS_DAV: &str = "DAV:";
const NS_CALDAV: &str = "urn:ietf:params:xml:ns:caldav";
const NS_CS: &str = "http://calendarserver.org/ns/";
const NS_CARDDAV: &str = "urn:ietf:params:xml:ns:carddav";

const DAV_HEADER: &str = "1, 3, calendar-access, addressbook";
const ALLOW_HEADER: &str = "OPTIONS, GET, HEAD, PROPFIND, REPORT, PUT, DELETE";

/// The CalDAV routes. The server mounts them OUTSIDE its CORS layer:
/// tower-http answers every `OPTIONS` itself as a CORS preflight, which
/// would hide the `DAV` capability header calendar apps probe for. No
/// browser calls these routes, so they need no CORS.
pub fn routes() -> axum::Router<PgPool> {
    use axum::routing::any;
    axum::Router::new()
        .route("/.well-known/caldav", any(well_known))
        .route("/.well-known/carddav", any(well_known))
        .route("/dav", any(handler))
        .route("/dav/", any(handler))
        .route("/dav/{*path}", any(handler))
        .layer(axum::extract::DefaultBodyLimit::max(MAX_VCARD_BODY))
}

/// `/.well-known/caldav` and `/.well-known/carddav` (RFC 6764): send the
/// client to the service root.
pub async fn well_known() -> Response {
    Response::builder()
        .status(StatusCode::MOVED_PERMANENTLY)
        .header(header::LOCATION, "/dav/")
        .body(Body::empty())
        .expect("static response")
}

pub async fn handler(
    State(pool): State<PgPool>,
    Extension(auth_state): Extension<AuthState>,
    Extension(graph): Extension<PermissionGraphExt>,
    req: Request,
) -> Response {
    match handle(pool, auth_state, graph, req).await {
        Ok(r) => r,
        Err(AppError::NotFound(_)) => status_only(StatusCode::NOT_FOUND),
        Err(e) => e.into_response(),
    }
}

async fn handle(
    pool: PgPool,
    auth_state: AuthState,
    graph: PermissionGraphExt,
    req: Request,
) -> Result<Response, AppError> {
    let method = req.method().clone();
    // Capability probe: answered without credentials, reveals nothing.
    if method == Method::OPTIONS {
        return Ok(Response::builder()
            .status(StatusCode::OK)
            .header("DAV", DAV_HEADER)
            .header(header::ALLOW, ALLOW_HEADER)
            .body(Body::empty())
            .expect("static response"));
    }

    // The credential-less first request is how clients learn they must
    // sign in: it is not an attempt and is never counted.
    let Some(auth_header) = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
    else {
        return Ok(unauthorized());
    };
    // access/rate-limit-sign-in — lock checked first, failures counted
    // after: app passwords are random, and calendar apps send parallel
    // authenticated requests that a reservation would refuse.
    let throttle = Throttle::from_request_bits(req.extensions(), req.headers())?;
    let username = app_password_service::basic_username(auth_header);
    if let Err(locked) =
        throttle
            .throttle
            .check(Surface::AppPassword, username.as_deref(), throttle.address)
    {
        return Ok(too_many(locked.retry_after_secs()));
    }
    let Some((caller, email)) =
        app_password_service::identity_for_basic(&pool, &auth_state.hmac_key, auth_header).await?
    else {
        let lockouts = throttle.throttle.record_failure(
            Surface::AppPassword,
            username.as_deref(),
            throttle.address,
        );
        throttle_service::record_lockouts(&pool, lockouts).await;
        return Ok(unauthorized());
    };
    throttle
        .throttle
        .record_success(Surface::AppPassword, username.as_deref());
    let user_id = caller.subject_id;
    let access = Access { caller, graph };
    let language = wording::account_language(&pool, user_id).await;
    let ctx = Ctx {
        pool: &pool,
        access: &access,
        user_id,
        email,
        language,
    };

    let path = req.uri().path().to_string();
    let depth = depth_of(&req);
    let Some(resource) = parse_path(&path, user_id) else {
        return Err(AppError::NotFound("Not found".into()));
    };
    let conditions = Conditions::of(req.headers());
    let limit = if method == Method::PUT {
        MAX_VCARD_BODY
    } else {
        MAX_DAV_BODY
    };
    let body = axum::body::to_bytes(req.into_body(), limit)
        .await
        .map_err(|_| AppError::ValidationError("Request body too large".into()))?;

    match (method.as_str(), &resource) {
        ("PROPFIND", _) => propfind(&ctx, &resource, depth, &body).await,
        ("REPORT", _) => report(&ctx, &resource, &body).await,
        ("GET" | "HEAD", _) => get(&ctx, &resource, &conditions).await,
        ("PUT", Resource::Card(book, name)) => put_card(&ctx, book, name, &conditions, &body).await,
        ("DELETE", Resource::Card(book, name)) => delete_card(&ctx, book, name, &conditions).await,
        _ => {
            // Read-only calendars, and collection-level writes on address
            // books: refuse on what the caller can see, 404 on what they
            // cannot (no existence leak).
            ctx.ensure_exists_for_write(&resource).await?;
            Ok(dav_error(StatusCode::FORBIDDEN, "<d:need-privileges/>"))
        }
    }
}

// ---------------------------------------------------------------------
// Resources
// ---------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
enum Resource {
    Root,
    Principal,
    Home,
    Calendar(String),
    Event(String, Uuid),
    CardHome,
    AddressBook(String),
    Card(String, String),
}

/// The request headers a contact write or read is conditioned on, read
/// before the body consumes the request.
struct Conditions {
    if_match: Option<String>,
    if_none_match: Option<String>,
    accept: Option<String>,
}

impl Conditions {
    fn of(headers: &axum::http::HeaderMap) -> Self {
        let get = |h: header::HeaderName| {
            headers
                .get(h)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        Self {
            if_match: get(header::IF_MATCH),
            if_none_match: get(header::IF_NONE_MATCH),
            accept: get(header::ACCEPT),
        }
    }

    /// `true` when the preconditions allow writing over `current` (the
    /// resource's ETag, `None` when it does not exist yet).
    fn allow(&self, current: Option<&str>) -> bool {
        let matches = |list: &str| {
            list.split(',')
                .map(str::trim)
                .any(|t| t == "*" || Some(t) == current)
        };
        if let Some(im) = &self.if_match
            && (current.is_none() || !matches(im))
        {
            return false;
        }
        if let Some(inm) = &self.if_none_match
            && current.is_some()
            && matches(inm)
        {
            return false;
        }
        true
    }

    fn vcard_version(&self) -> VcardVersion {
        match &self.accept {
            Some(a) if a.contains("version=4.0") || a.contains("version=\"4.0\"") => {
                VcardVersion::V4
            }
            _ => VcardVersion::V3,
        }
    }
}

/// Map a request path (or an href) to a resource of the caller's tree.
/// `None` for anything else, including another user's tree.
fn parse_path(path: &str, user_id: Uuid) -> Option<Resource> {
    let rest = path.strip_prefix("/dav")?;
    if !(rest.is_empty() || rest.starts_with('/')) {
        return None;
    }
    let segs: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
    let is_me = |s: &str| Uuid::parse_str(s).ok() == Some(user_id);
    match segs.as_slice() {
        [] => Some(Resource::Root),
        ["principals", u] if is_me(u) => Some(Resource::Principal),
        ["calendars", u] if is_me(u) => Some(Resource::Home),
        ["calendars", u, cal] if is_me(u) => Some(Resource::Calendar(cal.to_string())),
        ["calendars", u, cal, file] if is_me(u) => {
            let id = Uuid::parse_str(file.strip_suffix(".ics")?).ok()?;
            Some(Resource::Event(cal.to_string(), id))
        }
        ["addressbooks", u] if is_me(u) => Some(Resource::CardHome),
        ["addressbooks", u, book] if is_me(u) => Some(Resource::AddressBook(book.to_string())),
        ["addressbooks", u, book, name] if is_me(u) => {
            Some(Resource::Card(book.to_string(), name.to_string()))
        }
        _ => None,
    }
}

/// An href from a request body: an absolute path or a full URL.
fn href_path(href: &str) -> &str {
    let href = href.trim();
    if let Some(after_scheme) = href.split_once("://").map(|(_, r)| r) {
        return after_scheme
            .find('/')
            .map(|i| &after_scheme[i..])
            .unwrap_or("/");
    }
    href
}

struct Ctx<'a> {
    pool: &'a PgPool,
    access: &'a Access,
    user_id: Uuid,
    email: String,
    /// The account's language: what nobody titled is named in it.
    language: wording::Language,
}

impl Ctx<'_> {
    fn principal_href(&self) -> String {
        format!("/dav/principals/{}/", self.user_id)
    }
    fn home_href(&self) -> String {
        format!("/dav/calendars/{}/", self.user_id)
    }
    fn calendar_href(&self, segment: &str) -> String {
        format!("/dav/calendars/{}/{}/", self.user_id, segment)
    }
    fn event_href(&self, segment: &str, entry_id: Uuid) -> String {
        format!(
            "/dav/calendars/{}/{}/{}.ics",
            self.user_id, segment, entry_id
        )
    }

    /// Every calendar the caller may read.
    async fn calendars(&self) -> Result<Vec<Calendar>, AppError> {
        let collections = caldav_service::candidate_collections(self.pool).await?;
        let readable = self.access.visible(collections, |c| c.id).await;
        Ok(readable
            .iter()
            .flat_map(|c| caldav_service::calendars_of(c, self.language))
            .collect())
    }

    /// The calendar named by `segment`, if the caller may read it.
    async fn calendar(&self, segment: &str) -> Result<Calendar, AppError> {
        let not_found = || AppError::NotFound("Calendar not found".into());
        let cal = caldav_service::calendar_by_segment(self.pool, segment, self.language)
            .await?
            .ok_or_else(not_found)?;
        self.access
            .read(cal.collection.id)
            .await
            .map_err(|_| not_found())?;
        Ok(cal)
    }

    /// The calendar's entries the caller may read.
    async fn visible_entries(&self, cal: &Calendar) -> Result<Vec<BlockRow>, AppError> {
        let entries = caldav_service::entries_of(self.pool, cal).await?;
        Ok(self.access.visible(entries, |e| e.id).await)
    }

    async fn events(&self, cal: &Calendar) -> Result<(Vec<Event>, String), AppError> {
        let entries = self.visible_entries(cal).await?;
        let ctag = caldav_service::ctag(cal, &entries);
        Ok((
            entries
                .iter()
                .filter_map(|e| caldav_service::event_of(cal, e))
                .collect(),
            ctag,
        ))
    }

    /// One event, if its calendar and entry are readable and the entry
    /// has a date in that calendar's column.
    async fn event(&self, segment: &str, entry_id: Uuid) -> Result<(Calendar, Event), AppError> {
        let not_found = || AppError::NotFound("Event not found".into());
        let cal = self.calendar(segment).await?;
        let entry = match blocks::get_block(self.pool, entry_id).await {
            Ok(b) => b,
            Err(AppError::NotFound(_)) => return Err(not_found()),
            Err(e) => return Err(e),
        };
        if entry.parent_id != Some(cal.collection.id)
            || entry.block_type != devotion_shared::models::block::BlockType::Page
        {
            return Err(not_found());
        }
        self.access.read(entry.id).await.map_err(|_| not_found())?;
        let event = caldav_service::event_of(&cal, &entry).ok_or_else(not_found)?;
        Ok((cal, event))
    }

    async fn ensure_exists_for_write(&self, resource: &Resource) -> Result<(), AppError> {
        match resource {
            Resource::Calendar(seg) | Resource::Event(seg, _) => {
                self.calendar(seg).await.map(|_| ())
            }
            Resource::AddressBook(seg) | Resource::Card(seg, _) => {
                self.address_book(seg).await.map(|_| ())
            }
            _ => Ok(()),
        }
    }

    fn card_home_href(&self) -> String {
        format!("/dav/addressbooks/{}/", self.user_id)
    }
    fn address_book_href(&self, segment: &str) -> String {
        format!("/dav/addressbooks/{}/{}/", self.user_id, segment)
    }
    fn card_href(&self, segment: &str, name: &str) -> String {
        format!("/dav/addressbooks/{}/{}/{}", self.user_id, segment, name)
    }

    /// Every address book the caller may read.
    async fn address_books(&self) -> Result<Vec<AddressBook>, AppError> {
        let collections = carddav_service::candidate_collections(self.pool).await?;
        let readable = self.access.visible(collections, |c| c.id).await;
        Ok(readable
            .iter()
            .filter_map(|c| carddav_service::address_book_of(c, self.language))
            .collect())
    }

    /// The address book named by `segment`, if the caller may read it.
    async fn address_book(&self, segment: &str) -> Result<AddressBook, AppError> {
        let not_found = || AppError::NotFound("Address book not found".into());
        let book = carddav_service::address_book_by_segment(self.pool, segment, self.language)
            .await?
            .ok_or_else(not_found)?;
        self.access
            .read(book.collection.id)
            .await
            .map_err(|_| not_found())?;
        Ok(book)
    }

    /// Editor on the database: contacts can be added, edited, deleted.
    async fn can_write(&self, book: &AddressBook) -> bool {
        self.access.write(book.collection.id).await.is_ok()
    }

    /// The address book's entries the caller may read, and its ctag.
    async fn book_entries(&self, book: &AddressBook) -> Result<(Vec<BlockRow>, String), AppError> {
        let entries = carddav_service::entries_of(self.pool, book).await?;
        let visible = self.access.visible(entries, |e| e.id).await;
        let ctag = carddav_service::ctag(book, &visible);
        Ok((visible, ctag))
    }
}

// ---------------------------------------------------------------------
// Properties
// ---------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
struct PropName {
    ns: String,
    local: String,
}

impl PropName {
    fn new(ns: &str, local: &str) -> Self {
        Self {
            ns: ns.to_string(),
            local: local.to_string(),
        }
    }
    fn is(&self, ns: &str, local: &str) -> bool {
        self.ns == ns && self.local == local
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PropRequest {
    AllProp,
    PropName,
    Props(Vec<PropName>),
}

/// What a PROPFIND or REPORT response describes.
enum Node<'a> {
    Root,
    Principal,
    Home,
    Calendar(&'a Calendar, &'a str),
    Event(&'a Event),
    CardHome,
    /// The book, its ctag, whether the caller may write it.
    AddressBook(&'a AddressBook, &'a str, bool),
    Card(&'a Card, bool),
}

impl Node<'_> {
    /// The properties listed by `allprop` / `propname`.
    fn default_props(&self) -> Vec<PropName> {
        let d = |l| PropName::new(NS_DAV, l);
        let c = |l| PropName::new(NS_CALDAV, l);
        let a = |l| PropName::new(NS_CARDDAV, l);
        let mut props = vec![
            d("resourcetype"),
            d("current-user-principal"),
            d("current-user-privilege-set"),
        ];
        match self {
            Node::Root => props.extend([
                d("displayname"),
                c("calendar-home-set"),
                a("addressbook-home-set"),
            ]),
            Node::Principal => props.extend([
                d("displayname"),
                d("principal-URL"),
                c("calendar-home-set"),
                c("calendar-user-address-set"),
                a("addressbook-home-set"),
            ]),
            Node::CardHome => props.extend([d("displayname"), d("owner")]),
            Node::AddressBook(..) => props.extend([
                d("displayname"),
                d("owner"),
                d("supported-report-set"),
                a("supported-address-data"),
                a("max-resource-size"),
                PropName::new(NS_CS, "getctag"),
            ]),
            Node::Card(..) => {
                props.extend([d("getetag"), d("getcontenttype"), d("getcontentlength")])
            }
            Node::Home => props.extend([d("displayname"), d("owner")]),
            Node::Calendar(..) => props.extend([
                d("displayname"),
                d("owner"),
                d("supported-report-set"),
                c("supported-calendar-component-set"),
                PropName::new(NS_CS, "getctag"),
            ]),
            Node::Event(_) => {
                props.extend([d("getetag"), d("getcontenttype"), d("getcontentlength")])
            }
        }
        props
    }
}

/// The value (inner XML) of `prop` on `node`, or `None` when the node
/// has no such property (reported in a 404 propstat).
fn prop_value(ctx: &Ctx<'_>, node: &Node<'_>, prop: &PropName) -> Option<String> {
    let href = |h: String| format!("<d:href>{}</d:href>", xml_escape(&h));
    let dav = prop.ns == NS_DAV;
    let caldav = prop.ns == NS_CALDAV;
    let carddav = prop.ns == NS_CARDDAV;
    const READ_ONLY: &str = "<d:privilege><d:read/></d:privilege><d:privilege><d:read-current-user-privilege-set/></d:privilege>";
    match (node, prop.local.as_str()) {
        // calendar-server/serve-carddav — address books and contacts.
        (Node::AddressBook(..), "resourcetype") if dav => Some("<d:collection/><card:addressbook/>".into()),
        (Node::Card(..), "resourcetype") if dav => Some(String::new()),
        (Node::AddressBook(_, _, true) | Node::Card(_, true), "current-user-privilege-set") if dav => Some(format!(
            "{READ_ONLY}<d:privilege><d:write/></d:privilege><d:privilege><d:write-content/></d:privilege>\
             <d:privilege><d:bind/></d:privilege><d:privilege><d:unbind/></d:privilege>"
        )),
        (Node::CardHome, "displayname") if dav => Some("Contacts".into()),
        (Node::AddressBook(b, ..), "displayname") if dav => Some(xml_escape(&b.display_name)),
        (Node::CardHome | Node::AddressBook(..), "owner") if dav => Some(href(ctx.principal_href())),
        (Node::Root | Node::Principal, "addressbook-home-set") if carddav => Some(href(ctx.card_home_href())),
        (Node::AddressBook(..), "supported-report-set") if dav => Some(
            "<d:supported-report><d:report><card:addressbook-query/></d:report></d:supported-report>\
             <d:supported-report><d:report><card:addressbook-multiget/></d:report></d:supported-report>"
                .into(),
        ),
        (Node::AddressBook(..), "supported-address-data") if carddav => Some(
            "<card:address-data-type content-type=\"text/vcard\" version=\"3.0\"/>\
             <card:address-data-type content-type=\"text/vcard\" version=\"4.0\"/>"
                .into(),
        ),
        (Node::AddressBook(..), "max-resource-size") if carddav => Some(MAX_VCARD_BODY.to_string()),
        (Node::AddressBook(_, ctag, _), "getctag") if prop.ns == NS_CS => Some(xml_escape(ctag)),
        (Node::Card(c, _), "getetag") if dav => Some(xml_escape(&c.etag)),
        (Node::Card(..), "getcontenttype") if dav => Some("text/vcard; charset=utf-8".into()),
        (Node::Card(c, _), "getcontentlength") if dav => Some(c.vcard.len().to_string()),
        (Node::Card(c, _), "address-data") if carddav => Some(xml_escape(&c.vcard).replace('\r', "&#13;")),
        (Node::CardHome, "resourcetype") if dav => Some("<d:collection/>".into()),
        (Node::Root | Node::Home | Node::Principal, "resourcetype") if dav => Some(match node {
            Node::Principal => "<d:principal/>".into(),
            _ => "<d:collection/>".into(),
        }),
        (Node::Calendar(..), "resourcetype") if dav => Some("<d:collection/><c:calendar/>".into()),
        (Node::Event(_), "resourcetype") if dav => Some(String::new()),
        (_, "current-user-principal") if dav => Some(href(ctx.principal_href())),
        (_, "current-user-privilege-set") if dav => Some(READ_ONLY.into()),
        (Node::Root, "displayname") if dav => Some("Devotion".into()),
        (Node::Principal, "displayname") if dav => Some(xml_escape(&ctx.email)),
        (Node::Home, "displayname") if dav => Some("Calendars".into()),
        (Node::Calendar(cal, _), "displayname") if dav => Some(xml_escape(&cal.display_name)),
        (Node::Principal, "principal-URL") if dav => Some(href(ctx.principal_href())),
        (Node::Home | Node::Calendar(..), "owner") if dav => Some(href(ctx.principal_href())),
        (Node::Root | Node::Principal, "calendar-home-set") if caldav => Some(href(ctx.home_href())),
        (Node::Principal, "calendar-user-address-set") if caldav => {
            Some(href(format!("mailto:{}", ctx.email)))
        }
        (Node::Calendar(..), "supported-report-set") if dav => Some(
            "<d:supported-report><d:report><c:calendar-query/></d:report></d:supported-report>\
             <d:supported-report><d:report><c:calendar-multiget/></d:report></d:supported-report>"
                .into(),
        ),
        (Node::Calendar(..), "supported-calendar-component-set") if caldav => {
            Some("<c:comp name=\"VEVENT\"/>".into())
        }
        (Node::Calendar(_, ctag), "getctag") if prop.ns == NS_CS => Some(xml_escape(ctag)),
        (Node::Event(e), "getetag") if dav => Some(xml_escape(&e.etag)),
        (Node::Event(_), "getcontenttype") if dav => {
            Some("text/calendar; charset=utf-8; component=VEVENT".into())
        }
        (Node::Event(e), "getcontentlength") if dav => Some(e.ics.len().to_string()),
        // CR as a character reference, or XML parsers turn the CRLF
        // line endings iCalendar requires into LF.
        (Node::Event(e), "calendar-data") if caldav => Some(xml_escape(&e.ics).replace('\r', "&#13;")),
        _ => None,
    }
}

fn response_for(ctx: &Ctx<'_>, href: &str, node: &Node<'_>, request: &PropRequest) -> String {
    let (names, values_wanted) = match request {
        PropRequest::AllProp => (node.default_props(), true),
        PropRequest::PropName => (node.default_props(), false),
        PropRequest::Props(p) => (p.clone(), true),
    };
    let mut found = String::new();
    let mut missing = String::new();
    for (i, name) in names.iter().enumerate() {
        match prop_value(ctx, node, name) {
            Some(v) if values_wanted => found.push_str(&element(name, i, &v)),
            Some(_) => found.push_str(&element(name, i, "")),
            None => missing.push_str(&element(name, i, "")),
        }
    }
    let mut out = format!("<d:response><d:href>{}</d:href>", xml_escape(href));
    if !found.is_empty() {
        out.push_str(&format!(
            "<d:propstat><d:prop>{found}</d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>"
        ));
    }
    if !missing.is_empty() {
        out.push_str(&format!(
            "<d:propstat><d:prop>{missing}</d:prop><d:status>HTTP/1.1 404 Not Found</d:status></d:propstat>"
        ));
    }
    out.push_str("</d:response>");
    out
}

/// `<prefix:local>value</prefix:local>`, declaring the namespace inline
/// when it is not one of the four the multistatus root declares.
fn element(name: &PropName, i: usize, value: &str) -> String {
    let prefix = match name.ns.as_str() {
        NS_DAV => Some("d"),
        NS_CALDAV => Some("c"),
        NS_CS => Some("cs"),
        NS_CARDDAV => Some("card"),
        _ => None,
    };
    let local = &name.local;
    match prefix {
        Some(p) if value.is_empty() => format!("<{p}:{local}/>"),
        Some(p) => format!("<{p}:{local}>{value}</{p}:{local}>"),
        None => {
            let ns = xml_escape(&name.ns);
            format!("<x{i}:{local} xmlns:x{i}=\"{ns}\">{value}</x{i}:{local}>")
        }
    }
}

fn not_found_response(href: &str) -> String {
    format!(
        "<d:response><d:href>{}</d:href><d:status>HTTP/1.1 404 Not Found</d:status></d:response>",
        xml_escape(href)
    )
}

fn multistatus(responses: &[String]) -> Response {
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<d:multistatus xmlns:d=\"DAV:\" \
         xmlns:c=\"{NS_CALDAV}\" xmlns:cs=\"{NS_CS}\" xmlns:card=\"{NS_CARDDAV}\">{}</d:multistatus>",
        responses.concat()
    );
    Response::builder()
        .status(StatusCode::MULTI_STATUS)
        .header(header::CONTENT_TYPE, "application/xml; charset=utf-8")
        .header("DAV", DAV_HEADER)
        .body(Body::from(body))
        .expect("static response")
}

// ---------------------------------------------------------------------
// Methods
// ---------------------------------------------------------------------

async fn propfind(
    ctx: &Ctx<'_>,
    resource: &Resource,
    depth: u8,
    body: &[u8],
) -> Result<Response, AppError> {
    let parsed = parse_body(body)?;
    let request = parsed.props.clone();
    let mut out = Vec::new();
    match resource {
        Resource::Root => out.push(response_for(ctx, "/dav/", &Node::Root, &request)),
        Resource::Principal => out.push(response_for(
            ctx,
            &ctx.principal_href(),
            &Node::Principal,
            &request,
        )),
        Resource::Home => {
            out.push(response_for(ctx, &ctx.home_href(), &Node::Home, &request));
            if depth > 0 {
                for cal in ctx.calendars().await? {
                    let (_, ctag) = ctx.events(&cal).await?;
                    let node = Node::Calendar(&cal, &ctag);
                    out.push(response_for(
                        ctx,
                        &ctx.calendar_href(&cal.segment),
                        &node,
                        &request,
                    ));
                }
            }
        }
        Resource::Calendar(seg) => {
            let cal = ctx.calendar(seg).await?;
            let (events, ctag) = ctx.events(&cal).await?;
            out.push(response_for(
                ctx,
                &ctx.calendar_href(&cal.segment),
                &Node::Calendar(&cal, &ctag),
                &request,
            ));
            if depth > 0 {
                for e in &events {
                    out.push(response_for(
                        ctx,
                        &ctx.event_href(&cal.segment, e.entry_id),
                        &Node::Event(e),
                        &request,
                    ));
                }
            }
        }
        Resource::Event(seg, id) => {
            let (cal, e) = ctx.event(seg, *id).await?;
            out.push(response_for(
                ctx,
                &ctx.event_href(&cal.segment, e.entry_id),
                &Node::Event(&e),
                &request,
            ));
        }
        Resource::CardHome => {
            out.push(response_for(
                ctx,
                &ctx.card_home_href(),
                &Node::CardHome,
                &request,
            ));
            if depth > 0 {
                for book in ctx.address_books().await? {
                    let (_, ctag) = ctx.book_entries(&book).await?;
                    let node = Node::AddressBook(&book, &ctag, ctx.can_write(&book).await);
                    out.push(response_for(
                        ctx,
                        &ctx.address_book_href(&book.segment),
                        &node,
                        &request,
                    ));
                }
            }
        }
        Resource::AddressBook(seg) => {
            let book = ctx.address_book(seg).await?;
            let writable = ctx.can_write(&book).await;
            let (entries, ctag) = ctx.book_entries(&book).await?;
            let node = Node::AddressBook(&book, &ctag, writable);
            out.push(response_for(
                ctx,
                &ctx.address_book_href(&book.segment),
                &node,
                &request,
            ));
            if depth > 0 {
                for e in &entries {
                    let card = carddav_service::card_of(&book, e, parsed.vcard_version);
                    let href = ctx.card_href(&book.segment, &card.name);
                    out.push(response_for(
                        ctx,
                        &href,
                        &Node::Card(&card, writable),
                        &request,
                    ));
                }
            }
        }
        Resource::Card(seg, name) => {
            let book = ctx.address_book(seg).await?;
            let (entries, _) = ctx.book_entries(&book).await?;
            let entry = carddav_service::find_card(&entries, name)
                .ok_or_else(|| AppError::NotFound("Contact not found".into()))?;
            let card = carddav_service::card_of(&book, entry, parsed.vcard_version);
            let node = Node::Card(&card, ctx.can_write(&book).await);
            out.push(response_for(
                ctx,
                &ctx.card_href(&book.segment, &card.name),
                &node,
                &request,
            ));
        }
    }
    Ok(multistatus(&out))
}

async fn report(ctx: &Ctx<'_>, resource: &Resource, body: &[u8]) -> Result<Response, AppError> {
    let parsed = parse_body(body)?;
    let root = parsed.root.clone().unwrap_or_else(|| PropName::new("", ""));
    let is_card = root.ns == NS_CARDDAV;
    let request = match &parsed.props {
        // A REPORT without <prop> asks for the event (or contact) data.
        PropRequest::AllProp => PropRequest::Props(vec![
            PropName::new(NS_DAV, "getetag"),
            if is_card {
                PropName::new(NS_CARDDAV, "address-data")
            } else {
                PropName::new(NS_CALDAV, "calendar-data")
            },
        ]),
        other => other.clone(),
    };
    if root.is(NS_CARDDAV, "addressbook-multiget") || root.is(NS_CARDDAV, "addressbook-query") {
        return card_report(ctx, resource, &root, &parsed, &request).await;
    }
    if root.is(NS_CALDAV, "calendar-multiget") {
        // Checked first so an unreadable calendar 404s as a whole.
        if let Resource::Calendar(seg) = resource {
            ctx.calendar(seg).await?;
        }
        let mut out = Vec::new();
        for href in &parsed.hrefs {
            let path = href_path(href);
            let found = match parse_path(path, ctx.user_id) {
                Some(Resource::Event(seg, id)) => match ctx.event(&seg, id).await {
                    Ok((cal, e)) => Some((cal, e)),
                    Err(AppError::NotFound(_)) => None,
                    Err(e) => return Err(e),
                },
                _ => None,
            };
            out.push(match found {
                Some((cal, e)) => response_for(
                    ctx,
                    &ctx.event_href(&cal.segment, e.entry_id),
                    &Node::Event(&e),
                    &request,
                ),
                None => not_found_response(href),
            });
        }
        return Ok(multistatus(&out));
    }
    if root.is(NS_CALDAV, "calendar-query") {
        let Resource::Calendar(seg) = resource else {
            ctx.ensure_exists_for_write(resource).await?;
            return Ok(dav_error(StatusCode::FORBIDDEN, "<d:supported-report/>"));
        };
        let cal = ctx.calendar(seg).await?;
        let (events, _) = ctx.events(&cal).await?;
        let (from, to) = parsed.time_range;
        let out: Vec<String> = events
            .iter()
            .filter(|e| e.start.overlaps(from, to))
            .map(|e| {
                response_for(
                    ctx,
                    &ctx.event_href(&cal.segment, e.entry_id),
                    &Node::Event(e),
                    &request,
                )
            })
            .collect();
        return Ok(multistatus(&out));
    }
    // sync-collection and the rest: not offered (not in
    // supported-report-set), so clients fall back to getctag polling.
    ctx.ensure_exists_for_write(resource).await?;
    Ok(dav_error(StatusCode::FORBIDDEN, "<d:supported-report/>"))
}

async fn get(
    ctx: &Ctx<'_>,
    resource: &Resource,
    conditions: &Conditions,
) -> Result<Response, AppError> {
    if let Resource::AddressBook(seg) | Resource::Card(seg, _) = resource {
        let book = ctx.address_book(seg).await?;
        let (entries, ctag) = ctx.book_entries(&book).await?;
        let version = conditions.vcard_version();
        let (body, etag) = match resource {
            Resource::Card(_, name) => {
                let entry = carddav_service::find_card(&entries, name)
                    .ok_or_else(|| AppError::NotFound("Contact not found".into()))?;
                let card = carddav_service::card_of(&book, entry, version);
                (card.vcard, card.etag)
            }
            // The whole book as one .vcf, importable anywhere.
            _ => (
                entries
                    .iter()
                    .map(|e| carddav_service::card_of(&book, e, version).vcard)
                    .collect(),
                ctag,
            ),
        };
        let mut resp = Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/vcard; charset=utf-8")
            .body(Body::from(body))
            .expect("static response");
        if let Ok(tag) = HeaderValue::from_str(&etag) {
            resp.headers_mut().insert(header::ETAG, tag);
        }
        return Ok(resp);
    }
    let (ics, etag) = match resource {
        Resource::Event(seg, id) => {
            let (_, e) = ctx.event(seg, *id).await?;
            (e.ics, Some(e.etag))
        }
        Resource::Calendar(seg) => {
            let cal = ctx.calendar(seg).await?;
            let (events, ctag) = ctx.events(&cal).await?;
            (caldav_service::feed(&cal, &events), Some(ctag))
        }
        _ => {
            return Ok(Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
                .body(Body::from("Devotion CalDAV and CardDAV server. Add this address to your calendar or contacts app.\n"))
                .expect("static response"));
        }
    };
    let mut resp = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/calendar; charset=utf-8")
        .body(Body::from(ics))
        .expect("static response");
    if let Some(tag) = etag.and_then(|t| HeaderValue::from_str(&t).ok()) {
        resp.headers_mut().insert(header::ETAG, tag);
    }
    Ok(resp)
}

async fn card_report(
    ctx: &Ctx<'_>,
    resource: &Resource,
    root: &PropName,
    parsed: &Parsed,
    request: &PropRequest,
) -> Result<Response, AppError> {
    let version = parsed.vcard_version;
    if root.is(NS_CARDDAV, "addressbook-multiget") {
        // Checked first so an unreadable book 404s as a whole.
        if let Resource::AddressBook(seg) = resource {
            ctx.address_book(seg).await?;
        }
        // One book (and its entries) loaded once, however many hrefs.
        let mut loaded: std::collections::HashMap<
            String,
            Option<(AddressBook, Vec<BlockRow>, bool)>,
        > = std::collections::HashMap::new();
        let mut out = Vec::new();
        for href in &parsed.hrefs {
            let Some(Resource::Card(seg, name)) = parse_path(href_path(href), ctx.user_id) else {
                out.push(not_found_response(href));
                continue;
            };
            if !loaded.contains_key(&seg) {
                let book = match ctx.address_book(&seg).await {
                    Ok(book) => {
                        let (entries, _) = ctx.book_entries(&book).await?;
                        let writable = ctx.can_write(&book).await;
                        Some((book, entries, writable))
                    }
                    Err(AppError::NotFound(_)) => None,
                    Err(e) => return Err(e),
                };
                loaded.insert(seg.clone(), book);
            }
            let found =
                loaded
                    .get(&seg)
                    .and_then(Option::as_ref)
                    .and_then(|(book, entries, writable)| {
                        carddav_service::find_card(entries, &name).map(|e| (book, e, *writable))
                    });
            out.push(match found {
                Some((book, entry, writable)) => {
                    let card = carddav_service::card_of(book, entry, version);
                    response_for(
                        ctx,
                        &ctx.card_href(&book.segment, &card.name),
                        &Node::Card(&card, writable),
                        request,
                    )
                }
                None => not_found_response(href),
            });
        }
        return Ok(multistatus(&out));
    }
    // addressbook-query: filters are not evaluated, every contact is
    // returned (apps sync with PROPFIND + multiget; a search on the
    // server side gets a superset and filters locally).
    let Resource::AddressBook(seg) = resource else {
        ctx.ensure_exists_for_write(resource).await?;
        return Ok(dav_error(StatusCode::FORBIDDEN, "<d:supported-report/>"));
    };
    let book = ctx.address_book(seg).await?;
    let writable = ctx.can_write(&book).await;
    let (entries, _) = ctx.book_entries(&book).await?;
    let out: Vec<String> = entries
        .iter()
        .map(|e| {
            let card = carddav_service::card_of(&book, e, version);
            response_for(
                ctx,
                &ctx.card_href(&book.segment, &card.name),
                &Node::Card(&card, writable),
                request,
            )
        })
        .collect();
    Ok(multistatus(&out))
}

/// Map a role refusal to its DAV shape: 403 `need-privileges` when the
/// caller can read the target, 404 (the default path) when not.
fn privilege_error(e: AppError) -> Result<Response, AppError> {
    match e {
        AppError::Forbidden(_) => Ok(dav_error(StatusCode::FORBIDDEN, "<d:need-privileges/>")),
        other => Err(other),
    }
}

/// PUT a contact: create it under the app's resource name, or overwrite
/// the mapped cells of the existing one. No ETag in the answer: what is
/// stored is not byte-for-byte what was sent (unmapped properties are
/// dropped), so the app must fetch it back (RFC 6352 §6.3.2.3).
async fn put_card(
    ctx: &Ctx<'_>,
    seg: &str,
    name: &str,
    conditions: &Conditions,
    body: &[u8],
) -> Result<Response, AppError> {
    let book = ctx.address_book(seg).await?;
    let (entries, _) = ctx.book_entries(&book).await?;
    let existing = carddav_service::find_card(&entries, name);
    let current = existing.map(carddav_service::etag_of);
    // Role before preconditions and parsing: a viewer learns nothing
    // more from a 412 or a 400 than from the 403.
    let target = existing.map(|e| e.id).unwrap_or(book.collection.id);
    if let Err(e) = ctx.access.write(target).await {
        return privilege_error(e);
    }
    if !conditions.allow(current.as_deref()) {
        return Ok(status_only(StatusCode::PRECONDITION_FAILED));
    }
    if existing.is_none() && !carddav_service::valid_name(name) {
        return Ok(dav_error(StatusCode::FORBIDDEN, "<d:need-privileges/>"));
    }
    let parsed = std::str::from_utf8(body)
        .map_err(|_| "not UTF-8".to_string())
        .and_then(carddav_service::parse_vcard);
    let card = match parsed {
        Ok(c) => c,
        Err(_) => {
            return Ok(dav_error(
                StatusCode::FORBIDDEN,
                "<card:valid-address-data/>",
            ));
        }
    };
    match existing {
        Some(entry) => {
            carddav_service::update_card(ctx.pool, &book, entry, &card, ctx.user_id).await?;
            Ok(status_only(StatusCode::NO_CONTENT))
        }
        None => {
            carddav_service::create_card(ctx.pool, &ctx.access.graph, &book, name, &card).await?;
            Ok(status_only(StatusCode::CREATED))
        }
    }
}

/// DELETE a contact: the entry goes to the trash.
async fn delete_card(
    ctx: &Ctx<'_>,
    seg: &str,
    name: &str,
    conditions: &Conditions,
) -> Result<Response, AppError> {
    let book = ctx.address_book(seg).await?;
    let (entries, _) = ctx.book_entries(&book).await?;
    let entry = carddav_service::find_card(&entries, name)
        .ok_or_else(|| AppError::NotFound("Contact not found".into()))?;
    if let Err(e) = ctx.access.write(entry.id).await {
        return privilege_error(e);
    }
    if !conditions.allow(Some(&carddav_service::etag_of(entry))) {
        return Ok(status_only(StatusCode::PRECONDITION_FAILED));
    }
    carddav_service::delete_card(ctx.pool, entry.id).await?;
    Ok(status_only(StatusCode::NO_CONTENT))
}

// ---------------------------------------------------------------------
// Request parsing
// ---------------------------------------------------------------------

fn depth_of(req: &Request) -> u8 {
    match req
        .headers()
        .get("depth")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
    {
        Some("0") => 0,
        // "1", "infinity" and absent: one level is all this tree has
        // below any collection that lists children.
        _ => 1,
    }
}

#[derive(Debug, Default)]
struct ParsedBody {
    root: Option<PropName>,
    props: Option<PropRequest>,
    hrefs: Vec<String>,
    time_range: (Option<DateTime<Utc>>, Option<DateTime<Utc>>),
    vcard_version: Option<VcardVersion>,
}

struct Parsed {
    root: Option<PropName>,
    props: PropRequest,
    hrefs: Vec<String>,
    time_range: (Option<DateTime<Utc>>, Option<DateTime<Utc>>),
    /// `<card:address-data version="4.0"/>`; vCard 3.0 otherwise.
    vcard_version: VcardVersion,
}

/// Parse a PROPFIND / REPORT body. Namespace prefixes vary by client
/// (`D:`, `d:`, default namespace…), so names are resolved, never
/// matched on their prefix. An empty body means `allprop`.
fn parse_body(body: &[u8]) -> Result<Parsed, AppError> {
    let bad = |_| AppError::ValidationError("Malformed XML body".into());
    let mut out = ParsedBody::default();
    let mut props: Vec<PropName> = Vec::new();
    let mut saw_prop = false;
    if !body.iter().all(u8::is_ascii_whitespace) {
        let mut reader = NsReader::from_reader(body);
        reader.config_mut().trim_text(true);
        let mut stack: Vec<PropName> = Vec::new();
        let mut current_href: Option<String> = None;
        loop {
            let (res, ev) = reader.read_resolved_event().map_err(bad)?;
            let ns = match res {
                ResolveResult::Bound(Namespace(n)) => String::from_utf8_lossy(n).into_owned(),
                _ => String::new(),
            };
            match ev {
                XmlEvent::Start(ref e) | XmlEvent::Empty(ref e) => {
                    let name = PropName {
                        ns,
                        local: String::from_utf8_lossy(e.local_name().as_ref()).into_owned(),
                    };
                    let depth = stack.len();
                    if depth == 0 {
                        out.root = Some(name.clone());
                    } else if depth == 1 && name.is(NS_DAV, "allprop") {
                        out.props = Some(PropRequest::AllProp);
                    } else if depth == 1 && name.is(NS_DAV, "propname") {
                        out.props = Some(PropRequest::PropName);
                    } else if depth == 1 && name.is(NS_DAV, "prop") {
                        saw_prop = true;
                    } else if depth == 2 && stack[1].is(NS_DAV, "prop") {
                        props.push(name.clone());
                    } else if depth == 1 && name.is(NS_DAV, "href") {
                        current_href = Some(String::new());
                    }
                    if name.is(NS_CARDDAV, "address-data") {
                        for attr in e.attributes().flatten() {
                            if attr.key.local_name().as_ref() == b"version" {
                                out.vcard_version = Some(if attr.value.as_ref() == b"4.0" {
                                    VcardVersion::V4
                                } else {
                                    VcardVersion::V3
                                });
                            }
                        }
                    }
                    if name.is(NS_CALDAV, "time-range") {
                        for attr in e.attributes().flatten() {
                            let key = attr.key.local_name();
                            let value = attr
                                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                                .map_err(|_| {
                                AppError::ValidationError("Malformed XML body".into())
                            })?;
                            match key.as_ref() {
                                b"start" => {
                                    out.time_range.0 = caldav_service::parse_ical_utc(&value)
                                }
                                b"end" => out.time_range.1 = caldav_service::parse_ical_utc(&value),
                                _ => {}
                            }
                        }
                    }
                    let is_empty = matches!(ev, XmlEvent::Empty(_));
                    if is_empty {
                        if let Some(h) = current_href.take().filter(|_| depth == 1) {
                            out.hrefs.push(h);
                        }
                    } else {
                        stack.push(name);
                    }
                }
                XmlEvent::End(_) => {
                    if let Some(top) = stack.pop()
                        && stack.len() == 1
                        && top.is(NS_DAV, "href")
                        && let Some(h) = current_href.take()
                    {
                        out.hrefs.push(h);
                    }
                }
                XmlEvent::Text(t) => {
                    if let Some(h) = current_href.as_mut() {
                        h.push_str(
                            &t.decode().map_err(|_| {
                                AppError::ValidationError("Malformed XML body".into())
                            })?,
                        );
                    }
                }
                XmlEvent::GeneralRef(r) => {
                    if let Some(h) = current_href.as_mut() {
                        let c = if r.is_char_ref() {
                            r.resolve_char_ref().ok().flatten()
                        } else {
                            let name: &[u8] = &r;
                            match name {
                                b"amp" => Some('&'),
                                b"lt" => Some('<'),
                                b"gt" => Some('>'),
                                b"quot" => Some('"'),
                                b"apos" => Some('\''),
                                _ => None,
                            }
                        };
                        if let Some(c) = c {
                            h.push(c);
                        }
                    }
                }
                XmlEvent::Eof => break,
                _ => {}
            }
        }
    }
    let props = if saw_prop {
        PropRequest::Props(props)
    } else {
        out.props.unwrap_or(PropRequest::AllProp)
    };
    Ok(Parsed {
        root: out.root,
        props,
        hrefs: out.hrefs,
        time_range: out.time_range,
        vcard_version: out.vcard_version.unwrap_or(VcardVersion::V3),
    })
}

// ---------------------------------------------------------------------
// Small responses
// ---------------------------------------------------------------------

fn unauthorized() -> Response {
    Response::builder()
        .status(StatusCode::UNAUTHORIZED)
        .header(
            header::WWW_AUTHENTICATE,
            "Basic realm=\"Devotion\", charset=\"UTF-8\"",
        )
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from(
            "Sign in with your account email and an app password created in Devotion.\n",
        ))
        .expect("static response")
}

fn too_many(retry_after_secs: u64) -> Response {
    Response::builder()
        .status(StatusCode::TOO_MANY_REQUESTS)
        .header(header::RETRY_AFTER, retry_after_secs.to_string())
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from("Too many failed sign-ins. Try again later.\n"))
        .expect("static response")
}

fn status_only(status: StatusCode) -> Response {
    Response::builder()
        .status(status)
        .body(Body::empty())
        .expect("static response")
}

fn dav_error(status: StatusCode, condition: &str) -> Response {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/xml; charset=utf-8")
        .body(Body::from(format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<d:error xmlns:d=\"DAV:\" \
             xmlns:card=\"{NS_CARDDAV}\">{condition}</d:error>"
        )))
        .expect("static response")
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_path_only_serves_the_callers_tree() {
        let me = Uuid::new_v4();
        let other = Uuid::new_v4();
        assert_eq!(parse_path("/dav", me), Some(Resource::Root));
        assert_eq!(parse_path("/dav/", me), Some(Resource::Root));
        assert_eq!(
            parse_path(&format!("/dav/principals/{me}/"), me),
            Some(Resource::Principal)
        );
        assert_eq!(parse_path(&format!("/dav/calendars/{other}/"), me), None);
        assert_eq!(parse_path("/davx", me), None);
        let id = Uuid::new_v4();
        assert_eq!(
            parse_path(&format!("/dav/calendars/{me}/seg/{id}.ics"), me),
            Some(Resource::Event("seg".into(), id))
        );
        assert_eq!(
            parse_path(&format!("/dav/calendars/{me}/seg/{id}"), me),
            None
        );
    }

    #[test]
    fn href_path_strips_scheme_and_host() {
        assert_eq!(href_path("https://h.example:8443/dav/x/"), "/dav/x/");
        assert_eq!(href_path(" /dav/x/ "), "/dav/x/");
    }

    #[test]
    fn parse_body_resolves_prefixes() {
        let body = br#"<?xml version="1.0"?>
            <A:propfind xmlns:A="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
              <A:prop><A:displayname/><C:calendar-home-set/><X:odd xmlns:X="urn:x"/></A:prop>
            </A:propfind>"#;
        let p = parse_body(body).unwrap();
        assert!(p.root.unwrap().is(NS_DAV, "propfind"));
        assert_eq!(
            p.props,
            PropRequest::Props(vec![
                PropName::new(NS_DAV, "displayname"),
                PropName::new(NS_CALDAV, "calendar-home-set"),
                PropName::new("urn:x", "odd"),
            ])
        );
    }

    #[test]
    fn parse_body_reads_multiget_hrefs_and_time_range() {
        let body = br#"<c:calendar-multiget xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
              <d:prop><d:getetag/><c:calendar-data/></d:prop>
              <d:href>/dav/a.ics</d:href><d:href>/dav/b&amp;c.ics</d:href>
            </c:calendar-multiget>"#;
        let p = parse_body(body).unwrap();
        assert_eq!(
            p.hrefs,
            vec!["/dav/a.ics".to_string(), "/dav/b&c.ics".to_string()]
        );

        let q = br#"<C:calendar-query xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
              <D:prop><D:getetag/></D:prop>
              <C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VEVENT">
                <C:time-range start="20260101T000000Z" end="20260201T000000Z"/>
              </C:comp-filter></C:comp-filter></C:filter>
            </C:calendar-query>"#;
        let p = parse_body(q).unwrap();
        assert!(p.time_range.0.is_some() && p.time_range.1.is_some());
        assert!(p.hrefs.is_empty());
    }

    #[test]
    fn empty_body_is_allprop_and_garbage_is_rejected() {
        assert_eq!(parse_body(b"").unwrap().props, PropRequest::AllProp);
        assert!(parse_body(b"<a><b></a>").is_err());
    }
}
