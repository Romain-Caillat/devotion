//! platform/translate-the-interface — the few words the server writes
//! into data itself (a copy's suffix, a copied view's name), in the
//! language of the account doing it.
//!
//! Only data lives here. Refusals and failures are never translated on
//! the server: they carry a code and the interface says them (see
//! MEMORY.md, "Error codes"). A title the server has nothing to say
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
    let Ok(mut conn) = pool.acquire().await else { return Language::Fr };
    match auth::user_public(&mut conn, user_id).await {
        Ok(Some(user)) if user.language.as_deref() == Some("en") => Language::En,
        _ => Language::Fr,
    }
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
