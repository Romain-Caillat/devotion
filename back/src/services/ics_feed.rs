//! calendar-server/ingest-external-calendars — read an iCalendar feed
//! (RFC 5545) and expand it into dated occurrences.
//!
//! Only what a read-only calendar needs is read: each `VEVENT`'s UID,
//! summary, location, start, end or duration, recurrence rule, extra
//! and excluded dates, overrides (`RECURRENCE-ID`) and cancellation.
//! Alarms, attendees and time-zone definitions are skipped.
//!
//! Time zones: a `TZID` that names an IANA zone (`Europe/Paris`, also
//! behind a `/mozilla.org/.../` prefix) or a common Windows zone name is
//! honoured, daylight-saving shifts included. A floating time, or an
//! unknown zone, is read as UTC. All-day events sit at UTC midnight,
//! the convention of date values in the rest of the product.

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, TimeZone, Utc};

/// A start or end as written in the feed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum IcsTime {
    Date(NaiveDate),
    Utc(DateTime<Utc>),
    /// Wall-clock time in a zone; `None` = floating or unknown zone.
    Local(NaiveDateTime, Option<chrono_tz::Tz>),
}

impl IcsTime {
    pub fn is_date(&self) -> bool {
        matches!(self, Self::Date(_))
    }

    pub fn to_utc(self) -> DateTime<Utc> {
        match self {
            Self::Date(d) => Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0).unwrap()),
            Self::Utc(t) => t,
            Self::Local(ndt, None) => Utc.from_utc_datetime(&ndt),
            Self::Local(ndt, Some(tz)) => local_to_utc(tz, ndt),
        }
    }
}

/// A wall-clock time that falls in a DST gap moves forward an hour; an
/// ambiguous one takes its first occurrence.
fn local_to_utc(tz: chrono_tz::Tz, ndt: NaiveDateTime) -> DateTime<Utc> {
    tz.from_local_datetime(&ndt)
        .earliest()
        .or_else(|| {
            tz.from_local_datetime(&(ndt + Duration::hours(1)))
                .earliest()
        })
        .map(|t| t.with_timezone(&Utc))
        .unwrap_or_else(|| Utc.from_utc_datetime(&ndt))
}

#[derive(Debug, Clone, Default)]
pub struct VEvent {
    pub uid: String,
    pub summary: String,
    pub location: Option<String>,
    pub start: Option<IcsTime>,
    pub end: Option<IcsTime>,
    pub duration: Option<Duration>,
    pub rrule: Option<String>,
    pub rdates: Vec<IcsTime>,
    pub exdates: Vec<IcsTime>,
    pub recurrence_id: Option<IcsTime>,
    pub cancelled: bool,
}

/// One dated occurrence, ready to store.
#[derive(Debug, Clone, PartialEq)]
pub struct Occurrence {
    pub uid: String,
    pub title: String,
    pub location: Option<String>,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    pub all_day: bool,
}

/// Longest title and location kept; a feed is not a place for essays.
const MAX_TEXT_CHARS: usize = 500;
/// Occurrences of one recurring event inside the window, at most.
const MAX_PER_SERIES: u16 = 2000;

/// Whether the body looks like an iCalendar feed at all.
pub fn looks_like_calendar(body: &str) -> bool {
    body.trim_start_matches('\u{feff}')
        .trim_start()
        .to_ascii_uppercase()
        .starts_with("BEGIN:VCALENDAR")
}

