//! calendar-server/serve-carddav — people databases as address books.
//!
//! # Which databases are address books
//!
//! Calendars pick databases by column *type* (a Date column). There is
//! no Email or Phone column type, so address books pick them by column
//! *name*: a database is an address book when it has a **Text** column
//! named like an email or a phone number (see `EMAIL_ALIASES`,
//! `PHONE_ALIASES`; case, accents and punctuation ignored, so "E-mail",
//! "Téléphone mobile" and "Email pro" all count). One address book per
//! database, one contact per entry.
//!
//! # What a contact carries
//!
//! | vCard  | Devotion                                              |
//! |--------|-------------------------------------------------------|
//! | FN     | entry title                                           |
//! | N      | "First name" / "Last name" columns, else split title  |
//! | EMAIL  | every email-named Text column, in schema order        |
//! | TEL    | every phone-named Text column                         |
//! | ADR    | every address-named Text column (street component)    |
//! | BDAY   | a Date column named Birthday / Anniversaire           |
//! | NOTE   | a Text column named Note(s)                           |
//! | UID    | the UID the app sent, else `urn:uuid:{entry id}`      |
//! | REV    | entry `updated_at`                                    |
//!
//! Nothing else leaves the server (no other cell, no relation, no
//! computed column), and nothing else is kept from an app's PUT: a photo
//! or an organisation typed on the phone is dropped.
//!
//! # Writes
//!
//! A PUT maps the vCard onto the *mapped columns only*: a mapped column
//! whose property is absent is cleared, every other cell is left alone
//! (strip-then-merge through `collection_service::update_entry_values`).
//! Creation goes through `collection_service::create_entry_with`, the
//! title through `block_service::update_block_properties`, deletion
//! through `block_service::delete_block` (to the trash). Access checks
//! happen in `api::dav`.
//!
//! # Resource names
//!
//! Contacts apps choose the file name of a new contact
//! (`ABCD-1234.vcf`) and expect to find it again under exactly that
//! name. It is stored in the entry's `dav` property (`{name, uid}`),
//! written with the entry itself; entries created in Devotion are
//! `{entry id}.vcf`. `card_name` is the one rule every method resolves
//! through. The generic PATCH refuses the `dav` key and duplicating a
//! page drops it.

use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use devotion_shared::models::property::{Property, PropertyType};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::blocks::{self, BlockRow};
use crate::error::AppError;
use crate::services::block_service;
use crate::services::caldav_service::{escape_text, fold_line, title_of};
use crate::services::collection_service;
use crate::services::permission_service::PermissionGraph;
use crate::services::protected_value;
use crate::services::wording::{self, Language, Untitled};

/// Normalised column names (see `normalize`). Email and phone accept a
/// suffix ("email pro", "telephone mobile"); the others match exactly.
const EMAIL_ALIASES: &[&str] = &[
    "email",
    "e mail",
    "mail",
    "courriel",
    "adresse email",
    "adresse e mail",
    "adresse mail",
];
const PHONE_ALIASES: &[&str] = &[
    "phone",
    "telephone",
    "tel",
    "mobile",
    "portable",
    "cell",
    "cellphone",
    "gsm",
];
const ADDRESS_ALIASES: &[&str] = &["address", "adresse", "postal address", "adresse postale"];
const BIRTHDAY_ALIASES: &[&str] = &[
    "birthday",
    "birth date",
    "birthdate",
    "date of birth",
    "anniversaire",
    "date de naissance",
    "naissance",
];
const NOTE_ALIASES: &[&str] = &[
    "note",
    "notes",
    "comment",
    "comments",
    "commentaire",
    "commentaires",
];
const FIRST_NAME_ALIASES: &[&str] = &["first name", "firstname", "given name", "prenom"];
const LAST_NAME_ALIASES: &[&str] = &[
    "last name",
    "lastname",
    "family name",
    "surname",
    "nom",
    "nom de famille",
];

const MAX_NAME_BYTES: usize = 255;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VcardVersion {
    V3,
    V4,
}

/// The mapped columns of a people database, by role.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Columns {
    pub emails: Vec<String>,
    pub phones: Vec<String>,
    pub addresses: Vec<String>,
    pub birthday: Option<String>,
    pub note: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AddressBook {
    pub collection: BlockRow,
    pub columns: Columns,
    /// URL segment: the database id.
    pub segment: String,
    pub display_name: String,
    /// The reading account's language, for what nobody titled.
    pub language: Language,
}

