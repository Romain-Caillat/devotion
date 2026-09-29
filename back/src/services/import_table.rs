//! platform/import-existing-data — tabular files (CSV, as exported by
//! Notion, spreadsheets and most apps) to database columns and cells.
//!
//! Pure: parsing, column type inference and cell conversion. The import
//! service decides what to create.
//!
//! Inference only proposes: the preview shows the guess and the user
//! picks the final type of every column before anything is written.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;

use crate::error::Refusal;

/// Rows read from one file. Beyond this the file is cut and the import
/// says so: a database that large is not a table someone keeps by hand.
pub const MAX_ROWS: usize = 20_000;
/// Mirrors `collection_service` (options per select, option name length).
pub const MAX_SELECT_OPTIONS: usize = 50;
pub const MAX_OPTION_NAME_CHARS: usize = 60;

/// The column types an import can create. Computed columns (formula,
/// rollup) are never created: an imported value is stored data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ColumnType {
    Text,
    Number,
    Date,
    Boolean,
    Select,
    MultiSelect,
    File,
}

impl ColumnType {
    /// The property type name `collection_service::add_property` takes.
    pub fn wire(self) -> &'static str {
        match self {
            ColumnType::Text => "text",
            ColumnType::Number => "number",
            ColumnType::Date => "date",
            ColumnType::Boolean => "boolean",
            ColumnType::Select => "select",
            ColumnType::MultiSelect => "multi-select",
            ColumnType::File => "file",
        }
    }

    pub fn from_wire(s: &str) -> Option<Self> {
        Some(match s {
            "text" => ColumnType::Text,
            "number" => ColumnType::Number,
            "date" => ColumnType::Date,
            "boolean" => ColumnType::Boolean,
            "select" => ColumnType::Select,
            "multi-select" => ColumnType::MultiSelect,
            "file" => ColumnType::File,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
    pub headers: Vec<String>,
    /// Every row has exactly `headers.len()` cells.
    pub rows: Vec<Vec<String>>,
    /// Rows beyond `MAX_ROWS`, not kept.
    pub truncated: usize,
}

/// Read a CSV file. Tolerates a byte-order mark, ragged rows and a
/// semicolon separator (what spreadsheets write in French locales).
pub fn parse_csv(bytes: &[u8]) -> Result<Table, Refusal> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = String::from_utf8_lossy(bytes);
    let first_line = text.lines().next().unwrap_or("");
    let delimiter = if first_line.matches(';').count() > first_line.matches(',').count() {
        b';'
    } else {
        b','
    };
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .flexible(true)
        .has_headers(false)
        .from_reader(text.as_bytes());
    let mut records = reader.records();
    let headers: Vec<String> = match records.next() {
        Some(r) => r
            .map_err(unreadable_csv)?
            .iter()
            .map(|h| h.trim().to_string())
            .collect(),
        None => return Err(Refusal::new("IMPORT_CSV_EMPTY", "the file is empty")),
    };
    if headers.iter().all(String::is_empty) {
        return Err(Refusal::new(
            "IMPORT_CSV_NO_HEADERS",
            "the first line holds no column names",
        ));
    }
    let mut table = Table {
        headers,
        ..Table::default()
    };
    for record in records {
        let record = record.map_err(unreadable_csv)?;
        if record.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        if table.rows.len() >= MAX_ROWS {
            table.truncated += 1;
            continue;
        }
        let mut row: Vec<String> = record.iter().map(str::to_string).collect();
        row.resize(table.headers.len(), String::new());
        table.rows.push(row);
    }
    Ok(table)
}

/// Guess a column's type from its values. `is_file` says whether a
/// cell points at a file shipped in the same archive.
pub fn infer<'a>(
    values: impl IntoIterator<Item = &'a str>,
    is_file: impl Fn(&str) -> bool,
) -> ColumnType {
    let values: Vec<&str> = values
        .into_iter()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .collect();
    if values.is_empty() {
        return ColumnType::Text;
    }
    if values.iter().all(|v| parse_bool(v).is_some()) {
        return ColumnType::Boolean;
    }
    if values.iter().all(|v| parse_number(v).is_some()) {
        return ColumnType::Number;
    }
    if values.iter().all(|v| parse_date(v).is_some()) {
        return ColumnType::Date;
    }
    if values.iter().all(|v| is_file(v)) {
        return ColumnType::File;
    }
    let fits_options = |items: &[String]| {
        items
            .iter()
            .all(|i| i.chars().count() <= MAX_OPTION_NAME_CHARS)
    };
    if values.iter().any(|v| v.contains(',')) {
        let items: Vec<String> = values.iter().flat_map(|v| split_multi(v)).collect();
        let distinct: HashSet<&String> = items.iter().collect();
        if fits_options(&items)
            && distinct.len() <= MAX_SELECT_OPTIONS
            && distinct.len() < items.len()
        {
            return ColumnType::MultiSelect;
        }
        return ColumnType::Text;
    }
    let items: Vec<String> = values.iter().map(|v| v.to_string()).collect();
    let distinct: HashSet<&String> = items.iter().collect();
    // A label column repeats: at most one distinct value per two cells.
    if fits_options(&items)
        && distinct.len() <= MAX_SELECT_OPTIONS
        && distinct.len() * 2 <= items.len()
    {
        return ColumnType::Select;
    }
    ColumnType::Text
}