/// Parse every `VEVENT` of a feed. Lines that cannot be read are
/// skipped: one bad event must not hide the rest of a calendar.
pub fn parse_events(body: &str) -> Vec<VEvent> {
    let mut events = Vec::new();
    // Component nesting; properties count only directly inside VEVENT.
    let mut stack: Vec<String> = Vec::new();
    let mut current: Option<VEvent> = None;
    for line in unfold(body) {
        let Some((name, params, value)) = split_line(&line) else {
            continue;
        };
        match name.as_str() {
            "BEGIN" => {
                let comp = value.trim().to_ascii_uppercase();
                if comp == "VEVENT" && stack.last().map(String::as_str) == Some("VCALENDAR") {
                    current = Some(VEvent::default());
                }
                stack.push(comp);
                continue;
            }
            "END" => {
                let comp = value.trim().to_ascii_uppercase();
                if comp == "VEVENT" && stack.len() == 2 {
                    if let Some(ev) = current.take() {
                        events.push(ev);
                    }
                }
                if let Some(pos) = stack.iter().rposition(|c| *c == comp) {
                    stack.truncate(pos);
                }
                continue;
            }
            _ => {}
        }
        let in_event = stack.last().map(String::as_str) == Some("VEVENT") && stack.len() == 2;
        let Some(ev) = current.as_mut().filter(|_| in_event) else {
            continue;
        };
        match name.as_str() {
            "UID" => ev.uid = cap(value.trim()),
            "SUMMARY" => ev.summary = cap(&unescape(&value)),
            "LOCATION" => {
                let loc = cap(&unescape(&value));
                ev.location = (!loc.trim().is_empty()).then_some(loc);
            }
            "DTSTART" => ev.start = parse_time(&params, &value),
            "DTEND" => ev.end = parse_time(&params, &value),
            "DURATION" => ev.duration = parse_duration(value.trim()),
            "RRULE" => ev.rrule = Some(value.trim().to_string()),
            "RDATE" => ev.rdates.extend(parse_time_list(&params, &value)),
            "EXDATE" => ev.exdates.extend(parse_time_list(&params, &value)),
            "RECURRENCE-ID" => ev.recurrence_id = parse_time(&params, &value),
            "STATUS" => ev.cancelled = value.trim().eq_ignore_ascii_case("CANCELLED"),
            _ => {}
        }
    }
    events
}

/// Every occurrence that overlaps `[from, to)`, sorted by start, at most
/// `max` of them. Overrides replace the occurrence they name; cancelled
/// ones remove it.
pub fn expand(
    events: &[VEvent],
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    max: usize,
) -> Vec<Occurrence> {
    use std::collections::{HashMap, HashSet};
    // uid → start instants replaced by an override.
    let mut overridden: HashMap<&str, HashSet<DateTime<Utc>>> = HashMap::new();
    for ev in events {
        if let Some(rid) = ev.recurrence_id {
            overridden
                .entry(ev.uid.as_str())
                .or_default()
                .insert(rid.to_utc());
        }
    }
    let mut out = Vec::new();
    for ev in events {
        let Some(start) = ev.start else { continue };
        if ev.cancelled {
            continue;
        }
        let duration = event_duration(ev, start);
        let all_day = start.is_date();
        let mut push = |starts_at: DateTime<Utc>| {
            let ends_at = starts_at + duration;
            if starts_at < to && (ends_at > from || starts_at >= from) {
                out.push(Occurrence {
                    uid: ev.uid.clone(),
                    title: ev.summary.clone(),
                    location: ev.location.clone(),
                    starts_at,
                    ends_at,
                    all_day,
                });
            }
        };
        if ev.recurrence_id.is_some() || (ev.rrule.is_none() && ev.rdates.is_empty()) {
            push(start.to_utc());
            continue;
        }
        let excluded: HashSet<DateTime<Utc>> = ev.exdates.iter().map(|t| t.to_utc()).collect();
        let replaced = overridden.get(ev.uid.as_str());
        let search_from = from - duration;
        for starts_at in series_starts(ev, start, search_from, to) {
            if excluded.contains(&starts_at) || replaced.is_some_and(|r| r.contains(&starts_at)) {
                continue;
            }
            push(starts_at);
        }
    }
    out.sort_by(|a, b| {
        a.starts_at
            .cmp(&b.starts_at)
            .then_with(|| a.uid.cmp(&b.uid))
    });
    out.dedup_by(|a, b| a.uid == b.uid && a.starts_at == b.starts_at);
    out.truncate(max);
    out
}

fn event_duration(ev: &VEvent, start: IcsTime) -> Duration {
    let d = match (ev.end, ev.duration) {
        (Some(end), _) => end.to_utc() - start.to_utc(),
        (None, Some(d)) => d,
        (None, None) if start.is_date() => Duration::days(1),
        (None, None) => Duration::zero(),
    };
    // A negative or absurd span (an end before the start, or longer than
    // a year) is read as an instant.
    if d < Duration::zero() || d > Duration::days(366) {
        Duration::zero()
    } else {
        d
    }
}

