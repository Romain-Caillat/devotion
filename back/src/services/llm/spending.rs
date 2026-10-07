//! intelligence/cap-model-spending — what the household's paid models
//! cost this month, and the cap that stops them.
//!
//! - A model that stays home (`egress == local`) is free and outside the
//!   cap. A remote model needs a price (`ModelSpec::price`, euros per
//!   million tokens) to be chosen or called.
//! - Each paid call counts what the provider reports it consumed
//!   (`ChatEvent::Usage`) times the price entered, rounded up to the
//!   micro-euro. A provider that reports nothing counts 0 and the call
//!   is flagged `reported = false` for the owner.
//! - One monthly cap for the whole household, set by the owner. Once
//!   the month's total reaches it, no paid call leaves until the next
//!   month or a higher cap (`LLM_SPENDING_CAP_REACHED`).
//! - The check runs before each call, the count after it: calls already
//!   in flight when the cap is crossed finish, so the total may pass the
//!   cap by what they cost. Never more than that.
//! - Journal: `model_spending_cap_changed` (from, to),
//!   `model_spending_cap_reached` (once per month and cap value).

use rust_decimal::Decimal;
use rust_decimal::prelude::{FromPrimitive, ToPrimitive};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use super::Purpose;
use super::providers::ModelPrice;
use super::types::{LlmError, LlmErrorCode, Usage};
use crate::db::llm_spending as db;
use crate::error::AppError;
use crate::services::audit_service::{self, Actor, AuditEvent};

/// Highest cap the owner may set, in euros.
pub const MAX_CAP_EUROS: i64 = 100_000;
const MICROS_PER_EURO: i64 = 1_000_000;

/// What `usage` costs at `price`, in micro-euros (rounded up). A price
/// per million tokens is exactly a cost in micro-euros per token.
/// Input read from the provider's cache costs its cache-read price, input
/// written to it its cache-write price (`ModelPrice` says what an
/// unpriced cache costs); the rest of the input costs the input price.
pub fn cost_micros(price: ModelPrice, usage: Usage) -> i64 {
    let per_token = |p: f64| Decimal::from_f64(p).unwrap_or_default().round_dp(4);
    let input = per_token(price.input);
    let read_price = price.cache_read.map(per_token).unwrap_or(input);
    let write_price = price
        .cache_write
        .map(per_token)
        .unwrap_or(input * Decimal::new(125, 2));
    let all_input = usage.input_tokens.unwrap_or(0);
    // A provider's parts never exceed its total; if one did, the total wins.
    let read = usage.cache_read_tokens.unwrap_or(0).min(all_input);
    let write = usage.cache_write_tokens.unwrap_or(0).min(all_input - read);
    let plain = all_input - read - write;
    let cost = Decimal::from(plain) * input
        + Decimal::from(read) * read_price
        + Decimal::from(write) * write_price
        + Decimal::from(usage.output_tokens.unwrap_or(0)) * per_token(price.output);
    cost.ceil().to_i64().unwrap_or(i64::MAX)
}

/// True when this month's total is at the cap; journals the cap
/// reached the first time it is found so.
pub async fn cap_reached(pool: &PgPool, user_id: Uuid) -> Result<bool, AppError> {
    let cap = db::cap(pool).await?;
    let total = db::month_totals(pool, None).await?.total_micros;
    if total >= cap {
        note_reached(pool, user_id, cap, total).await;
        return Ok(true);
    }
    Ok(false)
}

pub fn cap_reached_error() -> LlmError {
    LlmError::new(LlmErrorCode::SpendingCapReached, "monthly cap reached")
}

async fn note_reached(pool: &PgPool, user_id: Uuid, cap: i64, total: i64) {
    match db::mark_cap_reached(pool, cap).await {
        Ok(true) => {
            audit_service::record(
                pool,
                AuditEvent::ModelSpendingCapReached,
                Actor::user(user_id),
                None,
                json!({ "capMicros": cap, "totalMicros": total }),
            )
            .await
        }
        Ok(false) => {}
        Err(e) => tracing::error!(error = ?e, "cap reached NOT marked"),
    }
}

/// Count one paid call. Never fails the caller: the call happened.
pub async fn record(
    pool: &PgPool,
    user_id: Uuid,
    purpose: Purpose,
    provider_id: Uuid,
    model_id: &str,
    price: ModelPrice,
    usage: Usage,
) {
    let reported = usage.is_reported();
    if !reported {
        tracing::warn!(%provider_id, model = model_id, "provider reported no usage; the call counts 0");
    }
    let as_i64 = |t: Option<u64>| t.unwrap_or(0).min(i64::MAX as u64) as i64;
    let write = db::UsageWrite {
        user_id,
        purpose: purpose.as_wire_str(),
        provider_id,
        model_id,
        input_tokens: as_i64(usage.input_tokens),
        output_tokens: as_i64(usage.output_tokens),
        cache_read_tokens: as_i64(usage.cache_read_tokens),
        cache_write_tokens: as_i64(usage.cache_write_tokens),
        reported,
        cost_micros: cost_micros(price, usage),
    };
    if let Err(e) = db::insert_usage(pool, write).await {
        tracing::error!(error = ?e, "model usage NOT recorded");
        return;
    }
    if let (Ok(cap), Ok(totals)) = (db::cap(pool).await, db::month_totals(pool, None).await)
        && totals.total_micros >= cap
    {
        note_reached(pool, user_id, cap, totals.total_micros).await;
    }
}