#[derive(Debug, Clone)]
pub struct Card {
    /// The resource name (`{name}` in `…/{book}/{name}`).
    pub name: String,
    pub etag: String,
    pub vcard: String,
}

/// Lowercase, accents folded, punctuation as single spaces.
fn normalize(name: &str) -> String {
    let folded: String = name
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect();
    folded.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn matches_prefix(name: &str, aliases: &[&str]) -> bool {
    aliases.iter().any(|a| {
        name == *a
            || name
                .strip_prefix(a)
                .is_some_and(|rest| rest.starts_with(' '))
    })
}

fn matches_exact(name: &str, aliases: &[&str]) -> bool {
    aliases.contains(&name)
}

/// The mapped columns of a database, or `None` when it is not a people
/// database (no email- or phone-named Text column).
pub fn columns_of(collection: &BlockRow) -> Option<Columns> {
    let schema = collection.properties.get("schema")?;
    let props: Vec<Property> = serde_json::from_value(schema.clone()).ok()?;
    let mut c = Columns::default();
    for p in props {
        let n = normalize(&p.name);
        match p.property_type {
            PropertyType::Text => {
                // Email before address: "Adresse email" is an email.
                if matches_prefix(&n, EMAIL_ALIASES) {
                    c.emails.push(p.name);
                } else if matches_prefix(&n, PHONE_ALIASES) {
                    c.phones.push(p.name);
                } else if matches_prefix(&n, ADDRESS_ALIASES) {
                    c.addresses.push(p.name);
                } else if matches_exact(&n, NOTE_ALIASES) {
                    c.note.get_or_insert(p.name);
                } else if matches_exact(&n, FIRST_NAME_ALIASES) {
                    c.first_name.get_or_insert(p.name);
                } else if matches_exact(&n, LAST_NAME_ALIASES) {
                    c.last_name.get_or_insert(p.name);
                }
            }
            PropertyType::Date if matches_exact(&n, BIRTHDAY_ALIASES) => {
                c.birthday.get_or_insert(p.name);
            }
            _ => {}
        }
    }
    (!c.emails.is_empty() || !c.phones.is_empty()).then_some(c)
}

pub fn address_book_of(collection: &BlockRow, language: Language) -> Option<AddressBook> {
    let columns = columns_of(collection)?;
    Some(AddressBook {
        segment: collection.id.to_string(),
        display_name: title_of(collection, wording::untitled(language, Untitled::Database)),
        language,
        collection: collection.clone(),
        columns,
    })
}

/// Databases that have at least one Text column (alive only); the
/// caller keeps the people databases it may read.
pub async fn candidate_collections(pool: &PgPool) -> Result<Vec<BlockRow>, AppError> {
    blocks::list_blocks_with_properties_containing(
        pool,
        "collection",
        serde_json::json!({ "schema": [{ "type": "text" }] }),
    )
    .await
}

/// The address book a URL segment names, if the database exists, is
/// alive and is a people database. Access is checked by the caller.
pub async fn address_book_by_segment(
    pool: &PgPool,
    segment: &str,
    language: Language,
) -> Result<Option<AddressBook>, AppError> {
    let Ok(id) = Uuid::parse_str(segment) else {
        return Ok(None);
    };
    let collection = match blocks::get_block(pool, id).await {
        Ok(b) => b,
        Err(AppError::NotFound(_)) => return Ok(None),
        Err(e) => return Err(e),
    };
    if collection.block_type != devotion_shared::models::block::BlockType::Collection {
        return Ok(None);
    }
    Ok(address_book_of(&collection, language))
}

/// The database's entries (alive pages under it). The caller filters
/// them by access.
pub async fn entries_of(pool: &PgPool, book: &AddressBook) -> Result<Vec<BlockRow>, AppError> {
    blocks::list_children_pages(pool, book.collection.id).await
}

fn dav_field<'a>(entry: &'a BlockRow, key: &str) -> Option<&'a str> {
    entry.properties.get("dav")?.get(key)?.as_str()
}

/// An entry's resource name: the one the app chose, else `{id}.vcf`.
pub fn card_name(entry: &BlockRow) -> String {
    dav_field(entry, "name")
        .map(str::to_string)
        .unwrap_or_else(|| format!("{}.vcf", entry.id))
}

/// A resource name an app may create: one non-empty path segment.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_BYTES
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.chars().any(char::is_control)
}