/// Start instants of a recurring event between `from` and `to`: the
/// rule's, plus its extra dates. A rule that cannot be read yields the
/// first occurrence alone.
fn series_starts(
    ev: &VEvent,
    start: IcsTime,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Vec<DateTime<Utc>> {
    let mut starts: Vec<DateTime<Utc>> = ev.rdates.iter().map(|t| t.to_utc()).collect();
    starts.push(start.to_utc());
    if let Some(rule) = &ev.rrule {
        match rule_starts(rule, start, from, to) {
            Ok(list) => starts.extend(list),
            Err(e) => tracing::warn!("external calendar: unreadable recurrence rule skipped: {e}"),
        }
    }
    starts
}

fn rule_starts(
    rule: &str,
    start: IcsTime,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<Vec<DateTime<Utc>>, String> {
    let (tz, local_start) = match start {
        IcsTime::Date(d) => (rrule::Tz::UTC, d.and_hms_opt(0, 0, 0).unwrap()),
        IcsTime::Utc(t) => (rrule::Tz::UTC, t.naive_utc()),
        IcsTime::Local(ndt, None) => (rrule::Tz::UTC, ndt),
        IcsTime::Local(ndt, Some(z)) => (rrule::Tz::Tz(z), ndt),
    };
    let dt_start = tz
        .from_local_datetime(&local_start)
        .earliest()
        .or_else(|| {
            tz.from_local_datetime(&(local_start + Duration::hours(1)))
                .earliest()
        })
        .ok_or("start falls in a time-zone gap")?;
    let rule = normalize_until(rule, start);
    let parsed: rrule::RRule<rrule::Unvalidated> =
        rule.parse().map_err(|e: rrule::RRuleError| e.to_string())?;
    let set = parsed.build(dt_start).map_err(|e| e.to_string())?;
    let result = set
        .after(from.with_timezone(&rrule::Tz::UTC))
        .before(to.with_timezone(&rrule::Tz::UTC))
        .all(MAX_PER_SERIES);
    Ok(result
        .dates
        .into_iter()
        .map(|d| d.with_timezone(&Utc))
        .collect())
}

/// RFC 5545 wants `UNTIL` in UTC when the start has a zone; feeds often
/// write a date or a floating time instead. Rewrite it as the UTC
/// instant it means, relative to the start's zone.
fn normalize_until(rule: &str, start: IcsTime) -> String {
    rule.split(';')
        .map(|part| {
            let Some((k, v)) = part.split_once('=') else {
                return part.to_string();
            };
            if !k.trim().eq_ignore_ascii_case("UNTIL") {
                return part.to_string();
            }
            let zone = match start {
                IcsTime::Local(_, z) => z,
                _ => None,
            };
            let until = match parse_value(v.trim(), zone, false) {
                // A date-only UNTIL includes that whole day.
                Some(IcsTime::Date(d)) => match start {
                    IcsTime::Date(_) => IcsTime::Date(d).to_utc(),
                    _ => {
                        let end_of_day = d.and_hms_opt(23, 59, 59).unwrap();
                        IcsTime::Local(end_of_day, zone).to_utc()
                    }
                },
                Some(t) => t.to_utc(),
                None => return part.to_string(),
            };
            format!("UNTIL={}", until.format("%Y%m%dT%H%M%SZ"))
        })
        .collect::<Vec<_>>()
        .join(";")
}

// ---------------------------------------------------------------------
// Lexing
// ---------------------------------------------------------------------

/// Undo RFC 5545 line folding (a line starting with a space or a tab
/// continues the previous one).
fn unfold(body: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in body.trim_start_matches('\u{feff}').split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(rest) = raw.strip_prefix([' ', '\t']) {
            if let Some(last) = lines.last_mut() {
                last.push_str(rest);
                continue;
            }
        }
        if !raw.is_empty() {
            lines.push(raw.to_string());
        }
    }
    lines
}

/// `NAME;P1=a;P2="b:c":value` → (NAME, [(P1, a), (P2, b:c)], value).
/// The value starts at the first colon outside double quotes.
fn split_line(line: &str) -> Option<(String, Vec<(String, String)>, String)> {
    let mut in_quotes = false;
    let mut colon = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_quotes = !in_quotes,
            ':' if !in_quotes => {
                colon = Some(i);
                break;
            }
            _ => {}
        }
    }
    let colon = colon?;
    let (head, value) = (&line[..colon], &line[colon + 1..]);
    let mut parts = split_unquoted(head, ';').into_iter();
    let name = parts.next()?.trim().to_ascii_uppercase();
    let params = parts
        .filter_map(|p| {
            let (k, v) = p.split_once('=')?;
            Some((
                k.trim().to_ascii_uppercase(),
                v.trim().trim_matches('"').to_string(),
            ))
        })
        .collect();
    Some((name, params, value.to_string()))
}

