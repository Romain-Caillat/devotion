//! calendar-server/serve-caldav — databases as calendars.
//!
//! Every database with a Date column is a calendar: one calendar per
//! (database, Date column), one event per entry whose cell is filled.
//! Read-only in v1.
//!
//! Time zones: Date cells are stored in UTC (`2026-05-01T00:00:00Z`).
//! The date picker stores a picked *day* as midnight UTC, so a value at
//! exactly midnight UTC is an all-day event (`VALUE=DATE`): it shows on
//! that day in every time zone, instead of 02:00 in Paris or the day
//! before in New York. Any other value is an instant, sent in UTC (`Z`)
//! so the client converts it to the device's zone — no VTIMEZONE needed.
//!
//! What leaves the server is the entry title and the one Date cell,
//! nothing else: no Relation cell (so nothing to strip per reader) and
//! no computed column. Access filtering (which databases and entries the
//! caller may read) happens in `api::dav` through `Access`.

use base64::Engine;
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, Timelike, Utc};
use devotion_shared::models::property::{Property, PropertyType};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::blocks::{self, BlockRow};
use crate::error::AppError;
use crate::services::wording::{self, Language, Untitled};

/// Length of a timed event: entries carry one instant, calendars want a
/// span.
const TIMED_EVENT_MINUTES: i64 = 60;

#[derive(Debug, Clone)]
pub struct Calendar {
    pub collection: BlockRow,
    pub property: String,
    /// URL segment: `{collection_id}.{base64url(property name)}`.
    pub segment: String,
    pub display_name: String,
    /// The reading account's language, for what nobody titled.
    pub language: Language,
}

/// calendar-server/enrich-calendar-events — what a database's events
/// carry besides their title, as the person (or an agent depositing a
/// new database) chose: `properties.calendarEvent` on the database.
/// Absent, only the title leaves the server, as before.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EventDetails {
    /// Column whose value becomes the event's place.
    pub location: Option<String>,
    /// Column whose value becomes the event's notes (a link, a note).
    pub description: Option<String>,
    /// Minutes before the start the phone alerts; `0` at the start.
    pub alarm_minutes: Option<u32>,
}

/// At most a week ahead.
pub const MAX_ALARM_MINUTES: u32 = 7 * 24 * 60;
const MAX_COLUMN_NAME_CHARS: usize = 200;

impl EventDetails {
    /// The stored shape: `{location?, description?, alarmMinutes?}`.
    /// `None` when it is not that shape.
    pub fn from_json(v: &serde_json::Value) -> Option<Self> {
        let obj = v.as_object()?;
        if obj
            .keys()
            .any(|k| !matches!(k.as_str(), "location" | "description" | "alarmMinutes"))
        {
            return None;
        }
        let column = |key: &str| -> Option<Option<String>> {
            match obj.get(key) {
                None | Some(serde_json::Value::Null) => Some(None),
                Some(serde_json::Value::String(s))
                    if !s.trim().is_empty() && s.chars().count() <= MAX_COLUMN_NAME_CHARS =>
                {
                    Some(Some(s.trim().to_string()))
                }
                _ => None,
            }
        };
        let alarm_minutes = match obj.get("alarmMinutes") {
            None | Some(serde_json::Value::Null) => None,
            Some(n) => Some(n.as_u64().filter(|m| *m <= u64::from(MAX_ALARM_MINUTES))? as u32),
        };
        Some(Self {
            location: column("location")?,
            description: column("description")?,
            alarm_minutes,
        })
    }

    fn of(collection: &BlockRow) -> Self {
        collection
            .properties
            .get("calendarEvent")
            .and_then(Self::from_json)
            .unwrap_or_default()
    }
}

/// An entry's cell as plain text for an event, if it can be shown.
fn cell_text(entry: &BlockRow, column: &str) -> Option<String> {
    let raw = entry.properties.get("values")?.get(column)?;
    let clear = crate::services::protected_value::cleartext(raw)?;
    let text = match clear {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(a) => a
            .iter()
            .filter_map(|v| v.as_str())
            .collect::<Vec<_>>()
            .join(", "),
        serde_json::Value::Null => return None,
        other => other.to_string(),
    };
    let text = text.trim().to_string();
    (!text.is_empty()).then_some(text)
}