/// `%XX` decoding, so a name compares equal however an app encoded it
/// in a path or a multiget href.
pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && bytes[i + 1].is_ascii_hexdigit()
            && bytes[i + 2].is_ascii_hexdigit()
        {
            let hex = |b: u8| (b as char).to_digit(16).unwrap_or(0) as u8;
            out.push(hex(bytes[i + 1]) * 16 + hex(bytes[i + 2]));
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The entry named `name` among `entries`. Two entries can only share a
/// name after one was moved in from another address book: the oldest
/// wins, so the answer never flips between requests.
pub fn find_card<'a>(entries: &'a [BlockRow], name: &str) -> Option<&'a BlockRow> {
    let wanted = percent_decode(name);
    entries
        .iter()
        .filter(|e| percent_decode(&card_name(e)) == wanted)
        .min_by_key(|e| (e.created_at, e.id))
}

/// Changes whenever the address book's content (for this reader)
/// changes: the database itself or any visible entry, added or removed.
pub fn ctag(book: &AddressBook, visible_entries: &[BlockRow]) -> String {
    let mut ids: Vec<(Uuid, i64)> = visible_entries.iter().map(|e| (e.id, e.version)).collect();
    ids.sort();
    let mut hasher = Sha256::new();
    hasher.update(b"carddav");
    hasher.update(book.segment.as_bytes());
    hasher.update(book.collection.version.to_le_bytes());
    for (id, version) in ids {
        hasher.update(id.as_bytes());
        hasher.update(version.to_le_bytes());
    }
    let digest = hasher.finalize();
    format!(
        "\"{}\"",
        digest[..16]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    )
}

pub fn etag_of(entry: &BlockRow) -> String {
    format!("\"{}\"", entry.version)
}

fn cell<'a>(entry: &'a BlockRow, column: &str) -> Option<&'a str> {
    entry
        .properties
        .get("values")?
        .get(column)
        // A protected cell shows its clear preview, or nothing.
        .and_then(protected_value::cleartext)?
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn birthday_of(entry: &BlockRow, column: &str) -> Option<NaiveDate> {
    let s = cell(entry, column)?;
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|t| t.with_timezone(&Utc).date_naive())
}

/// "Jean-Marc Dupont" → ("Jean-Marc", "Dupont"); one word is a family
/// name, which is how address books sort.
fn split_title(title: &str) -> (String, String) {
    match title.trim().rsplit_once(char::is_whitespace) {
        Some((given, family)) => (given.trim().to_string(), family.to_string()),
        None => (String::new(), title.trim().to_string()),
    }
}

fn ical_utc(t: DateTime<Utc>) -> String {
    t.format("%Y%m%dT%H%M%SZ").to_string()
}

/// The vCard of one entry.
pub fn card_of(book: &AddressBook, entry: &BlockRow, version: VcardVersion) -> Card {
    let cols = &book.columns;
    let title = title_of(entry, wording::untitled(book.language, Untitled::Page));
    let v3 = version == VcardVersion::V3;
    let mut lines = vec![
        "BEGIN:VCARD".to_string(),
        format!("VERSION:{}", if v3 { "3.0" } else { "4.0" }),
        "PRODID:-//Devotion//CardDAV//EN".to_string(),
    ];
    let uid = match dav_field(entry, "uid") {
        Some(u) => u.chars().filter(|c| !c.is_control()).collect(),
        // One UID whatever the version asked: phones de-duplicate by it.
        None => format!("urn:uuid:{}", entry.id),
    };
    lines.push(format!("UID:{uid}"));
    lines.push(format!("FN:{}", escape_text(&title)));
    let (given, family) = if cols.first_name.is_some() || cols.last_name.is_some() {
        let g = cols
            .first_name
            .as_deref()
            .and_then(|c| cell(entry, c))
            .unwrap_or("");
        let f = cols
            .last_name
            .as_deref()
            .and_then(|c| cell(entry, c))
            .unwrap_or("");
        if g.is_empty() && f.is_empty() {
            split_title(&title)
        } else {
            (g.to_string(), f.to_string())
        }
    } else {
        split_title(&title)
    };
    lines.push(format!(
        "N:{};{};;;",
        escape_text(&family),
        escape_text(&given)
    ));
    for c in &cols.emails {
        if let Some(v) = cell(entry, c) {
            let kind = if v3 { ";TYPE=INTERNET" } else { "" };
            lines.push(format!("EMAIL{kind}:{}", escape_text(v)));
        }
    }
    for c in &cols.phones {
        if let Some(v) = cell(entry, c) {
            lines.push(format!("TEL:{}", escape_text(v)));
        }
    }
    for c in &cols.addresses {
        if let Some(v) = cell(entry, c) {
            lines.push(format!("ADR:;;{};;;;", escape_text(v)));
        }
    }
    if let Some(d) = cols.birthday.as_deref().and_then(|c| birthday_of(entry, c)) {
        let fmt = if v3 { "%Y-%m-%d" } else { "%Y%m%d" };
        lines.push(format!("BDAY:{}", d.format(fmt)));
    }
    if let Some(v) = cols.note.as_deref().and_then(|c| cell(entry, c)) {
        lines.push(format!("NOTE:{}", escape_text(v)));
    }
    lines.push(format!("REV:{}", ical_utc(entry.updated_at)));
    lines.push("END:VCARD".to_string());
    Card {
        name: card_name(entry),
        etag: etag_of(entry),
        vcard: lines.iter().map(|l| fold_line(l)).collect(),
    }
}