/// The owner's view of the month.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HouseholdSpending {
    pub cap_micros: i64,
    pub month_total_micros: i64,
    pub cap_reached: bool,
    /// Paid calls whose provider reported no consumption (counted 0).
    pub unreported_calls: i64,
    /// Input tokens of the month's paid calls, and the part of them the
    /// providers read from their cache (intelligence/cache-model-calls).
    pub month_input_tokens: i64,
    pub month_cache_read_tokens: i64,
    pub by_person: Vec<PersonShare>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonShare {
    /// `None`: a member since removed.
    pub user_id: Option<Uuid>,
    pub email: Option<String>,
    pub month_total_micros: i64,
}

/// What each person sees: their own share, and whether the household is
/// at its cap (why their questions are refused).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MySpending {
    pub month_total_micros: i64,
    pub cap_reached: bool,
}

pub async fn household(pool: &PgPool) -> Result<HouseholdSpending, AppError> {
    let cap = db::cap(pool).await?;
    let totals = db::month_totals(pool, None).await?;
    let mut by_person = Vec::new();
    for (user_id, email, micros) in db::month_by_person(pool).await? {
        by_person.push(PersonShare {
            user_id,
            email,
            month_total_micros: micros,
        });
    }
    Ok(HouseholdSpending {
        cap_micros: cap,
        month_total_micros: totals.total_micros,
        cap_reached: totals.total_micros >= cap,
        unreported_calls: totals.unreported_calls,
        month_input_tokens: totals.input_tokens,
        month_cache_read_tokens: totals.cache_read_tokens,
        by_person,
    })
}

pub async fn mine(pool: &PgPool, user_id: Uuid) -> Result<MySpending, AppError> {
    let cap = db::cap(pool).await?;
    let household = db::month_totals(pool, None).await?.total_micros;
    let mine = db::month_totals(pool, Some(user_id)).await?.total_micros;
    Ok(MySpending {
        month_total_micros: mine,
        cap_reached: household >= cap,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CapPatch {
    /// Euros, two decimals at most.
    pub monthly_cap_euros: f64,
}

pub async fn set_cap(
    pool: &PgPool,
    owner_id: Uuid,
    patch: CapPatch,
) -> Result<HouseholdSpending, AppError> {
    let euros = patch.monthly_cap_euros;
    let cents = (euros * 100.0).round();
    if !euros.is_finite()
        || euros < 0.0
        || euros > MAX_CAP_EUROS as f64
        || (euros * 100.0 - cents).abs() > 1e-6
    {
        return Err(AppError::refused(
            "VALIDATION_ERROR_LLM_SPENDING_CAP",
            "the cap must be between 0 and 100000 euros, in cents",
        )
        .with("max", MAX_CAP_EUROS));
    }
    let cap_micros = cents as i64 * (MICROS_PER_EURO / 100);
    let previous = db::set_cap(pool, cap_micros).await?;
    if previous != cap_micros {
        audit_service::record(
            pool,
            AuditEvent::ModelSpendingCapChanged,
            Actor::user(owner_id),
            None,
            json!({ "fromMicros": previous, "toMicros": cap_micros }),
        )
        .await;
    }
    household(pool).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_per_million_tokens_is_micro_euros_per_token_rounded_up() {
        let price = ModelPrice {
            input: 3.0,
            output: 15.0,
            cache_read: None,
            cache_write: None,
        };
        let usage = Usage {
            input_tokens: Some(1_000_000),
            output_tokens: Some(1_000),
            ..Default::default()
        };
        // 3 € + 0.015 €
        assert_eq!(cost_micros(price, usage), 3_015_000);
        let tiny = ModelPrice {
            input: 0.0001,
            output: 0.0,
            cache_read: None,
            cache_write: None,
        };
        let one = Usage {
            input_tokens: Some(1),
            ..Default::default()
        };
        assert_eq!(
            cost_micros(tiny, one),
            1,
            "a fraction of a micro-euro still counts"
        );
        assert_eq!(cost_micros(price, Usage::default()), 0);
    }

    #[test]
    fn cached_input_costs_the_cache_prices_and_the_rest_the_input_price() {
        let price = ModelPrice {
            input: 0.68,
            output: 2.09,
            cache_read: Some(0.07),
            cache_write: Some(0.85),
        };
        // 1M input: 600k read, 100k written, 300k plain; 10k output.
        let usage = Usage {
            input_tokens: Some(1_000_000),
            output_tokens: Some(10_000),
            cache_read_tokens: Some(600_000),
            cache_write_tokens: Some(100_000),
        };
        // 300k × 0.68 + 600k × 0.07 + 100k × 0.85 + 10k × 2.09
        assert_eq!(
            cost_micros(price, usage),
            204_000 + 42_000 + 85_000 + 20_900
        );
    }

    #[test]
    fn an_unpriced_cache_reads_at_the_input_price_and_writes_above_it() {
        let price = ModelPrice {
            input: 1.0,
            output: 0.0,
            cache_read: None,
            cache_write: None,
        };
        let usage = Usage {
            input_tokens: Some(1_000),
            cache_read_tokens: Some(400),
            cache_write_tokens: Some(400),
            ..Default::default()
        };
        // 200 plain + 400 read at 1 + 400 written at 1.25
        assert_eq!(cost_micros(price, usage), 200 + 400 + 500);
    }

    #[test]
    fn cache_parts_larger_than_the_input_are_held_to_it() {
        let price = ModelPrice {
            input: 1.0,
            output: 0.0,
            cache_read: Some(0.0),
            cache_write: None,
        };
        let usage = Usage {
            input_tokens: Some(100),
            cache_read_tokens: Some(80),
            cache_write_tokens: Some(80),
            ..Default::default()
        };
        // 80 read for free, the 20 left written at 1.25.
        assert_eq!(cost_micros(price, usage), 25);
    }
}
