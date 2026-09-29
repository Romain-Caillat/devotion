//! platform/adapt-mobile-layout — one paging shape for every list route.
//!
//! A list route takes `?cursor=&limit=` and answers
//! `{ "data": [...], "nextCursor": "..." | null }`. The cursor is
//! opaque to the client: it is the sort key of the last item returned,
//! encoded, and it is only ever built from an item the caller was
//! actually given (see [`fill_visible`]) — a cursor built from a row the
//! caller may not read would leak that row's id.
//!
//! Each route keys its cursor on a unique total order (the row id breaks
//! every tie), so a page boundary falling between two equal sort values
//! neither repeats nor skips a row.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::AppError;

/// What a list route answers when the client names no `limit`: generous
/// enough that a household install fits in one page.
pub const DEFAULT_LIMIT: i64 = 500;
/// Hard ceiling on one page, whatever the client asks.
pub const MAX_LIMIT: i64 = 1000;
/// Smallest batch [`fill_visible`] reads at once.
const MIN_SCAN: i64 = 256;

/// A validated page request: where to resume, and how many items.
#[derive(Debug, Clone)]
pub struct Pagination<K> {
    pub after: Option<K>,
    pub limit: i64,
}

impl<K: DeserializeOwned> Pagination<K> {
    /// Parse `cursor` / `limit` with the shared defaults.
    pub fn parse(cursor: Option<&str>, limit: Option<i64>) -> Result<Self, AppError> {
        Self::parse_with(cursor, limit, DEFAULT_LIMIT, MAX_LIMIT)
    }

    /// Same, with a route's own default and ceiling (the audit journal
    /// pages by fifty).
    pub fn parse_with(
        cursor: Option<&str>,
        limit: Option<i64>,
        default: i64,
        max: i64,
    ) -> Result<Self, AppError> {
        let limit = limit.unwrap_or(default);
        if !(1..=max).contains(&limit) {
            return Err(AppError::ValidationError(format!(
                "limit must be between 1 and {max}"
            )));
        }
        let after = match cursor {
            None => None,
            Some(c) => Some(decode_cursor(c)?),
        };
        Ok(Self { after, limit })
    }
}

/// One page of a list, as the routes answer it.
#[derive(Debug, Clone)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<String>,
}

pub fn encode_cursor<K: Serialize>(key: &K) -> String {
    // Serialising a plain key tuple cannot fail.
    let json = serde_json::to_vec(key).unwrap_or_default();
    URL_SAFE_NO_PAD.encode(json)
}

pub fn decode_cursor<K: DeserializeOwned>(cursor: &str) -> Result<K, AppError> {
    let invalid = || AppError::ValidationError("Invalid cursor".into());
    let bytes = URL_SAFE_NO_PAD.decode(cursor).map_err(|_| invalid())?;
    serde_json::from_slice(&bytes).map_err(|_| invalid())
}

/// Cut `limit + 1` fetched rows down to one page: the extra row only
/// says that another page exists.
pub fn page_of<T, K: Serialize>(mut rows: Vec<T>, limit: i64, key_of: impl Fn(&T) -> K) -> Page<T> {
    let limit = limit.max(0) as usize;
    let more = rows.len() > limit;
    rows.truncate(limit);
    let next_cursor = if more {
        rows.last().map(|r| encode_cursor(&key_of(r)))
    } else {
        None
    };
    Page {
        items: rows,
        next_cursor,
    }
}

