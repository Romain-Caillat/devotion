//! platform/translate-the-interface — the few words the server writes
//! into data itself (a copy's suffix, a copied view's name), in the
//! language of the account doing it.
//!
//! Only data lives here. Refusals and failures are never translated on
//! the server: they carry a code and the interface says them (see
//! docs/platform/server/error-codes.md). A title the server has nothing to say
//! about stays empty, and each reader's interface shows its own
//! "Untitled".

use devotion_shared::models::view::ViewType;
use sqlx::PgPool;
use uuid::Uuid;

use crate::services::auth;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Fr,
    En,
}

/// The account's interface language; French, the household's, when the
/// account never chose or cannot be read.
pub async fn account_language(pool: &PgPool, user_id: Uuid) -> Language {
    let Ok(mut conn) = pool.acquire().await else {
        return Language::Fr;
    };
    match auth::user_public(&mut conn, user_id).await {
        Ok(Some(user)) if user.language.as_deref() == Some("en") => Language::En,
        _ => Language::Fr,
    }
}

/// What a reader with no interface of its own (a calendar or contacts
/// app, an exported file) sees for a block nobody titled. The
/// interface says the same in its own catalogs.
pub fn untitled(lang: Language, kind: Untitled) -> &'static str {
    match (lang, kind) {
        (Language::Fr, Untitled::Page) => "Sans titre",
        (Language::Fr, Untitled::Database) => "Base sans titre",
        (Language::Fr, Untitled::Dashboard) => "Tableau de bord sans titre",
        (Language::Fr, Untitled::View) => "Vue sans titre",
        (Language::En, Untitled::Page) => "Untitled",
        (Language::En, Untitled::Database) => "Untitled database",
        (Language::En, Untitled::Dashboard) => "Untitled dashboard",
        (Language::En, Untitled::View) => "Untitled view",
    }
}

/// The kind of block an untitled fallback names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Untitled {
    Page,
    Database,
    Dashboard,
    View,
}

/// A duplicated page's title: the original's, or the untitled word,
/// followed by the copy suffix, clipped to the title limit.
pub fn page_copy_title(lang: Language, original: Option<&str>, max_chars: usize) -> String {
    let base = original
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .unwrap_or(untitled(lang, Untitled::Page));
    let suffix = page_copy_suffix(lang);
    let keep = max_chars.saturating_sub(suffix.chars().count());
    let clipped: String = base.chars().take(keep).collect();
    format!("{}{suffix}", clipped.trim_end())
}

/// Appended to a duplicated page's title.
pub fn page_copy_suffix(lang: Language) -> &'static str {
    match lang {
        Language::Fr => " (copie)",
        Language::En => " (Copy)",
    }
}

/// Appended to a duplicated view's name.
pub fn view_copy_suffix(lang: Language) -> &'static str {
    match lang {
        Language::Fr => " (copie)",
        Language::En => " (copy)",
    }
}

/// A presentation's name, for a copied view whose source kept the
/// default name (the interface shows that one in the reader's language).
pub fn view_type_label(lang: Language, t: ViewType) -> &'static str {
    match (lang, t) {
        (Language::Fr, ViewType::Table) => "Tableau",
        (Language::Fr, ViewType::Kanban) => "Kanban",
        (Language::Fr, ViewType::Calendar) => "Calendrier",
        (Language::Fr, ViewType::Gallery) => "Galerie",
        (Language::Fr, ViewType::Timeline) => "Chronologie",
        (Language::En, ViewType::Table) => "Table",
        (Language::En, ViewType::Kanban) => "Kanban",
        (Language::En, ViewType::Calendar) => "Calendar",
        (Language::En, ViewType::Gallery) => "Gallery",
        (Language::En, ViewType::Timeline) => "Timeline",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_untitled_page_copy_is_named_in_the_copier_language() {
        assert_eq!(
            page_copy_title(Language::Fr, None, 512),
            "Sans titre (copie)"
        );
        assert_eq!(
            page_copy_title(Language::En, Some("  "), 512),
            "Untitled (Copy)"
        );
        assert_eq!(
            page_copy_title(Language::Fr, Some("Budget"), 512),
            "Budget (copie)"
        );
    }

    #[test]
    fn a_long_title_copy_still_fits_the_limit() {
        let long = "a".repeat(512);
        let copy = page_copy_title(Language::Fr, Some(&long), 512);
        assert_eq!(copy.chars().count(), 512);
        assert!(copy.ends_with(" (copie)"));
    }
}