/// Convert one cell to the stored value for `ty`. `Ok(None)` is an
/// empty cell; `Err` says why the cell cannot become that type.
/// `File` cells are resolved by the service (they need an upload).
fn unreadable_csv(e: csv::Error) -> Refusal {
    Refusal::new("IMPORT_CSV_UNREADABLE", format!("unreadable CSV: {e}"))
}

pub fn convert(ty: ColumnType, raw: &str) -> Result<Option<Value>, Refusal> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    match ty {
        ColumnType::Text | ColumnType::Select => Ok(Some(json!(raw))),
        ColumnType::Number => parse_number(raw).map(Some).ok_or_else(|| {
            Refusal::new(
                "IMPORT_CELL_NOT_A_NUMBER",
                format!("'{raw}' is not a number"),
            )
            .with("value", raw)
        }),
        ColumnType::Date => parse_date(raw).map(|d| Some(json!(d))).ok_or_else(|| {
            Refusal::new("IMPORT_CELL_NOT_A_DATE", format!("'{raw}' is not a date"))
                .with("value", raw)
        }),
        ColumnType::Boolean => parse_bool(raw).map(|b| Some(json!(b))).ok_or_else(|| {
            Refusal::new(
                "IMPORT_CELL_NOT_A_BOOLEAN",
                format!("'{raw}' is not yes or no"),
            )
            .with("value", raw)
        }),
        ColumnType::MultiSelect => {
            let items = split_multi(raw);
            Ok((!items.is_empty()).then(|| json!(items)))
        }
        ColumnType::File => Err(Refusal::new(
            "IMPORT_CELL_INVALID",
            "file cells are resolved by the import",
        )),
    }
}

/// The distinct values of a select column, in first-seen order, when
/// they fit a declared option list; `None` leaves the column free-form.
pub fn select_options<'a>(values: impl IntoIterator<Item = &'a str>) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for v in values {
        let v = v.trim();
        if v.is_empty() || out.iter().any(|o| o.to_lowercase() == v.to_lowercase()) {
            continue;
        }
        if v.chars().count() > MAX_OPTION_NAME_CHARS || out.len() >= MAX_SELECT_OPTIONS {
            return None;
        }
        out.push(v.to_string());
    }
    Some(out)
}

pub fn split_multi(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if !out.iter().any(|o| o == item) {
            out.push(item.to_string());
        }
    }
    out
}

pub fn parse_bool(raw: &str) -> Option<bool> {
    match raw.trim().to_lowercase().as_str() {
        "yes" | "true" | "oui" | "vrai" | "checked" | "x" | "✓" | "✔" => Some(true),
        "no" | "false" | "non" | "faux" | "unchecked" => Some(false),
        _ => None,
    }
}