#[derive(Debug, Clone)]
pub struct Event {
    pub entry_id: Uuid,
    pub etag: String,
    pub start: EventStart,
    pub ics: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventStart {
    AllDay(NaiveDate),
    At(DateTime<Utc>),
}

impl EventStart {
    /// `[start, end)` in UTC, for time-range filtering.
    fn span(&self) -> (DateTime<Utc>, DateTime<Utc>) {
        match *self {
            EventStart::AllDay(d) => {
                let start = d.and_time(NaiveTime::MIN).and_utc();
                (start, start + Duration::days(1))
            }
            EventStart::At(t) => (t, t + Duration::minutes(TIMED_EVENT_MINUTES)),
        }
    }

    pub fn overlaps(&self, from: Option<DateTime<Utc>>, to: Option<DateTime<Utc>>) -> bool {
        let (start, end) = self.span();
        from.is_none_or(|f| end > f) && to.is_none_or(|t| start < t)
    }
}

/// Databases that have at least one Date column (alive only). The caller
/// filters them by access.
pub async fn candidate_collections(pool: &PgPool) -> Result<Vec<BlockRow>, AppError> {
    blocks::list_blocks_with_properties_containing(
        pool,
        "collection",
        serde_json::json!({ "schema": [{ "type": "date" }] }),
    )
    .await
}

fn date_properties(collection: &BlockRow) -> Vec<String> {
    let Some(schema) = collection.properties.get("schema") else {
        return Vec::new();
    };
    let Ok(props) = serde_json::from_value::<Vec<Property>>(schema.clone()) else {
        return Vec::new();
    };
    props
        .into_iter()
        .filter(|p| p.property_type == PropertyType::Date)
        .map(|p| p.name)
        .collect()
}

pub(crate) fn title_of(block: &BlockRow, fallback: &str) -> String {
    block
        .properties
        .get("title")
        .and_then(|t| t.as_str())
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

fn segment_for(collection_id: Uuid, property: &str) -> String {
    let encoded = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(property.as_bytes());
    format!("{collection_id}.{encoded}")
}

/// `{collection_id}.{base64url(property)}` → its parts.
pub fn parse_segment(segment: &str) -> Option<(Uuid, String)> {
    let (id, encoded) = segment.split_once('.')?;
    let id = Uuid::parse_str(id).ok()?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(encoded)
        .ok()?;
    Some((id, String::from_utf8(bytes).ok()?))
}

/// The calendars a database yields: one per Date column. With several
/// Date columns the column name is appended so they can be told apart.
pub fn calendars_of(collection: &BlockRow, language: Language) -> Vec<Calendar> {
    let props = date_properties(collection);
    let title = title_of(collection, wording::untitled(language, Untitled::Database));
    let several = props.len() > 1;
    props
        .into_iter()
        .map(|property| Calendar {
            segment: segment_for(collection.id, &property),
            display_name: if several {
                format!("{title} · {property}")
            } else {
                title.clone()
            },
            language,
            collection: collection.clone(),
            property,
        })
        .collect()
}

/// The calendar a URL segment names, if the database exists, is alive
/// and still has that Date column. Access is checked by the caller.
pub async fn calendar_by_segment(
    pool: &PgPool,
    segment: &str,
    language: Language,
) -> Result<Option<Calendar>, AppError> {
    let Some((collection_id, property)) = parse_segment(segment) else {
        return Ok(None);
    };
    let collection = match blocks::get_block(pool, collection_id).await {
        Ok(b) => b,
        Err(AppError::NotFound(_)) => return Ok(None),
        Err(e) => return Err(e),
    };
    if collection.block_type != devotion_shared::models::block::BlockType::Collection {
        return Ok(None);
    }
    Ok(calendars_of(&collection, language)
        .into_iter()
        .find(|c| c.property == property))
}

/// The database's entries (alive pages under it). The caller filters
/// them by access.
pub async fn entries_of(pool: &PgPool, calendar: &Calendar) -> Result<Vec<BlockRow>, AppError> {
    blocks::list_children_pages(pool, calendar.collection.id).await
}

fn parse_date_cell(value: &serde_json::Value) -> Option<EventStart> {
    let s = value.as_str()?.trim();
    if let Ok(t) = DateTime::parse_from_rfc3339(s) {
        let t = t.with_timezone(&Utc);
        if t.time() == NaiveTime::MIN {
            return Some(EventStart::AllDay(t.date_naive()));
        }
        return Some(EventStart::At(t.with_nanosecond(0).unwrap_or(t)));
    }
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .ok()
        .map(EventStart::AllDay)
}

/// The event an entry yields in this calendar, or `None` when its Date
/// cell is empty or unreadable.
pub fn event_of(calendar: &Calendar, entry: &BlockRow) -> Option<Event> {
    let start = entry
        .properties
        .get("values")
        .and_then(|v| v.get(&calendar.property))
        // A protected date shows its clear preview, or no event.
        .and_then(crate::services::protected_value::cleartext)
        .and_then(parse_date_cell)?;
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".to_string(),
        "PRODID:-//Devotion//CalDAV//EN".to_string(),
        "CALSCALE:GREGORIAN".to_string(),
        "BEGIN:VEVENT".to_string(),
        // Unique across calendars: a database with two Date columns
        // yields two events for one entry.
        format!("UID:{}-{}@devotion", entry.id, calendar.segment),
        format!("DTSTAMP:{}", ical_utc(entry.updated_at)),
        format!("CREATED:{}", ical_utc(entry.created_at)),
        format!("LAST-MODIFIED:{}", ical_utc(entry.updated_at)),
        format!(
            "SUMMARY:{}",
            escape_text(&title_of(
                entry,
                wording::untitled(calendar.language, Untitled::Page)
            ))
        ),
    ];
    let details = EventDetails::of(&calendar.collection);
    if let Some(place) = details
        .location
        .as_deref()
        .and_then(|c| cell_text(entry, c))
    {
        lines.push(format!("LOCATION:{}", escape_text(&place)));
    }
    if let Some(notes) = details
        .description
        .as_deref()
        .and_then(|c| cell_text(entry, c))
    {
        lines.push(format!("DESCRIPTION:{}", escape_text(&notes)));
    }
    match start {
        EventStart::AllDay(d) => {
            lines.push(format!("DTSTART;VALUE=DATE:{}", ical_date(d)));
            lines.push(format!(
                "DTEND;VALUE=DATE:{}",
                ical_date(d + Duration::days(1))
            ));
        }
        EventStart::At(t) => {
            lines.push(format!("DTSTART:{}", ical_utc(t)));
            lines.push(format!(
                "DTEND:{}",
                ical_utc(t + Duration::minutes(TIMED_EVENT_MINUTES))
            ));
        }
    }
    if let Some(minutes) = details.alarm_minutes {
        lines.push("BEGIN:VALARM".to_string());
        lines.push("ACTION:DISPLAY".to_string());
        lines.push(format!(
            "DESCRIPTION:{}",
            escape_text(&title_of(
                entry,
                wording::untitled(calendar.language, Untitled::Page)
            ))
        ));
        lines.push(format!("TRIGGER:-PT{minutes}M"));
        lines.push("END:VALARM".to_string());
    }
    lines.push("END:VEVENT".to_string());
    lines.push("END:VCALENDAR".to_string());
    let ics = lines.iter().map(|l| fold_line(l)).collect::<String>();
    Some(Event {
        entry_id: entry.id,
        etag: format!("\"{}\"", entry.version),
        start,
        ics,
    })
}

/// Changes whenever the calendar's content (for this reader) changes:
/// the database itself (title, schema) or any visible entry.
pub fn ctag(calendar: &Calendar, visible_entries: &[BlockRow]) -> String {
    let mut ids: Vec<(Uuid, i64)> = visible_entries.iter().map(|e| (e.id, e.version)).collect();
    ids.sort();
    let mut hasher = Sha256::new();
    hasher.update(calendar.segment.as_bytes());
    hasher.update(calendar.collection.version.to_le_bytes());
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

/// A whole calendar as one iCalendar document (GET on the calendar URL,
/// usable as a plain subscription link).
pub fn feed(calendar: &Calendar, events: &[Event]) -> String {
    let mut out = String::new();
    for l in [
        "BEGIN:VCALENDAR",
        "VERSION:2.0",
        "PRODID:-//Devotion//CalDAV//EN",
        "CALSCALE:GREGORIAN",
    ] {
        out.push_str(l);
        out.push_str("\r\n");
    }
    out.push_str(&fold_line(&format!(
        "X-WR-CALNAME:{}",
        escape_text(&calendar.display_name)
    )));
    for e in events {
        // Each event's document minus its VCALENDAR wrapper.
        let body = e
            .ics
            .split_once("BEGIN:VEVENT\r\n")
            .and_then(|(_, rest)| rest.split_once("END:VEVENT\r\n").map(|(b, _)| b));
        if let Some(body) = body {
            out.push_str("BEGIN:VEVENT\r\n");
            out.push_str(body);
            out.push_str("END:VEVENT\r\n");
        }
    }
    out.push_str("END:VCALENDAR\r\n");
    out
}

/// `20260501T143000Z` (a CalDAV time-range bound).
pub fn parse_ical_utc(s: &str) -> Option<DateTime<Utc>> {
    chrono::NaiveDateTime::parse_from_str(s.trim(), "%Y%m%dT%H%M%SZ")
        .ok()
        .map(|t| t.and_utc())
}

fn ical_utc(t: DateTime<Utc>) -> String {
    t.format("%Y%m%dT%H%M%SZ").to_string()
}

fn ical_date(d: NaiveDate) -> String {
    format!("{:04}{:02}{:02}", d.year(), d.month(), d.day())
}

/// RFC 5545 TEXT escaping.
pub(crate) fn escape_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// RFC 5545 line folding: at most 75 octets per line, continuation
/// lines start with a space, never splitting a UTF-8 character. Returns
/// the line with its CRLF.
pub(crate) fn fold_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len() + 8);
    let mut width = 0;
    for c in line.chars() {
        let len = c.len_utf8();
        if width + len > 75 {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(c);
        width += len;
    }
    out.push_str("\r\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn midnight_utc_is_an_all_day_event() {
        assert_eq!(
            parse_date_cell(&serde_json::json!("2026-05-01T00:00:00Z")),
            Some(EventStart::AllDay(
                NaiveDate::from_ymd_opt(2026, 5, 1).unwrap()
            ))
        );
        assert!(matches!(
            parse_date_cell(&serde_json::json!("2026-05-01T14:30:00Z")),
            Some(EventStart::At(_))
        ));
        assert_eq!(parse_date_cell(&serde_json::json!(null)), None);
        assert_eq!(parse_date_cell(&serde_json::json!("soon")), None);
    }

    #[test]
    fn event_details_parse_strictly() {
        let ok = EventDetails::from_json(
            &serde_json::json!({ "location": "Lieu", "description": "Lien", "alarmMinutes": 30 }),
        )
        .unwrap();
        assert_eq!(ok.location.as_deref(), Some("Lieu"));
        assert_eq!(ok.alarm_minutes, Some(30));
        assert!(EventDetails::from_json(&serde_json::json!({ "other": 1 })).is_none());
        assert!(EventDetails::from_json(&serde_json::json!({ "alarmMinutes": -5 })).is_none());
        assert!(EventDetails::from_json(&serde_json::json!({ "alarmMinutes": 999_999 })).is_none());
        assert_eq!(
            EventDetails::from_json(&serde_json::json!({})),
            Some(EventDetails::default())
        );
    }

    #[test]
    fn text_is_escaped() {
        assert_eq!(escape_text("a,b;c\\d\ne"), "a\\,b\\;c\\\\d\\ne");
    }

    #[test]
    fn long_lines_fold_at_75_octets_on_char_boundaries() {
        let line = format!("SUMMARY:{}", "é".repeat(60));
        let folded = fold_line(&line);
        for part in folded.split("\r\n").filter(|p| !p.is_empty()) {
            assert!(part.len() <= 75, "{} octets", part.len());
        }
        let unfolded: String = folded.trim_end_matches("\r\n").replace("\r\n ", "");
        assert_eq!(unfolded, line);
    }

    #[test]
    fn segment_round_trips_any_property_name() {
        let id = Uuid::new_v4();
        let seg = segment_for(id, "Due date / échéance");
        assert_eq!(
            parse_segment(&seg),
            Some((id, "Due date / échéance".to_string()))
        );
        assert_eq!(parse_segment("nope"), None);
    }

    #[test]
    fn time_range_overlap() {
        let day = EventStart::AllDay(NaiveDate::from_ymd_opt(2026, 5, 1).unwrap());
        let may = parse_ical_utc("20260501T000000Z");
        let june = parse_ical_utc("20260601T000000Z");
        assert!(day.overlaps(may, june));
        assert!(!day.overlaps(june, None));
        assert!(day.overlaps(None, None));
    }
}