fn split_unquoted(s: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut in_quotes = false;
    let mut last = 0;
    for (i, c) in s.char_indices() {
        if c == '"' {
            in_quotes = !in_quotes;
        } else if c == sep && !in_quotes {
            out.push(&s[last..i]);
            last = i + 1;
        }
    }
    out.push(&s[last..]);
    out
}

fn param<'a>(params: &'a [(String, String)], name: &str) -> Option<&'a str> {
    params
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

fn cap(s: &str) -> String {
    s.chars().take(MAX_TEXT_CHARS).collect()
}

fn parse_time(params: &[(String, String)], value: &str) -> Option<IcsTime> {
    let zone = param(params, "TZID").and_then(resolve_tzid);
    let date_only = param(params, "VALUE").is_some_and(|v| v.eq_ignore_ascii_case("DATE"));
    parse_value(value.trim(), zone, date_only)
}

fn parse_time_list(params: &[(String, String)], value: &str) -> Vec<IcsTime> {
    // PERIOD values (`start/end`) keep their start.
    value
        .split(',')
        .filter_map(|v| parse_time(params, v.split('/').next().unwrap_or(v)))
        .collect()
}

fn parse_value(v: &str, zone: Option<chrono_tz::Tz>, date_only: bool) -> Option<IcsTime> {
    if date_only || (v.len() == 8 && !v.contains('T')) {
        return NaiveDate::parse_from_str(&v[..v.len().min(8)], "%Y%m%d")
            .ok()
            .map(IcsTime::Date);
    }
    if let Some(utc) = v.strip_suffix(['Z', 'z']) {
        let ndt = NaiveDateTime::parse_from_str(utc, "%Y%m%dT%H%M%S").ok()?;
        return Some(IcsTime::Utc(Utc.from_utc_datetime(&ndt)));
    }
    let ndt = NaiveDateTime::parse_from_str(v, "%Y%m%dT%H%M%S").ok()?;
    Some(IcsTime::Local(ndt, zone))
}

/// `P1W`, `P2DT3H`, `-PT15M`, `PT1H30M20S`.
fn parse_duration(v: &str) -> Option<Duration> {
    let (neg, rest) = match v.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, v.strip_prefix('+').unwrap_or(v)),
    };
    let rest = rest.strip_prefix(['P', 'p'])?;
    let mut total = Duration::zero();
    let mut num = String::new();
    let mut in_time = false;
    for c in rest.chars() {
        match c.to_ascii_uppercase() {
            '0'..='9' => num.push(c),
            'T' => in_time = true,
            unit => {
                let n: i64 = num.parse().ok()?;
                num.clear();
                total += match (unit, in_time) {
                    ('W', false) => Duration::weeks(n),
                    ('D', false) => Duration::days(n),
                    ('H', true) => Duration::hours(n),
                    ('M', true) => Duration::minutes(n),
                    ('S', true) => Duration::seconds(n),
                    _ => return None,
                };
            }
        }
    }
    if !num.is_empty() {
        return None;
    }
    Some(if neg { -total } else { total })
}