/// Numbers as people write them: `1234.5`, `1,234.50`, `1 234,5`,
/// with an optional currency sign. A lone comma is a decimal comma
/// (French). Percentages are not numbers here: their scale is ambiguous.
pub fn parse_number(raw: &str) -> Option<Value> {
    let s: String = raw
        .trim()
        .trim_start_matches(['€', '$', '£'])
        .trim_end_matches(['€', '$', '£'])
        .chars()
        .filter(|c| !matches!(c, ' ' | '\u{a0}' | '\u{202f}'))
        .collect();
    if s.is_empty() || !s.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    if !s
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '+'))
    {
        return None;
    }
    let normalized = match (s.rfind('.'), s.rfind(',')) {
        (Some(dot), Some(comma)) if comma > dot => s.replace('.', "").replace(',', "."),
        (Some(_), Some(_)) => s.replace(',', ""),
        (None, Some(_)) if s.matches(',').count() == 1 => s.replace(',', "."),
        (None, Some(_)) => return None,
        _ => s,
    };
    if !normalized.contains('.')
        && let Ok(i) = normalized.parse::<i64>()
    {
        return Some(json!(i));
    }
    let f: f64 = normalized.parse().ok()?;
    f.is_finite().then(|| json!(f))
}

const MONTHS: &[(&str, u32)] = &[
    ("january", 1),
    ("february", 2),
    ("march", 3),
    ("april", 4),
    ("may", 5),
    ("june", 6),
    ("july", 7),
    ("august", 8),
    ("september", 9),
    ("october", 10),
    ("november", 11),
    ("december", 12),
    ("jan", 1),
    ("feb", 2),
    ("mar", 3),
    ("apr", 4),
    ("jun", 6),
    ("jul", 7),
    ("aug", 8),
    ("sep", 9),
    ("sept", 9),
    ("oct", 10),
    ("nov", 11),
    ("dec", 12),
    ("janvier", 1),
    ("février", 2),
    ("fevrier", 2),
    ("mars", 3),
    ("avril", 4),
    ("mai", 5),
    ("juin", 6),
    ("juillet", 7),
    ("août", 8),
    ("aout", 8),
    ("septembre", 9),
    ("octobre", 10),
    ("novembre", 11),
    ("décembre", 12),
    ("decembre", 12),
];

fn month(name: &str) -> Option<u32> {
    let n = name.trim_end_matches('.').to_lowercase();
    MONTHS.iter().find(|(m, _)| *m == n).map(|(_, v)| *v)
}