/// Fill one page of rows the caller may read, when readability is only
/// known after the SQL: fetch a batch after the cursor, keep what
/// `keep` lets through, and go on until the page is full or the table
/// runs out. Hidden rows therefore never shorten a page, and the next
/// cursor is the key of the last row *returned*.
pub async fn fill_visible<T, K, F, FFut, V, VFut>(
    page: &Pagination<K>,
    mut fetch: F,
    mut keep: V,
    key_of: impl Fn(&T) -> K,
) -> Result<Page<T>, AppError>
where
    K: Serialize + Clone,
    F: FnMut(Option<K>, i64) -> FFut,
    FFut: Future<Output = Result<Vec<T>, AppError>>,
    V: FnMut(Vec<T>) -> VFut,
    VFut: Future<Output = Vec<T>>,
{
    let want = page.limit as usize + 1;
    // Scan in batches of at least `MIN_SCAN` rows: a reader who may see
    // only a few rows of a large table would otherwise pay one query per
    // two rows scanned. Rows read past the page are simply read again by
    // the next request.
    let batch_size = (page.limit + 1).max(MIN_SCAN);
    let mut out: Vec<T> = Vec::new();
    let mut after = page.after.clone();
    loop {
        let batch = fetch(after.clone(), batch_size).await?;
        let exhausted = (batch.len() as i64) < batch_size;
        if let Some(last) = batch.last() {
            after = Some(key_of(last));
        }
        out.extend(keep(batch).await);
        if out.len() >= want || exhausted {
            break;
        }
    }
    Ok(page_of(out, page.limit, key_of))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_round_trips_and_rejects_garbage() {
        let key = (true, 1.5_f64, uuid::Uuid::from_u128(7));
        let back: (bool, f64, uuid::Uuid) = decode_cursor(&encode_cursor(&key)).unwrap();
        assert_eq!(back, key);
        assert!(decode_cursor::<(bool, f64, uuid::Uuid)>("not a cursor!").is_err());
        assert!(decode_cursor::<(bool, f64, uuid::Uuid)>(&encode_cursor(&"x")).is_err());
    }

    #[test]
    fn float_bits_survive_the_cursor_exactly() {
        // Neighbouring floats, and the non-finite ones JSON cannot carry
        // as numbers: the tree cursor keeps the bit pattern.
        for x in [
            1.4999999999999998_f64,
            0.1 + 0.2,
            f64::NAN,
            f64::INFINITY,
            -0.0,
        ] {
            for bits in [x.to_bits(), x.to_bits().wrapping_add(1)] {
                let key = (false, bits, uuid::Uuid::from_u128(1));
                let back: (bool, u64, uuid::Uuid) = decode_cursor(&encode_cursor(&key)).unwrap();
                assert_eq!(back.1, bits);
            }
        }
    }

    #[test]
    fn limit_outside_bounds_is_refused() {
        assert!(Pagination::<i64>::parse(None, Some(0)).is_err());
        assert!(Pagination::<i64>::parse(None, Some(MAX_LIMIT + 1)).is_err());
        assert_eq!(
            Pagination::<i64>::parse(None, None).unwrap().limit,
            DEFAULT_LIMIT
        );
    }

    #[tokio::test]
    async fn hidden_rows_never_shorten_a_page() {
        // Rows 1..=20; only multiples of 5 are readable. A page of 2
        // must still hold two readable rows, and resume after them.
        let fetch = |after: Option<i64>, n: i64| async move {
            let start = after.unwrap_or(0);
            Ok::<_, AppError>((start + 1..=20).take(n as usize).collect::<Vec<i64>>())
        };
        let keep = |rows: Vec<i64>| async move {
            rows.into_iter()
                .filter(|r| r % 5 == 0)
                .collect::<Vec<i64>>()
        };
        let first = fill_visible(
            &Pagination {
                after: None,
                limit: 2,
            },
            fetch,
            keep,
            |r| *r,
        )
        .await
        .unwrap();
        assert_eq!(first.items, vec![5, 10]);
        let cursor = first.next_cursor.expect("a next page");
        let second = fill_visible(
            &Pagination::parse(Some(&cursor), Some(2)).unwrap(),
            fetch,
            keep,
            |r| *r,
        )
        .await
        .unwrap();
        assert_eq!(second.items, vec![15, 20]);
        assert_eq!(second.next_cursor, None);
    }
}
