//! access/enforce-encryption-tiers — the installed app's own address,
//! `devotion://open/<kind>/<id>`, so the browser's "Ouvrir dans
//! l'application" (on a YubiKey field) opens the same page here.
//!
//! Any web page can fire this link, so it is treated as hostile input:
//! - it carries a page and nothing else: no server origin (a site could
//!   re-point the app at another server), no query, no action;
//! - the handler only navigates: it files the validated in-app path and
//!   pokes the webview with a constant event; the webview pulls the path
//!   back through `app_link_take` and hands it to its router. Nothing is
//!   shown, unlocked or written; sign-in and permissions apply as usual;
//! - the front only ever reads the validated path: the plugin's own
//!   commands are not granted (no `deep-link:*` permission). The plugin
//!   still broadcasts the raw URLs as the `deep-link://new-url` event,
//!   which nothing in the front listens to; never start listening to it.
//!
//! The front re-checks the path with the same rule
//! (`front/src/lib/appLink.ts`).

use std::sync::Mutex;

use tauri::{AppHandle, Manager, Runtime, Url};

/// The scheme declared in `tauri.conf.json` (`plugins.deep-link`).
pub const SCHEME: &str = "devotion";

/// The only host: `devotion://open/...`.
const HOST: &str = "open";

/// The router's page kinds a link may open (`front/src/App.tsx`).
const KINDS: &[&str] = &["page", "database", "dashboard", "view"];

/// Dispatched in the main webview when a path is waiting. Constant on
/// purpose: nothing from the URL is ever evaluated as script.
const NOTIFY_SCRIPT: &str = "window.dispatchEvent(new Event('devotion:app-link'))";

/// The in-app path (`/page/<uuid>`) a link asks for, or None for
/// anything that is not exactly `devotion://open/<kind>/<uuid>`.
pub fn route_for(url: &Url) -> Option<String> {
    if url.scheme() != SCHEME
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.host_str() != Some(HOST)
    {
        return None;
    }
    let rest = url.path().strip_prefix('/')?;
    let (kind, id) = rest.split_once('/')?;
    if !KINDS.contains(&kind) || !is_uuid(id) {
        return None;
    }
    Some(format!("/{kind}/{}", id.to_ascii_lowercase()))
}

/// Canonical hyphenated form only (8-4-4-4-12 hex digits): no braces,
/// no `urn:uuid:`, no percent-encoding, no extra segment.
fn is_uuid(id: &str) -> bool {
    let bytes = id.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => *b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// The last validated path, waiting for the webview to take it. One
/// slot: a newer link replaces an older one that was never opened.
#[derive(Default)]
pub struct AppLinkInbox(Mutex<Option<String>>);

impl AppLinkInbox {
    pub fn put(&self, route: String) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(route);
    }

    pub fn take(&self) -> Option<String> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

/// Links the system handed the app (at launch or while running): keep
/// the last valid one, bring the window forward and tell the webview.
/// Invalid links are dropped without a trace beyond a log line.
pub fn receive<R: Runtime>(app: &AppHandle<R>, urls: &[Url]) {
    let Some(route) = urls.iter().rev().find_map(route_for) else {
        if !urls.is_empty() {
            log::warn!("[app-link] ignored a link that is not a page address");
        }
        return;
    };
    app.state::<AppLinkInbox>().put(route);
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    #[cfg(desktop)]
    {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    // Lost if the page is not loaded yet: it pulls on start anyway.
    let _ = window.eval(NOTIFY_SCRIPT);
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0b5c3f2e-8d1a-4c6e-9f00-1a2b3c4d5e6f";

    fn route(s: &str) -> Option<String> {
        route_for(&Url::parse(s).expect("parses"))
    }

    #[test]
    fn opens_each_page_kind() {
        for kind in KINDS {
            assert_eq!(
                route(&format!("devotion://open/{kind}/{ID}")),
                Some(format!("/{kind}/{ID}"))
            );
        }
    }

    #[test]
    fn lowercases_the_id() {
        let upper = ID.to_ascii_uppercase();
        assert_eq!(
            route(&format!("devotion://open/page/{upper}")),
            Some(format!("/page/{ID}"))
        );
    }

    #[test]
    fn refuses_anything_but_a_bare_page_address() {
        for bad in [
            // another scheme or host
            format!("https://open/page/{ID}"),
            format!("devotion://page/{ID}"),
            format!("devotion://OPEN/page/{ID}"),
            format!("devotion:open/page/{ID}"),
            format!("devotion:///open/page/{ID}"),
            // a kind the link may not open
            format!("devotion://open/settings/{ID}"),
            format!("devotion://open/share/{ID}"),
            format!("devotion://open/Page/{ID}"),
            // extra parts
            format!("devotion://open/page/{ID}?unlock=1"),
            format!("devotion://open/page/{ID}#show"),
            format!("devotion://open/page/{ID}/"),
            format!("devotion://open/page/{ID}/edit"),
            format!("devotion://user@open/page/{ID}"),
            format!("devotion://user:pw@open/page/{ID}"),
            format!("devotion://open:8080/page/{ID}"),
            format!("devotion://open/page/../settings/{ID}"),
            // not a canonical id
            "devotion://open/page/".to_string(),
            "devotion://open/page".to_string(),
            "devotion://open".to_string(),
            "devotion://open/page/not-an-id".to_string(),
            format!("devotion://open/page/{{{ID}}}"),
            format!("devotion://open/page/%30{}", &ID[1..]),
            format!("devotion://open/page/{}", ID.replace('-', "")),
            format!("devotion://open/page/{}g", &ID[..35]),
            format!("devotion://open/page/{ID}0"),
        ] {
            assert_eq!(route(&bad), None, "{bad} must be refused");
        }
    }

    #[test]
    fn the_inbox_hands_a_path_out_once() {
        let inbox = AppLinkInbox::default();
        assert_eq!(inbox.take(), None);
        inbox.put("/page/a".into());
        inbox.put("/page/b".into());
        assert_eq!(inbox.take(), Some("/page/b".into()));
        assert_eq!(inbox.take(), None);
    }
}