/// IANA names, with or without a vendor prefix, and the Windows names
/// Outlook and Exchange feeds use most.
fn resolve_tzid(tzid: &str) -> Option<chrono_tz::Tz> {
    let tzid = tzid.trim();
    if let Ok(tz) = tzid.parse::<chrono_tz::Tz>() {
        return Some(tz);
    }
    // `/mozilla.org/20050126_1/Europe/Paris` → `Europe/Paris`.
    let segments: Vec<&str> = tzid.split('/').filter(|s| !s.is_empty()).collect();
    for n in [3, 2] {
        if segments.len() >= n {
            if let Ok(tz) = segments[segments.len() - n..]
                .join("/")
                .parse::<chrono_tz::Tz>()
            {
                return Some(tz);
            }
        }
    }
    let windows = match tzid {
        "Romance Standard Time" => "Europe/Paris",
        "W. Europe Standard Time" => "Europe/Berlin",
        "Central Europe Standard Time" => "Europe/Budapest",
        "Central European Standard Time" => "Europe/Warsaw",
        "GMT Standard Time" => "Europe/London",
        "Greenwich Standard Time" => "Atlantic/Reykjavik",
        "E. Europe Standard Time" => "Europe/Chisinau",
        "FLE Standard Time" => "Europe/Kiev",
        "Eastern Standard Time" => "America/New_York",
        "Central Standard Time" => "America/Chicago",
        "Mountain Standard Time" => "America/Denver",
        "Pacific Standard Time" => "America/Los_Angeles",
        "Tokyo Standard Time" => "Asia/Tokyo",
        "China Standard Time" => "Asia/Shanghai",
        "India Standard Time" => "Asia/Kolkata",
        "AUS Eastern Standard Time" => "Australia/Sydney",
        "UTC" | "Coordinated Universal Time" => "UTC",
        _ => return None,
    };
    windows.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    fn feed(events: &str) -> String {
        format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{events}END:VCALENDAR\r\n")
    }

    fn starts(occ: &[Occurrence]) -> Vec<String> {
        occ.iter().map(|o| o.starts_at.to_rfc3339()).collect()
    }

    #[test]
    fn reads_folded_escaped_single_events() {
        let body = feed(
            "BEGIN:VEVENT\r\nUID:a@x\r\nSUMMARY:Dentist\\, then\r\n  lunch\r\nLOCATION:12 rue X\\; Paris\r\n\
             DTSTART:20261005T080000Z\r\nDTEND:20261005T090000Z\r\n\
             BEGIN:VALARM\r\nSUMMARY:Alarm text\r\nEND:VALARM\r\nEND:VEVENT\r\n",
        );
        let occ = expand(
            &parse_events(&body),
            utc("2026-10-01T00:00:00Z"),
            utc("2026-11-01T00:00:00Z"),
            100,
        );
        assert_eq!(occ.len(), 1);
        assert_eq!(occ[0].title, "Dentist, then lunch");
        assert_eq!(occ[0].location.as_deref(), Some("12 rue X; Paris"));
        assert_eq!(occ[0].ends_at, utc("2026-10-05T09:00:00Z"));
        assert!(!occ[0].all_day);
    }

    #[test]
    fn honours_the_event_time_zone_across_daylight_saving() {
        // 09:00 in Paris is 07:00Z in summer and 08:00Z in winter.
        let body = feed(
            "BEGIN:VEVENT\r\nUID:w\r\nSUMMARY:Standup\r\nDTSTART;TZID=Europe/Paris:20261019T090000\r\n\
             DTEND;TZID=Europe/Paris:20261019T091500\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\nEND:VEVENT\r\n",
        );
        let occ = expand(
            &parse_events(&body),
            utc("2026-10-01T00:00:00Z"),
            utc("2026-12-01T00:00:00Z"),
            100,
        );
        assert_eq!(
            starts(&occ),
            [
                "2026-10-19T07:00:00+00:00",
                "2026-10-26T08:00:00+00:00",
                "2026-11-02T08:00:00+00:00"
            ]
        );
        assert_eq!(occ[1].ends_at - occ[1].starts_at, Duration::minutes(15));
    }

    #[test]
    fn exdates_and_overrides_replace_occurrences() {
        let body = feed(
            "BEGIN:VEVENT\r\nUID:r\r\nSUMMARY:Gym\r\nDTSTART:20261001T180000Z\r\nDURATION:PT1H\r\n\
             RRULE:FREQ=DAILY;UNTIL=20261005T180000Z\r\nEXDATE:20261002T180000Z\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:r\r\nRECURRENCE-ID:20261003T180000Z\r\nSUMMARY:Gym (moved)\r\n\
             DTSTART:20261003T200000Z\r\nDTEND:20261003T210000Z\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:r\r\nRECURRENCE-ID:20261004T180000Z\r\nSTATUS:CANCELLED\r\n\
             DTSTART:20261004T180000Z\r\nEND:VEVENT\r\n",
        );
        let occ = expand(
            &parse_events(&body),
            utc("2026-09-01T00:00:00Z"),
            utc("2026-11-01T00:00:00Z"),
            100,
        );
        assert_eq!(
            starts(&occ),
            [
                "2026-10-01T18:00:00+00:00",
                "2026-10-03T20:00:00+00:00",
                "2026-10-05T18:00:00+00:00"
            ]
        );
        assert_eq!(occ[1].title, "Gym (moved)");
    }

    #[test]
    fn all_day_events_and_date_until() {
        let body = feed(
            "BEGIN:VEVENT\r\nUID:h\r\nSUMMARY:Holidays\r\nDTSTART;VALUE=DATE:20261020\r\nDTEND;VALUE=DATE:20261023\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:b\r\nSUMMARY:Bins\r\nDTSTART;TZID=Europe/Paris:20261001T070000\r\n\
             RRULE:FREQ=WEEKLY;UNTIL=20261015\r\nEND:VEVENT\r\n",
        );
        let occ = expand(
            &parse_events(&body),
            utc("2026-10-01T00:00:00Z"),
            utc("2026-11-01T00:00:00Z"),
            100,
        );
        let holidays = occ.iter().find(|o| o.uid == "h").unwrap();
        assert!(holidays.all_day);
        assert_eq!(holidays.starts_at, utc("2026-10-20T00:00:00Z"));
        assert_eq!(holidays.ends_at, utc("2026-10-23T00:00:00Z"));
        // The date-only UNTIL includes Oct 15.
        assert_eq!(occ.iter().filter(|o| o.uid == "b").count(), 3);
    }

    #[test]
    fn window_limits_an_endless_series() {
        let body = feed(
            "BEGIN:VEVENT\r\nUID:d\r\nSUMMARY:Pill\r\nDTSTART:20200101T080000Z\r\nRRULE:FREQ=DAILY\r\nEND:VEVENT\r\n",
        );
        let occ = expand(
            &parse_events(&body),
            utc("2026-10-01T00:00:00Z"),
            utc("2026-10-08T00:00:00Z"),
            100,
        );
        assert_eq!(occ.len(), 7);
        let capped = expand(
            &parse_events(&body),
            utc("2026-10-01T00:00:00Z"),
            utc("2026-10-08T00:00:00Z"),
            3,
        );
        assert_eq!(capped.len(), 3);
    }

    #[test]
    fn a_long_event_started_before_the_window_still_shows() {
        let body = feed(
            "BEGIN:VEVENT\r\nUID:t\r\nSUMMARY:Trip\r\nDTSTART;VALUE=DATE:20260928\r\nDTEND;VALUE=DATE:20261004\r\n\
             RRULE:FREQ=YEARLY\r\nEND:VEVENT\r\n",
        );
        let occ = expand(
            &parse_events(&body),
            utc("2026-10-01T00:00:00Z"),
            utc("2026-11-01T00:00:00Z"),
            100,
        );
        assert_eq!(starts(&occ), ["2026-09-28T00:00:00+00:00"]);
    }

    #[test]
    fn unknown_zones_and_broken_rules_degrade_gracefully() {
        let body = feed(
            "BEGIN:VEVENT\r\nUID:u\r\nSUMMARY:Call\r\nDTSTART;TZID=Nowhere/Special:20261005T100000\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:v\r\nSUMMARY:Odd\r\nDTSTART:20261006T100000Z\r\nRRULE:FREQ=SOMETIMES\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:x\r\nSUMMARY:No start\r\nEND:VEVENT\r\n",
        );
        let occ = expand(
            &parse_events(&body),
            utc("2026-10-01T00:00:00Z"),
            utc("2026-11-01T00:00:00Z"),
            100,
        );
        assert_eq!(
            starts(&occ),
            ["2026-10-05T10:00:00+00:00", "2026-10-06T10:00:00+00:00"]
        );
    }

    #[test]
    fn prefixed_and_windows_zone_names() {
        assert_eq!(
            resolve_tzid("/mozilla.org/20050126_1/Europe/Paris"),
            Some(chrono_tz::Europe::Paris)
        );
        assert_eq!(
            resolve_tzid("Romance Standard Time"),
            Some(chrono_tz::Europe::Paris)
        );
        assert_eq!(
            resolve_tzid("America/Argentina/Buenos_Aires"),
            Some(chrono_tz::America::Argentina::Buenos_Aires)
        );
        assert_eq!(resolve_tzid("Nowhere"), None);
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("P1W"), Some(Duration::weeks(1)));
        assert_eq!(
            parse_duration("P1DT2H30M"),
            Some(Duration::hours(26) + Duration::minutes(30))
        );
        assert_eq!(parse_duration("-PT15M"), Some(-Duration::minutes(15)));
        assert_eq!(parse_duration("P1H"), None);
        assert_eq!(parse_duration("PT5"), None);
    }

    #[test]
    fn recognises_a_calendar() {
        assert!(looks_like_calendar("\u{feff}BEGIN:VCALENDAR\r\n"));
        assert!(!looks_like_calendar("<html>login</html>"));
    }
}