// ---------------------------------------------------------------------
// Parsing what an app sends
// ---------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Birthday {
    Absent,
    Date(NaiveDate),
    /// A birthday without a year (`--0501`, Apple's `X-APPLE-OMIT-YEAR`):
    /// a Date cell cannot hold it, so the stored one is left untouched.
    Unrepresentable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedCard {
    pub full_name: Option<String>,
    pub given: Option<String>,
    pub family: Option<String>,
    /// Preferred first, then in the order sent.
    pub emails: Vec<String>,
    pub phones: Vec<String>,
    pub addresses: Vec<String>,
    pub birthday: Birthday,
    pub note: Option<String>,
    pub uid: Option<String>,
}

struct Line {
    name: String,
    params: Vec<(String, String)>,
    value: String,
}

impl Line {
    fn param(&self, key: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
    fn is_pref(&self) -> bool {
        self.params.iter().any(|(k, v)| {
            k == "PREF"
                || (k == "TYPE" && v.split(',').any(|t| t.trim().eq_ignore_ascii_case("pref")))
        })
    }
}

/// Unfold (a line starting with a space or a tab continues the previous
/// one), accepting CRLF or bare LF.
fn unfold(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(cont) = raw.strip_prefix(' ').or_else(|| raw.strip_prefix('\t'))
            && let Some(last) = out.last_mut()
        {
            last.push_str(cont);
            continue;
        }
        if !raw.is_empty() {
            out.push(raw.to_string());
        }
    }
    out
}

/// `group.NAME;P=a,b;Q="x:y":value` → a `Line` (name and keys upper-case).
fn parse_line(line: &str) -> Option<Line> {
    let mut in_quotes = false;
    let colon = line.char_indices().find_map(|(i, c)| {
        match c {
            '"' => in_quotes = !in_quotes,
            ':' if !in_quotes => return Some(i),
            _ => {}
        }
        None
    })?;
    let (head, value) = (&line[..colon], &line[colon + 1..]);
    let mut parts = head.split(';');
    let name = parts.next()?;
    let name = name
        .rsplit('.')
        .next()
        .unwrap_or(name)
        .trim()
        .to_ascii_uppercase();
    let params = parts
        .map(|p| match p.split_once('=') {
            Some((k, v)) => (
                k.trim().to_ascii_uppercase(),
                v.trim_matches('"').to_string(),
            ),
            // vCard 2.1 bare types: `TEL;CELL:…`.
            None => ("TYPE".to_string(), p.to_string()),
        })
        .collect();
    Some(Line {
        name,
        params,
        value: value.to_string(),
    })
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Split a structured value (N, ADR) on unescaped `;`, unescaping each
/// component.
fn components(s: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                current.push('\\');
                if let Some(n) = chars.next() {
                    current.push(n);
                }
            }
            ';' => parts.push(std::mem::take(&mut current)),
            c => current.push(c),
        }
    }
    parts.push(current);
    parts
        .iter()
        .map(|p| unescape(p).trim().to_string())
        .collect()
}

fn non_empty(s: String) -> Option<String> {
    let t = s.trim();
    (!t.is_empty()).then(|| t.to_string())
}