/// Dates as Notion, spreadsheets and people write them, to the stored
/// form (RFC 3339, UTC). A range (`A → B`) keeps its start. A date
/// without a time is midnight UTC. Slashed dates are day first
/// (`25/09/2026`), the French reading.
pub fn parse_date(raw: &str) -> Option<String> {
    use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
    let s = raw.split('→').next()?.trim().trim_start_matches('@').trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
        return Some(
            dt.with_timezone(&chrono::Utc)
                .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        );
    }
    let out = |d: NaiveDateTime| {
        Some(
            d.and_utc()
                .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        )
    };
    for fmt in [
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M",
        "%d/%m/%Y %H:%M",
    ] {
        if let Ok(d) = NaiveDateTime::parse_from_str(s, fmt) {
            return out(d);
        }
    }
    for fmt in ["%Y-%m-%d", "%Y/%m/%d", "%d/%m/%Y", "%d.%m.%Y"] {
        if let Ok(d) = NaiveDate::parse_from_str(s, fmt) {
            return out(d.and_time(NaiveTime::MIN));
        }
    }
    // Written months: "September 25, 2026", "Sep 25, 2026 10:30 AM",
    // "25 septembre 2026".
    let cleaned = s.replace(',', " ");
    let words: Vec<&str> = cleaned.split_whitespace().collect();
    let (y, m, d, rest) = match words.as_slice() {
        [mo, d, y, rest @ ..] if month(mo).is_some() => {
            (y.parse().ok()?, month(mo)?, d.parse().ok()?, rest)
        }
        [d, mo, y, rest @ ..] if month(mo).is_some() => (
            y.parse().ok()?,
            month(mo)?,
            d.trim_end_matches('.').parse().ok()?,
            rest,
        ),
        _ => return None,
    };
    let date = NaiveDate::from_ymd_opt(y, m, d)?;
    let time = match rest {
        [] => NaiveTime::MIN,
        [t] => NaiveTime::parse_from_str(t, "%H:%M").ok()?,
        [t, ampm] => {
            NaiveTime::parse_from_str(&format!("{t} {}", ampm.to_uppercase()), "%I:%M %p").ok()?
        }
        _ => return None,
    };
    out(date.and_time(time))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_with_bom_quotes_newlines_and_ragged_rows_parses() {
        let t =
            parse_csv(b"\xEF\xBB\xBFName,Notes,Tags\n\"Buy, milk\",\"two\nlines\",a\nShort\n\n")
                .unwrap();
        assert_eq!(t.headers, vec!["Name", "Notes", "Tags"]);
        assert_eq!(
            t.rows,
            vec![
                vec!["Buy, milk".to_string(), "two\nlines".into(), "a".into()],
                vec!["Short".to_string(), String::new(), String::new()],
            ]
        );
    }

    #[test]
    fn semicolon_csv_from_a_french_spreadsheet_parses() {
        let t = parse_csv("Libellé;Montant\nCourses;12,50\n".as_bytes()).unwrap();
        assert_eq!(t.rows[0], vec!["Courses".to_string(), "12,50".into()]);
        assert_eq!(
            convert(ColumnType::Number, "12,50").unwrap(),
            Some(json!(12.5))
        );
    }

    #[test]
    fn inference_recognises_the_notion_column_kinds() {
        let never = |_: &str| false;
        assert_eq!(infer(["Yes", "No", "No"], never), ColumnType::Boolean);
        assert_eq!(infer(["12", "3.5", "", "-4"], never), ColumnType::Number);
        assert_eq!(
            infer(["September 25, 2026", "October 1, 2026 10:30 AM"], never),
            ColumnType::Date
        );
        assert_eq!(
            infer(["Done", "Todo", "Done", "Done"], never),
            ColumnType::Select
        );
        assert_eq!(
            infer(["home, urgent", "home", "work, home"], never),
            ColumnType::MultiSelect
        );
        assert_eq!(
            infer(["A long note", "Another one"], never),
            ColumnType::Text
        );
        assert_eq!(
            infer(["Tasks/receipt.pdf"], |v: &str| v.ends_with(".pdf")),
            ColumnType::File
        );
    }

    #[test]
    fn dates_become_utc_rfc3339() {
        assert_eq!(
            parse_date("2026-09-25").as_deref(),
            Some("2026-09-25T00:00:00Z")
        );
        assert_eq!(
            parse_date("25/09/2026").as_deref(),
            Some("2026-09-25T00:00:00Z")
        );
        assert_eq!(
            parse_date("September 25, 2026 → September 27, 2026").as_deref(),
            Some("2026-09-25T00:00:00Z")
        );
        assert_eq!(
            parse_date("Sep 25, 2026 2:30 PM").as_deref(),
            Some("2026-09-25T14:30:00Z")
        );
        assert_eq!(
            parse_date("25 septembre 2026").as_deref(),
            Some("2026-09-25T00:00:00Z")
        );
        assert_eq!(
            parse_date("2026-09-25T10:00:00+02:00").as_deref(),
            Some("2026-09-25T08:00:00Z")
        );
        assert_eq!(parse_date("next week"), None);
    }

    #[test]
    fn numbers_keep_integers_and_refuse_ambiguous_text() {
        assert_eq!(parse_number("1,234.50"), Some(json!(1234.5)));
        assert_eq!(parse_number("1 234,5 €"), Some(json!(1234.5)));
        assert_eq!(parse_number("42"), Some(json!(42)));
        assert_eq!(parse_number("50%"), None);
        assert_eq!(parse_number("1,2,3"), None);
        assert_eq!(parse_number("abc"), None);
    }

    #[test]
    fn a_cell_that_does_not_fit_its_column_says_why() {
        let err = convert(ColumnType::Number, "twelve").unwrap_err();
        assert_eq!(
            (err.code, err.params["value"].as_str()),
            ("IMPORT_CELL_NOT_A_NUMBER", Some("twelve"))
        );
        assert_eq!(convert(ColumnType::Number, "  ").unwrap(), None);
    }

    #[test]
    fn select_options_are_declared_only_when_they_fit() {
        assert_eq!(
            select_options(["Done", "done", "Todo"]),
            Some(vec!["Done".into(), "Todo".into()])
        );
        let many: Vec<String> = (0..60).map(|i| format!("v{i}")).collect();
        assert_eq!(select_options(many.iter().map(String::as_str)), None);
    }
}