fn parse_birthday(line: &Line) -> Birthday {
    let v = line.value.trim();
    if v.starts_with("--") || line.param("X-APPLE-OMIT-YEAR").is_some() {
        return Birthday::Unrepresentable;
    }
    let day = v.split('T').next().unwrap_or(v);
    NaiveDate::parse_from_str(day, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(day, "%Y%m%d"))
        .map(Birthday::Date)
        .unwrap_or(Birthday::Unrepresentable)
}

/// Parse one vCard (3.0 or 4.0; 2.1 bare types tolerated). The error
/// says what is wrong, for the app's log.
pub fn parse_vcard(text: &str) -> Result<ParsedCard, String> {
    let lines: Vec<Line> = unfold(text).iter().filter_map(|l| parse_line(l)).collect();
    let begins = lines
        .iter()
        .filter(|l| l.name == "BEGIN" && l.value.eq_ignore_ascii_case("VCARD"))
        .count();
    let ends = lines
        .iter()
        .filter(|l| l.name == "END" && l.value.eq_ignore_ascii_case("VCARD"))
        .count();
    if begins != 1 || ends != 1 {
        return Err("expected exactly one BEGIN:VCARD … END:VCARD".into());
    }
    let mut card = ParsedCard {
        full_name: None,
        given: None,
        family: None,
        emails: Vec::new(),
        phones: Vec::new(),
        addresses: Vec::new(),
        birthday: Birthday::Absent,
        note: None,
        uid: None,
    };
    // (preferred, value)
    let mut emails: Vec<(bool, String)> = Vec::new();
    let mut phones: Vec<(bool, String)> = Vec::new();
    for l in &lines {
        match l.name.as_str() {
            "FN" => card.full_name = non_empty(unescape(&l.value)),
            "N" => {
                let c = components(&l.value);
                card.family = c.first().cloned().and_then(non_empty);
                card.given = c.get(1).cloned().and_then(non_empty);
            }
            "EMAIL" => {
                if let Some(v) = non_empty(unescape(&l.value)) {
                    emails.push((l.is_pref(), v));
                }
            }
            "TEL" => {
                let v = unescape(&l.value);
                let v = v.strip_prefix("tel:").unwrap_or(&v).to_string();
                if let Some(v) = non_empty(v) {
                    phones.push((l.is_pref(), v));
                }
            }
            "ADR" => {
                let joined = components(&l.value)
                    .into_iter()
                    .filter(|c| !c.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ");
                if let Some(v) = non_empty(joined) {
                    card.addresses.push(v);
                }
            }
            "BDAY" => card.birthday = parse_birthday(l),
            "NOTE" => card.note = non_empty(unescape(&l.value)),
            "UID" => card.uid = non_empty(l.value.clone()),
            _ => {}
        }
    }
    // Stable: preferred first, the rest in the order sent.
    emails.sort_by_key(|(pref, _)| !*pref);
    phones.sort_by_key(|(pref, _)| !*pref);
    card.emails = emails.into_iter().map(|(_, v)| v).collect();
    card.phones = phones.into_iter().map(|(_, v)| v).collect();
    Ok(card)
}

/// What a parsed vCard writes: the title and the mapped cells (`null`
/// clears a mapped column the card no longer carries).
#[derive(Debug, Clone, PartialEq)]
pub struct CardWrite {
    pub title: String,
    pub values: Map<String, Value>,
}

pub fn write_of(columns: &Columns, card: &ParsedCard) -> CardWrite {
    let mut values = Map::new();
    let text = |v: Option<&String>| v.map(|s| Value::String(s.clone())).unwrap_or(Value::Null);
    for (cols, vals) in [
        (&columns.emails, &card.emails),
        (&columns.phones, &card.phones),
        (&columns.addresses, &card.addresses),
    ] {
        for (i, col) in cols.iter().enumerate() {
            values.insert(col.clone(), text(vals.get(i)));
        }
    }
    if let Some(col) = &columns.note {
        values.insert(col.clone(), text(card.note.as_ref()));
    }
    if let Some(col) = &columns.first_name {
        values.insert(col.clone(), text(card.given.as_ref()));
    }
    if let Some(col) = &columns.last_name {
        values.insert(col.clone(), text(card.family.as_ref()));
    }
    if let Some(col) = &columns.birthday {
        match card.birthday {
            Birthday::Absent => {
                values.insert(col.clone(), Value::Null);
            }
            Birthday::Date(d) => {
                let at = d.and_time(NaiveTime::MIN).and_utc();
                values.insert(
                    col.clone(),
                    Value::String(at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)),
                );
            }
            Birthday::Unrepresentable => {}
        }
    }
    let from_n = [card.given.as_deref(), card.family.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    let title = card
        .full_name
        .clone()
        .or_else(|| non_empty(from_n))
        .or_else(|| card.emails.first().cloned())
        .or_else(|| card.phones.first().cloned())
        // Nothing names the contact: it stays untitled, and each reader
        // sees "Untitled" in their own language.
        .unwrap_or_default();
    CardWrite { title, values }
}

impl AddressBook {
    /// The write a card asks for. A name that is only the untitled word
    /// this book was served with is the phone echoing it back: the
    /// contact stays untitled.
    fn write_of(&self, card: &ParsedCard) -> CardWrite {
        let mut w = write_of(&self.columns, card);
        if w.title == wording::untitled(self.language, Untitled::Page) {
            w.title.clear();
        }
        w
    }
}

/// Create the contact `name` in `book`. The app's resource name and UID
/// are stored with the entry, in the same insert.
pub async fn create_card(
    pool: &PgPool,
    graph: &PermissionGraph,
    book: &AddressBook,
    name: &str,
    card: &ParsedCard,
) -> Result<BlockRow, AppError> {
    let w = book.write_of(card);
    let mut dav = Map::new();
    dav.insert("name".into(), Value::String(name.to_string()));
    if let Some(uid) = &card.uid {
        dav.insert("uid".into(), Value::String(uid.clone()));
    }
    let mut extra = Map::new();
    extra.insert("dav".into(), Value::Object(dav));
    collection_service::create_entry_with(
        pool,
        book.collection.id,
        Some(w.title),
        w.values,
        extra,
        graph,
    )
    .await
}

/// Overwrite the mapped cells (and the title) of an existing contact.
pub async fn update_card(
    pool: &PgPool,
    book: &AddressBook,
    entry: &BlockRow,
    card: &ParsedCard,
    author: Uuid,
) -> Result<(), AppError> {
    let mut w = book.write_of(card);
    // access/enforce-encryption-tiers — the phone only ever saw a
    // protected cell's preview (or nothing): writing that back would
    // replace the ciphertext. A protected cell is never written from here.
    let protected: Vec<String> = w
        .values
        .keys()
        .filter(|k| {
            entry
                .properties
                .get("values")
                .and_then(|v| v.get(k.as_str()))
                .is_some_and(protected_value::is_envelope)
        })
        .cloned()
        .collect();
    for k in protected {
        w.values.remove(&k);
    }
    collection_service::update_entry_values(pool, entry.id, w.values, author).await?;
    if title_of(entry, "") != w.title {
        block_service::update_block_properties(
            pool,
            entry.id,
            serde_json::json!({ "title": w.title }),
            author,
        )
        .await?;
    }
    Ok(())
}

/// A deleted contact goes to the trash, like any entry.
pub async fn delete_card(pool: &PgPool, entry_id: Uuid) -> Result<(), AppError> {
    block_service::delete_block(pool, entry_id).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collection(schema: Value) -> BlockRow {
        let now = Utc::now();
        BlockRow {
            id: Uuid::new_v4(),
            block_type: devotion_shared::models::block::BlockType::Collection,
            parent_id: None,
            sort_order: 0.0,
            version: 1,
            properties: serde_json::json!({ "title": "People", "schema": schema }),
            encryption_tier: 3,
            alive: true,
            created_by: None,
            updated_by: None,
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn people_databases_are_found_by_column_name() {
        let schema = serde_json::json!([
            { "id": "a", "name": "E-mail", "type": "text" },
            { "id": "b", "name": "Adresse email", "type": "text" },
            { "id": "c", "name": "Téléphone mobile", "type": "text" },
            { "id": "d", "name": "Adresse", "type": "text" },
            { "id": "e", "name": "Anniversaire", "type": "date" },
            { "id": "f", "name": "Prénom", "type": "text" },
            { "id": "g", "name": "Mailbox size", "type": "number" },
            { "id": "h", "name": "Emailing", "type": "text" }
        ]);
        let c = columns_of(&collection(schema)).expect("people database");
        assert_eq!(c.emails, vec!["E-mail", "Adresse email"]);
        assert_eq!(c.phones, vec!["Téléphone mobile"]);
        assert_eq!(c.addresses, vec!["Adresse"]);
        assert_eq!(c.birthday.as_deref(), Some("Anniversaire"));
        assert_eq!(c.first_name.as_deref(), Some("Prénom"));

        // A Date column named Email, or a Text column named Status: no.
        let not_people = serde_json::json!([
            { "id": "a", "name": "Email", "type": "date" },
            { "id": "b", "name": "Status", "type": "text" }
        ]);
        assert!(columns_of(&collection(not_people)).is_none());
    }

    #[test]
    fn apple_style_vcard_parses() {
        let text = "BEGIN:VCARD\r\nVERSION:3.0\r\nPRODID:-//Apple Inc.//iPhone OS 18.0//EN\r\n\
            N:Dupont;Jean-Marc;;;\r\nFN:Jean-Marc Dupont\r\n\
            item1.EMAIL;type=INTERNET;type=HOME:jm@home.test\r\n\
            EMAIL;type=INTERNET;type=WORK;type=pref:jm@work.test\r\n\
            TEL;type=CELL;type=VOICE;type=pref:+33 6 12 34 56 78\r\n\
            item2.ADR;type=HOME:;;12 rue de la Paix;Paris;;75002;France\r\n\
            BDAY;X-APPLE-OMIT-YEAR=1604:1604-05-01\r\n\
            NOTE:Line one\\nline two\\, with comma and a very long text that gets folded by the\r\n  client\r\n\
            UID:ABCD-1234\r\nPHOTO;ENCODING=b;TYPE=JPEG:AAAA\r\nEND:VCARD\r\n";
        let c = parse_vcard(text).unwrap();
        assert_eq!(c.full_name.as_deref(), Some("Jean-Marc Dupont"));
        assert_eq!(
            (c.given.as_deref(), c.family.as_deref()),
            (Some("Jean-Marc"), Some("Dupont"))
        );
        assert_eq!(c.emails, vec!["jm@work.test", "jm@home.test"]);
        assert_eq!(c.phones, vec!["+33 6 12 34 56 78"]);
        assert_eq!(c.addresses, vec!["12 rue de la Paix, Paris, 75002, France"]);
        assert_eq!(c.birthday, Birthday::Unrepresentable);
        assert!(
            c.note
                .as_deref()
                .unwrap()
                .starts_with("Line one\nline two, with")
        );
        assert!(c.note.as_deref().unwrap().ends_with("by the client"));
        assert_eq!(c.uid.as_deref(), Some("ABCD-1234"));
    }

    #[test]
    fn vcard4_birthday_and_garbage() {
        let c = parse_vcard("BEGIN:VCARD\nVERSION:4.0\nFN:A\nBDAY:19900501\nEND:VCARD\n").unwrap();
        assert_eq!(
            c.birthday,
            Birthday::Date(NaiveDate::from_ymd_opt(1990, 5, 1).unwrap())
        );
        assert!(parse_vcard("hello").is_err());
        assert!(
            parse_vcard("BEGIN:VCARD\nFN:A\nEND:VCARD\nBEGIN:VCARD\nFN:B\nEND:VCARD\n").is_err()
        );
    }

    #[test]
    fn a_write_clears_absent_mapped_columns_and_keeps_yearless_birthdays() {
        let cols = Columns {
            emails: vec!["Email".into(), "Email 2".into()],
            phones: vec!["Phone".into()],
            birthday: Some("Birthday".into()),
            ..Columns::default()
        };
        let mut card =
            parse_vcard("BEGIN:VCARD\nN:Doe;Jane;;;\nEMAIL:j@d.test\nBDAY:--0501\nEND:VCARD")
                .unwrap();
        let w = write_of(&cols, &card);
        assert_eq!(w.title, "Jane Doe");
        assert_eq!(w.values["Email"], "j@d.test");
        assert_eq!(w.values["Email 2"], Value::Null);
        assert_eq!(w.values["Phone"], Value::Null);
        assert!(!w.values.contains_key("Birthday"));
        card.birthday = Birthday::Absent;
        assert_eq!(write_of(&cols, &card).values["Birthday"], Value::Null);
    }

    #[test]
    fn names_decode_and_validate() {
        assert_eq!(percent_decode("a%40b%2Evcf"), "a@b.vcf");
        assert_eq!(percent_decode("100%"), "100%");
        assert!(valid_name("ABCD-1234.vcf"));
        assert!(!valid_name(".."));
        assert!(!valid_name(""));
    }
}
