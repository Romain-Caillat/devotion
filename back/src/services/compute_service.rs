//! `databases/compute-columns` — Formula and Rollup columns.
//!
//! Computed values are **never stored**. They are evaluated on every
//! read, for the caller doing the read:
//! - a formula can use `now()` / `today()`, so a stored value would go
//!   stale without any write to trigger a recompute;
//! - a rollup aggregates entries of another database, and it must only
//!   count the entries *this caller* may read. A stored value would be
//!   the same for everyone and leak the rest.
//!
//! Expressions are evaluated by Rhai (MIT/Apache-2.0) in expression-only
//! mode with hard operation / depth / size caps (see `build_engine`).
//! What stays ours: resolving `prop("Column")` references, the
//! dependency order inside one database, refusing self and circular
//! references, and the rollup back-reference walk.
//!
//! Evaluation order for one database:
//! 1. "local" formulas — those that (transitively) read no rollup;
//! 2. rollups — they may read a stored column or a local formula of the
//!    source database, never a rollup (so there is no cross-database
//!    recursion at all);
//! 3. the remaining formulas.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::str::FromStr;
use std::sync::{Arc, LazyLock};

use chrono::{DateTime, Datelike, Duration, Months, TimeZone, Utc};
use devotion_shared::models::block::BlockType;
use devotion_shared::models::property::{Aggregate, Property, PropertyType, RollupConfig};
use devotion_shared::models::view::{FilterOperator, Sort, SortDirection};
use regex::Regex;
use rhai::{AST, Array, Dynamic, Engine, EvalAltResult, ImmutableString};
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::blocks::{self, BlockRow};
use crate::error::AppError;
use crate::services::auth::CallerIdentity;
use crate::services::permission_service::{self, PermissionGraph};

/// Longest formula accepted, in characters.
pub const MAX_FORMULA_LEN: usize = 2_000;

/// Largest text a formula may produce, in bytes (Rhai's own cap is set
/// to the same value for its built-ins).
const MAX_TEXT_BYTES: usize = 10_000;

/// Who is reading. Rollups only see the linked entries this caller may
/// read (users through their tuples, guests through their share scope).
#[derive(Clone)]
pub struct Viewer {
    pub graph: Arc<PermissionGraph>,
    pub caller: CallerIdentity,
}

impl Viewer {
    pub fn new(graph: Arc<PermissionGraph>, caller: CallerIdentity) -> Self {
        Self { graph, caller }
    }

    async fn can_read(&self, id: Uuid) -> bool {
        permission_service::ensure_can_read(&self.graph, &self.caller, id)
            .await
            .is_ok()
    }
}

// ============================================================
// Engine
// ============================================================

/// A date inside a formula. Stored dates are UTC instants.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
struct FDate(DateTime<Utc>);

type RhaiResult<T> = Result<T, Box<EvalAltResult>>;

thread_local! {
    /// The column values the formula being evaluated may read, keyed by
    /// lowercased name. Set for the duration of one synchronous
    /// evaluation only (see `eval_formula`); `prop()` reads it.
    static ROW: RefCell<Option<HashMap<String, Dynamic>>> = const { RefCell::new(None) };
}

static ENGINE: LazyLock<Engine> = LazyLock::new(build_engine);

static PROP_REF: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"\bprop\s*\(\s*"([^"]*)"\s*\)"#).expect("static regex"));

static ISO_DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?Z$").expect("static regex")
});

/// A computed cell that failed. It travels as `{"error", "code",
/// "params"}` in the cell: the screen shows the translated text of
/// `code` filled with `params`; the English `error` is for logs and the
/// API. Codes: `COMPUTE_<CASE>`.
#[derive(Debug, Clone)]
struct CellError {
    code: String,
    message: String,
    params: serde_json::Map<String, Value>,
}

impl CellError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        CellError {
            code: code.to_string(),
            message: message.into(),
            params: Default::default(),
        }
    }

    fn with(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.params.insert(key.to_string(), value.into());
        self
    }
}

impl From<CellError> for Box<EvalAltResult> {
    fn from(e: CellError) -> Self {
        Box::new(EvalAltResult::ErrorRuntime(
            Dynamic::from(e),
            rhai::Position::NONE,
        ))
    }
}

fn err<T>(e: CellError) -> RhaiResult<T> {
    Err(e.into())
}

fn unknown_unit(unit: &str) -> CellError {
    CellError::new(
        "COMPUTE_UNKNOWN_UNIT",
        format!("unknown unit '{unit}' (use days, weeks, months, years, hours or minutes)"),
    )
    .with("unit", unit)
}

fn date_out_of_range() -> CellError {
    CellError::new("COMPUTE_DATE_OUT_OF_RANGE", "date out of range")
}

fn text_too_long() -> CellError {
    CellError::new("COMPUTE_TEXT_TOO_LONG", "text too long")
}

fn num(d: &Dynamic) -> RhaiResult<f64> {
    if let Some(f) = d.clone().try_cast::<f64>() {
        return Ok(f);
    }
    if let Some(i) = d.clone().try_cast::<i64>() {
        return Ok(i as f64);
    }
    err(CellError::new(
        "COMPUTE_EXPECTED_NUMBER",
        format!("expected a number, got {}", d.type_name()),
    ))
}

fn date_arg(d: &Dynamic) -> RhaiResult<DateTime<Utc>> {
    if let Some(FDate(dt)) = d.clone().try_cast::<FDate>() {
        return Ok(dt);
    }
    if let Some(s) = d.clone().try_cast::<ImmutableString>() {
        return parse_date(&s).ok_or_else(|| {
            CellError::new("COMPUTE_NOT_A_DATE", format!("'{s}' is not a date"))
                .with("value", s.to_string())
                .into()
        });
    }
    err(CellError::new(
        "COMPUTE_EXPECTED_DATE",
        format!("expected a date, got {}", d.type_name()),
    ))
}

fn parse_date(s: &str) -> Option<DateTime<Utc>> {
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(dt.with_timezone(&Utc));
    }
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .map(|dt| Utc.from_utc_datetime(&dt))
}

fn is_empty_dynamic(d: &Dynamic) -> bool {
    if d.is_unit() {
        return true;
    }
    if let Some(s) = d.clone().try_cast::<ImmutableString>() {
        return s.trim().is_empty();
    }
    if let Some(a) = d.clone().try_cast::<Array>() {
        return a.is_empty();
    }
    false
}

fn to_text(d: &Dynamic) -> String {
    if d.is_unit() {
        return String::new();
    }
    if let Some(FDate(dt)) = d.clone().try_cast::<FDate>() {
        return iso(dt);
    }
    if let Some(f) = d.clone().try_cast::<f64>() {
        return format_number(f);
    }
    d.to_string()
}

fn format_number(f: f64) -> String {
    if f.fract() == 0.0 && f.abs() < 9.0e15 {
        format!("{}", f as i64)
    } else {
        format!("{f}")
    }
}

fn iso(dt: DateTime<Utc>) -> String {
    dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn unit_duration(n: f64, unit: &str, from: DateTime<Utc>) -> RhaiResult<DateTime<Utc>> {
    // `as` saturates; the `try_*` constructors refuse what `Duration`
    // cannot hold (the plain ones panic).
    let whole = n.trunc() as i64;
    let add = |d: Option<Duration>| d.and_then(|d| from.checked_add_signed(d));
    let out = match unit.to_lowercase().as_str() {
        "minutes" | "minute" => add(Duration::try_minutes(whole)),
        "hours" | "hour" => add(Duration::try_hours(whole)),
        "days" | "day" => add(Duration::try_days(whole)),
        "weeks" | "week" => add(Duration::try_weeks(whole)),
        "months" | "month" | "years" | "year" => {
            let months = if unit.starts_with('y') {
                whole.checked_mul(12)
            } else {
                Some(whole)
            };
            let Some(months) = months else {
                return err(date_out_of_range());
            };
            let m = Months::new(months.unsigned_abs().min(u32::MAX as u64) as u32);
            if months >= 0 {
                from.checked_add_months(m)
            } else {
                from.checked_sub_months(m)
            }
        }
        other => return err(unknown_unit(other)),
    };
    out.ok_or_else(|| date_out_of_range().into())
}

fn between(a: DateTime<Utc>, b: DateTime<Utc>, unit: &str) -> RhaiResult<f64> {
    let secs = (a - b).num_seconds() as f64;
    let v = match unit.to_lowercase().as_str() {
        "minutes" | "minute" => secs / 60.0,
        "hours" | "hour" => secs / 3_600.0,
        "days" | "day" => secs / 86_400.0,
        "weeks" | "week" => secs / 604_800.0,
        "months" | "month" | "years" | "year" => {
            let mut months =
                (a.year() as i64 - b.year() as i64) * 12 + (a.month() as i64 - b.month() as i64);
            // A month only counts once its day is reached.
            if months > 0 && (a.day(), a.time()) < (b.day(), b.time()) {
                months -= 1;
            } else if months < 0 && (a.day(), a.time()) > (b.day(), b.time()) {
                months += 1;
            }
            if unit.starts_with('y') {
                (months / 12) as f64
            } else {
                months as f64
            }
        }
        other => return err(unknown_unit(other)),
    };
    Ok(v.trunc())
}

fn build_engine() -> Engine {
    let mut e = Engine::new();
    // Sandbox: a formula is untrusted input evaluated on the server.
    e.set_max_operations(20_000);
    e.set_max_expr_depths(40);
    e.set_max_string_size(MAX_TEXT_BYTES);
    e.set_max_array_size(1_000);
    e.set_max_map_size(100);
    e.set_max_strings_interned(0);
    e.disable_symbol("eval");
    e.on_print(|_| {});
    e.on_debug(|_, _, _| {});
    e.set_strict_variables(true);

    e.register_type_with_name::<FDate>("date");
    e.register_fn("to_string", |d: &mut FDate| iso(d.0));
    e.register_fn("to_debug", |d: &mut FDate| iso(d.0));
    e.register_fn("==", |a: FDate, b: FDate| a == b);
    e.register_fn("!=", |a: FDate, b: FDate| a != b);
    e.register_fn("<", |a: FDate, b: FDate| a < b);
    e.register_fn("<=", |a: FDate, b: FDate| a <= b);
    e.register_fn(">", |a: FDate, b: FDate| a > b);
    e.register_fn(">=", |a: FDate, b: FDate| a >= b);
    e.register_fn("-", |a: FDate, b: FDate| between(a.0, b.0, "days"));
    // Text + date / date + text concatenate like any other value.
    e.register_fn("+", |a: ImmutableString, b: FDate| {
        format!("{a}{}", iso(b.0))
    });
    e.register_fn("+", |a: FDate, b: ImmutableString| {
        format!("{}{b}", iso(a.0))
    });

    e.register_fn("prop", |name: &str| -> RhaiResult<Dynamic> {
        ROW.with(|row| {
            let row = row.borrow();
            let Some(row) = row.as_ref() else {
                return err(CellError::new("COMPUTE_NO_ENTRY", "no entry in scope"));
            };
            match row.get(&name.to_lowercase()) {
                Some(v) => Ok(v.clone()),
                None => err(CellError::new(
                    "COMPUTE_UNKNOWN_COLUMN",
                    format!("no column named \"{name}\" is available here"),
                )
                .with("column", name)),
            }
        })
    });

    // Conditions.
    e.register_fn(
        "if_else",
        |c: bool, a: Dynamic, b: Dynamic| if c { a } else { b },
    );
    e.register_fn("empty", |d: Dynamic| is_empty_dynamic(&d));

    // Numbers — every column number is a float, so mixed int/float args
    // are coerced here rather than surfacing "function not found".
    e.register_fn("abs", |a: Dynamic| -> RhaiResult<f64> {
        Ok(num(&a)?.abs())
    });
    e.register_fn("floor", |a: Dynamic| -> RhaiResult<f64> {
        Ok(num(&a)?.floor())
    });
    e.register_fn("ceil", |a: Dynamic| -> RhaiResult<f64> {
        Ok(num(&a)?.ceil())
    });
    e.register_fn("round", |a: Dynamic| -> RhaiResult<f64> {
        Ok(num(&a)?.round())
    });
    e.register_fn("round", |a: Dynamic, digits: i64| -> RhaiResult<f64> {
        let p = 10f64.powi(digits.clamp(0, 10) as i32);
        Ok((num(&a)? * p).round() / p)
    });
    e.register_fn("min", |a: Dynamic, b: Dynamic| -> RhaiResult<f64> {
        Ok(num(&a)?.min(num(&b)?))
    });
    e.register_fn("max", |a: Dynamic, b: Dynamic| -> RhaiResult<f64> {
        Ok(num(&a)?.max(num(&b)?))
    });
    e.register_fn("number", |a: Dynamic| -> RhaiResult<Dynamic> {
        if a.is_unit() {
            return Ok(Dynamic::UNIT);
        }
        if let Ok(n) = num(&a) {
            return Ok(Dynamic::from_float(n));
        }
        if let Some(b) = a.clone().try_cast::<bool>() {
            return Ok(Dynamic::from_float(if b { 1.0 } else { 0.0 }));
        }
        let s = to_text(&a);
        match s.trim().replace(',', ".").parse::<f64>() {
            Ok(n) if n.is_finite() => Ok(Dynamic::from_float(n)),
            _ => err(
                CellError::new("COMPUTE_NOT_A_NUMBER", format!("'{s}' is not a number"))
                    .with("value", s.clone()),
            ),
        }
    });

    // Text.
    e.register_fn("text", |a: Dynamic| to_text(&a));
    e.register_fn("upper", |a: Dynamic| to_text(&a).to_uppercase());
    e.register_fn("lower", |a: Dynamic| to_text(&a).to_lowercase());
    e.register_fn("trim", |a: Dynamic| to_text(&a).trim().to_string());
    e.register_fn("length", |a: Dynamic| -> i64 {
        if let Some(arr) = a.clone().try_cast::<Array>() {
            return arr.len() as i64;
        }
        to_text(&a).chars().count() as i64
    });
    e.register_fn("contains", |a: Dynamic, needle: Dynamic| -> bool {
        let n = to_text(&needle).to_lowercase();
        if let Some(arr) = a.clone().try_cast::<Array>() {
            return arr.iter().any(|x| to_text(x).to_lowercase() == n);
        }
        to_text(&a).to_lowercase().contains(&n)
    });
    // Native functions are outside Rhai's size caps: compute the output
    // size first so a crafted formula cannot allocate megabytes per row.
    e.register_fn(
        "replace_all",
        |a: Dynamic, from: &str, to: &str| -> RhaiResult<String> {
            let s = to_text(&a);
            if from.is_empty() {
                return Ok(s);
            }
            let hits = s.matches(from).count();
            let size = s.len() - hits * from.len() + hits * to.len();
            if size > MAX_TEXT_BYTES {
                return err(text_too_long());
            }
            Ok(s.replace(from, to))
        },
    );
    e.register_fn("join", |a: Array, sep: &str| -> RhaiResult<String> {
        let parts: Vec<String> = a.iter().map(to_text).collect();
        let size = parts.iter().map(String::len).sum::<usize>()
            + sep.len() * parts.len().saturating_sub(1);
        if size > MAX_TEXT_BYTES {
            return err(text_too_long());
        }
        Ok(parts.join(sep))
    });

    // Dates.
    e.register_fn("now", || FDate(Utc::now()));
    e.register_fn("today", || {
        let d = Utc::now()
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .expect("midnight");
        FDate(Utc.from_utc_datetime(&d))
    });
    e.register_fn("date", |a: Dynamic| -> RhaiResult<FDate> {
        Ok(FDate(date_arg(&a)?))
    });
    e.register_fn(
        "date_add",
        |d: Dynamic, n: Dynamic, unit: &str| -> RhaiResult<FDate> {
            Ok(FDate(unit_duration(num(&n)?, unit, date_arg(&d)?)?))
        },
    );
    e.register_fn(
        "date_subtract",
        |d: Dynamic, n: Dynamic, unit: &str| -> RhaiResult<FDate> {
            Ok(FDate(unit_duration(-num(&n)?, unit, date_arg(&d)?)?))
        },
    );
    e.register_fn(
        "date_between",
        |a: Dynamic, b: Dynamic, unit: &str| -> RhaiResult<f64> {
            between(date_arg(&a)?, date_arg(&b)?, unit)
        },
    );
    e.register_fn("year", |d: Dynamic| -> RhaiResult<i64> {
        Ok(date_arg(&d)?.year() as i64)
    });
    e.register_fn("month", |d: Dynamic| -> RhaiResult<i64> {
        Ok(date_arg(&d)?.month() as i64)
    });
    e.register_fn("day", |d: Dynamic| -> RhaiResult<i64> {
        Ok(date_arg(&d)?.day() as i64)
    });
    e.register_fn("weekday", |d: Dynamic| -> RhaiResult<i64> {
        Ok(date_arg(&d)?.weekday().number_from_monday() as i64)
    });
    e.register_fn(
        "format_date",
        |d: Dynamic, fmt: &str| -> RhaiResult<String> {
            use chrono::format::{Item, StrftimeItems};
            let items: Vec<Item> = StrftimeItems::new(fmt).collect();
            // chrono panics when Display meets an invalid specifier; refuse it first.
            if items.iter().any(|i| matches!(i, Item::Error)) || fmt.len() > 100 {
                return err(CellError::new(
                    "COMPUTE_INVALID_DATE_FORMAT",
                    format!("invalid date format '{fmt}'"),
                )
                .with("format", fmt));
            }
            Ok(date_arg(&d)?
                .format_with_items(items.into_iter())
                .to_string())
        },
    );
    e
}

/// The column names a formula references through `prop("…")`, in order
/// of first appearance. Only literal names count: a computed name
/// (`prop("A" + x)`) is not a dependency and fails at evaluation, which
/// keeps cycle detection sound.
pub fn formula_references(src: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for cap in PROP_REF.captures_iter(src) {
        let name = cap[1].to_string();
        if seen.insert(name.to_lowercase()) {
            out.push(name);
        }
    }
    out
}

fn compile(src: &str) -> Result<AST, String> {
    ENGINE.compile_expression(src).map_err(|e| e.to_string())
}

fn eval_formula(ast: &AST, row: HashMap<String, Dynamic>) -> Result<Dynamic, CellError> {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            ROW.with(|r| *r.borrow_mut() = None);
        }
    }
    ROW.with(|r| *r.borrow_mut() = Some(row));
    let _reset = Reset;
    ENGINE.eval_ast::<Dynamic>(ast).map_err(|e| clean_error(&e))
}

fn clean_error(e: &EvalAltResult) -> CellError {
    // Drop Rhai's "(line 1, position 5)" suffix: formulas are one line.
    let plain = |e: &EvalAltResult| {
        let s = e.to_string();
        match s.find(" (line ") {
            Some(i) => s[..i].to_string(),
            None => s,
        }
    };
    match e {
        EvalAltResult::ErrorInFunctionCall(_, _, inner, _) => clean_error(inner),
        EvalAltResult::ErrorRuntime(v, _) => match v.clone().try_cast::<CellError>() {
            Some(c) => c,
            None => CellError::new("COMPUTE_EVAL_FAILED", v.to_string()),
        },
        EvalAltResult::ErrorTooManyOperations(_) => CellError::new(
            "COMPUTE_TOO_LONG_TO_EVALUATE",
            "formula is too long to evaluate",
        ),
        EvalAltResult::ErrorDataTooLarge(..) => text_too_long(),
        EvalAltResult::ErrorArithmetic(..) => CellError::new("COMPUTE_ARITHMETIC", plain(e)),
        other => CellError::new("COMPUTE_EVAL_FAILED", plain(other)),
    }
}

fn dynamic_to_json(d: Dynamic) -> Result<Value, CellError> {
    if d.is_unit() {
        return Ok(Value::Null);
    }
    if let Some(b) = d.clone().try_cast::<bool>() {
        return Ok(Value::Bool(b));
    }
    if let Some(i) = d.clone().try_cast::<i64>() {
        return Ok(Value::from(i));
    }
    if let Some(f) = d.clone().try_cast::<f64>() {
        if !f.is_finite() {
            return Err(CellError::new(
                "COMPUTE_NOT_FINITE",
                "the result is not a finite number (division by zero?)",
            ));
        }
        return Ok(number_value(f));
    }
    if let Some(FDate(dt)) = d.clone().try_cast::<FDate>() {
        return Ok(Value::String(iso(dt)));
    }
    if let Some(s) = d.clone().try_cast::<ImmutableString>() {
        return Ok(Value::String(s.to_string()));
    }
    if let Some(arr) = d.clone().try_cast::<Array>() {
        return arr
            .into_iter()
            .map(dynamic_to_json)
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array);
    }
    Err(CellError::new(
        "COMPUTE_UNSUPPORTED_RESULT",
        format!("unsupported result ({})", d.type_name()),
    ))
}

fn number_value(f: f64) -> Value {
    if f.fract() == 0.0 && f.abs() < 9.0e15 {
        Value::from(f as i64)
    } else {
        serde_json::Number::from_f64(f)
            .map(Value::Number)
            .unwrap_or(Value::Null)
    }
}

/// A stored / computed JSON cell → the value a formula sees.
fn json_to_dynamic(v: &Value, t: PropertyType) -> Result<Dynamic, CellError> {
    if let Some(e) = error_of(v) {
        return Err(e);
    }
    Ok(match v {
        Value::Null => Dynamic::UNIT,
        Value::Bool(b) => Dynamic::from_bool(*b),
        Value::Number(n) => Dynamic::from_float(n.as_f64().unwrap_or(0.0)),
        Value::String(s) => {
            let as_date = t == PropertyType::Date || (t.is_computed() && ISO_DATE.is_match(s));
            match (as_date, parse_date(s)) {
                (true, Some(dt)) => Dynamic::from(FDate(dt)),
                (true, None) if t == PropertyType::Date => Dynamic::UNIT,
                _ => Dynamic::from(ImmutableString::from(s.as_str())),
            }
        }
        Value::Array(items) => Dynamic::from_array(
            items
                .iter()
                .map(|x| json_to_dynamic(x, PropertyType::Text).unwrap_or(Dynamic::UNIT))
                .collect(),
        ),
        Value::Object(_) => Dynamic::UNIT,
    })
}

/// A cell that failed to compute is stored in the response as
/// `{"error": "…", "code": "COMPUTE_…", "params": {…}}` so the UI can
/// say why, in the reader's language.
fn error_value(e: CellError) -> Value {
    let mut v = serde_json::json!({ "error": e.message, "code": e.code });
    if !e.params.is_empty() {
        v["params"] = Value::Object(e.params);
    }
    v
}

fn error_of(v: &Value) -> Option<CellError> {
    let o = v.as_object()?;
    let message = o.get("error")?.as_str()?;
    Some(CellError {
        code: o
            .get("code")
            .and_then(Value::as_str)
            .unwrap_or("COMPUTE_EVAL_FAILED")
            .to_string(),
        message: message.to_string(),
        params: o
            .get("params")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default(),
    })
}

// ============================================================
// Definition-time validation (called from collection_service)
// ============================================================

fn find<'a>(schema: &'a [Property], name: &str) -> Option<&'a Property> {
    let lower = name.to_lowercase();
    schema.iter().find(|p| p.name.to_lowercase() == lower)
}

/// Validate a formula for the property `own_name` against `schema`
/// (which may or may not already contain `own_name`). Returns the
/// trimmed expression.
///
/// Refused: empty / too long, syntax errors, references to a column
/// that does not exist, to itself, or through a chain that comes back
/// to itself. Messages never use the `Unknown property '…'` needle,
/// which `error::classify_validation` reserves for stale view filters.
pub fn validate_formula(
    schema: &[Property],
    own_name: &str,
    src: &str,
) -> Result<String, AppError> {
    let src = src.trim();
    if src.is_empty() {
        return Err(AppError::refused(
            "VALIDATION_ERROR_FORMULA_EMPTY",
            "Formula cannot be empty",
        ));
    }
    if src.chars().count() > MAX_FORMULA_LEN {
        return Err(AppError::refused(
            "VALIDATION_ERROR_FORMULA_TOO_LONG",
            format!("Formula exceeds {MAX_FORMULA_LEN} characters"),
        )
        .with("max", MAX_FORMULA_LEN));
    }
    // Rhai's own wording of the syntax error cannot be translated: the
    // code alone reaches the screen, the detail goes to the logs.
    compile(src).map_err(|e| {
        AppError::refused(
            "VALIDATION_ERROR_FORMULA_SYNTAX",
            format!("Formula is invalid: {e}"),
        )
    })?;

    let own_lower = own_name.to_lowercase();
    for name in formula_references(src) {
        if name.to_lowercase() == own_lower {
            return Err(AppError::refused(
                "VALIDATION_ERROR_FORMULA_SELF",
                "Formula cannot use its own column",
            ));
        }
        if find(schema, &name).is_none() {
            return Err(AppError::refused(
                "VALIDATION_ERROR_FORMULA_UNKNOWN_COLUMN",
                format!("Formula refers to a column that does not exist: \"{name}\""),
            )
            .with("column", name));
        }
    }

    // Cycle check: walk formula → referenced formulas with the candidate
    // expression in place of the stored one.
    let deps_of = |name_lower: &str| -> Vec<String> {
        if name_lower == own_lower {
            return formula_references(src);
        }
        match schema.iter().find(|p| p.name.to_lowercase() == name_lower) {
            Some(p) if p.property_type == PropertyType::Formula => {
                formula_references(p.formula.as_deref().unwrap_or(""))
            }
            _ => Vec::new(),
        }
    };
    let mut stack: Vec<(String, String)> = deps_of(&own_lower)
        .into_iter()
        .map(|n| (n.to_lowercase(), n))
        .collect();
    let mut visited = HashSet::new();
    while let Some((lower, via)) = stack.pop() {
        if lower == own_lower {
            return Err(AppError::refused(
                "VALIDATION_ERROR_FORMULA_CYCLE",
                format!("Formula would depend on itself through \"{via}\""),
            )
            .with("column", via));
        }
        if !visited.insert(lower.clone()) || visited.len() > 256 {
            continue;
        }
        for next in deps_of(&lower) {
            stack.push((next.to_lowercase(), via.clone()));
        }
    }
    Ok(src.to_string())
}

/// `true` when `name` in `schema` is a stored column or a formula that
/// reads (transitively) no rollup — i.e. something a rollup may read.
fn is_local(schema: &[Property], name: &str) -> bool {
    let mut stack = vec![name.to_lowercase()];
    let mut visited = HashSet::new();
    while let Some(lower) = stack.pop() {
        if !visited.insert(lower.clone()) {
            continue;
        }
        if visited.len() > 256 {
            return false;
        }
        let Some(p) = schema.iter().find(|p| p.name.to_lowercase() == lower) else {
            continue;
        };
        match p.property_type {
            PropertyType::Rollup => return false,
            PropertyType::Formula => {
                for n in formula_references(p.formula.as_deref().unwrap_or("")) {
                    stack.push(n.to_lowercase());
                }
            }
            _ => {}
        }
    }
    true
}

/// Validate a rollup definition for a property of `collection_id`.
/// The caller has already checked it may read the source database.
/// Returns the config with canonical property names.
pub async fn validate_rollup(
    pool: &PgPool,
    collection_id: Uuid,
    cfg: RollupConfig,
) -> Result<RollupConfig, AppError> {
    let not_found = || {
        AppError::refused(
            "VALIDATION_ERROR_ROLLUP_SOURCE",
            format!(
                "Rollup source database {} not found",
                cfg.source_collection_id
            ),
        )
    };
    let source = match blocks::get_block(pool, cfg.source_collection_id).await {
        Ok(b) if b.block_type == BlockType::Collection => b,
        Ok(_) | Err(AppError::NotFound(_)) => return Err(not_found()),
        Err(e) => return Err(e),
    };
    let schema = crate::services::collection_service::parse_schema(&source.properties)?;
    let relation = find(&schema, &cfg.relation_property)
        .filter(|p| {
            p.property_type == PropertyType::Relation
                && p.target_collection_id == Some(collection_id)
        })
        .ok_or_else(|| {
            AppError::refused(
                "VALIDATION_ERROR_ROLLUP_RELATION",
                "Rollup relation must be a relation column of the source database that links to this database",
            )
        })?;
    let target_property = if cfg.function.needs_property() {
        let name = cfg.target_property.as_deref().ok_or_else(|| {
            AppError::refused(
                "VALIDATION_ERROR_ROLLUP_COLUMN_REQUIRED",
                "This rollup function needs a column to read",
            )
        })?;
        let target = find(&schema, name).ok_or_else(|| {
            AppError::refused(
                "VALIDATION_ERROR_ROLLUP_UNKNOWN_COLUMN",
                format!("Rollup reads a column that does not exist: \"{name}\""),
            )
            .with("column", name)
        })?;
        if !is_local(&schema, &target.name) {
            return Err(AppError::refused(
                "VALIDATION_ERROR_ROLLUP_OF_ROLLUP",
                "A rollup cannot read another rollup (directly or through a formula)",
            ));
        }
        Some(target.name.clone())
    } else {
        None
    };
    Ok(RollupConfig {
        source_collection_id: cfg.source_collection_id,
        relation_property: relation.name.clone(),
        target_property,
        function: cfg.function,
    })
}

// ============================================================
// Read-time evaluation
// ============================================================

struct FormulaStep {
    name: String,
    ast: Result<AST, CellError>,
    deps: Vec<String>,
}

/// Evaluation plan for one database schema.
struct Plan {
    /// Topologically ordered local formulas (read no rollup).
    local: Vec<FormulaStep>,
    rollups: Vec<(String, RollupConfig)>,
    /// Topologically ordered remaining formulas.
    late: Vec<FormulaStep>,
    /// Formulas that could not be ordered (circular reference).
    broken: Vec<(String, CellError)>,
}

impl Plan {
    fn new(schema: &[Property]) -> Self {
        let mut plan = Plan {
            local: vec![],
            rollups: vec![],
            late: vec![],
            broken: vec![],
        };
        let formulas: Vec<&Property> = schema
            .iter()
            .filter(|p| p.property_type == PropertyType::Formula)
            .collect();
        for p in schema
            .iter()
            .filter(|p| p.property_type == PropertyType::Rollup)
        {
            match &p.rollup {
                Some(cfg) => plan.rollups.push((p.name.clone(), cfg.clone())),
                None => plan.broken.push((
                    p.name.clone(),
                    CellError::new("COMPUTE_ROLLUP_NOT_CONFIGURED", "rollup is not configured"),
                )),
            }
        }

        // Kahn's algorithm over formula → formula edges.
        let lower_of: HashMap<String, &Property> = formulas
            .iter()
            .map(|p| (p.name.to_lowercase(), *p))
            .collect();
        let mut remaining: Vec<&Property> = formulas.clone();
        let mut done: HashSet<String> = HashSet::new();
        let mut ordered: Vec<&Property> = Vec::new();
        loop {
            let before = remaining.len();
            remaining.retain(|p| {
                let deps = formula_references(p.formula.as_deref().unwrap_or(""));
                let ready = deps.iter().all(|d| {
                    let l = d.to_lowercase();
                    !lower_of.contains_key(&l) || done.contains(&l) || l == p.name.to_lowercase()
                });
                if ready {
                    done.insert(p.name.to_lowercase());
                    ordered.push(p);
                }
                !ready
            });
            if remaining.is_empty() || remaining.len() == before {
                break;
            }
        }
        for p in remaining {
            plan.broken.push((
                p.name.clone(),
                CellError::new("COMPUTE_CIRCULAR", "circular reference between formulas"),
            ));
        }
        for p in ordered {
            let src = p.formula.as_deref().unwrap_or("");
            let step = FormulaStep {
                name: p.name.clone(),
                ast: if src.trim().is_empty() {
                    Err(CellError::new("COMPUTE_FORMULA_EMPTY", "formula is empty"))
                } else {
                    compile(src).map_err(|e| {
                        CellError::new("COMPUTE_FORMULA_INVALID", format!("invalid formula: {e}"))
                    })
                },
                deps: formula_references(src),
            };
            if is_local(schema, &p.name) {
                plan.local.push(step);
            } else {
                plan.late.push(step);
            }
        }
        plan
    }

    fn is_empty(&self) -> bool {
        self.local.is_empty()
            && self.rollups.is_empty()
            && self.late.is_empty()
            && self.broken.is_empty()
    }
}

fn values_mut(entry: &mut BlockRow) -> &mut serde_json::Map<String, Value> {
    if !entry.properties.is_object() {
        entry.properties = Value::Object(Default::default());
    }
    let props = entry.properties.as_object_mut().expect("object");
    let values = props
        .entry("values")
        .or_insert_with(|| Value::Object(Default::default()));
    if !values.is_object() {
        *values = Value::Object(Default::default());
    }
    values.as_object_mut().expect("object")
}

fn set_value(entry: &mut BlockRow, name: &str, v: Value) {
    let values = values_mut(entry);
    if v.is_null() {
        values.remove(name);
    } else {
        values.insert(name.to_string(), v);
    }
    if values.is_empty()
        && let Some(props) = entry.properties.as_object_mut()
    {
        props.remove("values");
    }
}

/// The value of `name` for `entry`: the page title for the Title column,
/// otherwise `properties.values[name]`.
pub fn cell<'a>(entry: &'a BlockRow, name: &str) -> Option<&'a Value> {
    if name.to_lowercase() == "title" {
        return entry.properties.get("title");
    }
    // A protected value computes from its clear preview, never more.
    entry
        .properties
        .get("values")
        .and_then(|v| v.get(name))
        .and_then(crate::services::protected_value::cleartext)
}

fn run_step(schema: &[Property], step: &FormulaStep, entry: &mut BlockRow) {
    let result = match &step.ast {
        Err(e) => Err(e.clone()),
        Ok(ast) => {
            let mut row = HashMap::with_capacity(step.deps.len());
            let mut dep_error = None;
            for dep in &step.deps {
                let Some(p) = find(schema, dep) else { continue };
                let raw = cell(entry, &p.name).cloned().unwrap_or(Value::Null);
                match json_to_dynamic(&raw, p.property_type) {
                    Ok(d) => {
                        row.insert(p.name.to_lowercase(), d);
                    }
                    Err(e) => {
                        dep_error = Some(
                            CellError::new(
                                "COMPUTE_DEPENDENCY_FAILED",
                                format!("\"{}\" has an error: {}", p.name, e.message),
                            )
                            .with("column", p.name.clone()),
                        );
                        break;
                    }
                }
            }
            match dep_error {
                Some(e) => Err(e),
                None => eval_formula(ast, row).and_then(dynamic_to_json),
            }
        }
    };
    let v = result.unwrap_or_else(error_value);
    set_value(entry, &step.name, v);
}

/// Compute every Formula and Rollup value of `entries` (all rows of the
/// database whose schema is `schema`) for `viewer`, writing the results
/// into each entry's `properties.values`. Stored cells of computed
/// columns, if any, are overwritten: computed columns have no stored
/// value.
pub async fn compute_entries(
    pool: &PgPool,
    viewer: &Viewer,
    schema: &[Property],
    entries: &mut [BlockRow],
) -> Result<(), AppError> {
    let plan = Plan::new(schema);
    if plan.is_empty() || entries.is_empty() {
        return Ok(());
    }
    for entry in entries.iter_mut() {
        for (name, why) in &plan.broken {
            set_value(entry, name, error_value(why.clone()));
        }
        for step in &plan.local {
            run_step(schema, step, entry);
        }
    }
    for (name, cfg) in &plan.rollups {
        let results = rollup_values(pool, viewer, cfg, entries).await?;
        for (entry, v) in entries.iter_mut().zip(results) {
            set_value(entry, name, v);
        }
    }
    for entry in entries.iter_mut() {
        for step in &plan.late {
            run_step(schema, step, entry);
        }
    }
    Ok(())
}

/// Compute the rollup `cfg` for each of `entries` (same order).
async fn rollup_values(
    pool: &PgPool,
    viewer: &Viewer,
    cfg: &RollupConfig,
    entries: &[BlockRow],
) -> Result<Vec<Value>, AppError> {
    let empty = || aggregate(std::iter::empty(), cfg.function);
    // A source the caller cannot read, or that no longer exists, yields
    // exactly what "no linked entries" yields: nothing to tell apart.
    let source = match blocks::get_block(pool, cfg.source_collection_id).await {
        Ok(b) if b.block_type == BlockType::Collection => b,
        Ok(_) | Err(AppError::NotFound(_)) => return Ok(entries.iter().map(|_| empty()).collect()),
        Err(e) => return Err(e),
    };
    let ids: Vec<String> = entries.iter().map(|e| e.id.to_string()).collect();
    let rows =
        blocks::list_children_pages_with_value_in(pool, source.id, &cfg.relation_property, &ids)
            .await?;
    let mut visible = Vec::with_capacity(rows.len());
    for row in rows {
        if viewer.can_read(row.id).await {
            visible.push(row);
        }
    }
    // access/hide-inaccessible-objects: the linked entries lose their own
    // links to entries the viewer cannot read before their formulas run
    // and their values are aggregated.
    let mut visible = crate::services::visibility_service::hide_unreadable_relations(
        pool,
        &viewer.graph,
        &viewer.caller,
        visible,
    )
    .await?;
    let visible_any = !visible.is_empty();
    let source_schema = crate::services::collection_service::parse_schema(&source.properties)?;

    // Configuration errors only surface once the caller can see at least
    // one linked entry, so they never reveal anything about the source.
    let missing = |column: &str| {
        CellError::new(
            "COMPUTE_ROLLUP_MISSING_COLUMN",
            format!("the linked database has no column \"{column}\""),
        )
        .with("column", column)
    };
    let config_error: Option<CellError> = match find(&source_schema, &cfg.relation_property) {
        None => Some(missing(&cfg.relation_property)),
        Some(_) => match &cfg.target_property {
            Some(t) if find(&source_schema, t).is_none() => Some(missing(t)),
            Some(t) if !is_local(&source_schema, t) => Some(CellError::new(
                "COMPUTE_ROLLUP_OF_ROLLUP",
                "a rollup cannot read another rollup",
            )),
            _ => None,
        },
    };
    if let (Some(e), true) = (&config_error, visible_any) {
        return Ok(entries.iter().map(|_| error_value(e.clone())).collect());
    }

    // Evaluate the source's local formulas the target may depend on.
    if let Some(target) = &cfg.target_property
        && find(&source_schema, target).map(|p| p.property_type) == Some(PropertyType::Formula)
    {
        let src_plan = Plan::new(&source_schema);
        for row in visible.iter_mut() {
            for step in &src_plan.local {
                run_step(&source_schema, step, row);
            }
        }
    }
    let target = cfg
        .target_property
        .as_deref()
        .and_then(|t| find(&source_schema, t))
        .map(|p| p.name.clone());

    let mut by_entry: HashMap<String, Vec<Option<Value>>> = HashMap::new();
    for row in &visible {
        let Some(link) = cell(row, &cfg.relation_property).and_then(|v| v.as_str()) else {
            continue;
        };
        let v = target.as_deref().and_then(|t| cell(row, t)).cloned();
        by_entry.entry(link.to_lowercase()).or_default().push(v);
    }
    Ok(entries
        .iter()
        .map(|e| {
            let vals = by_entry.remove(&e.id.to_string()).unwrap_or_default();
            aggregate(vals.iter().map(|v| v.as_ref()), cfg.function)
        })
        .collect())
}

/// Decorate a single block with its computed values when it is a
/// database entry. Anything else is returned untouched.
pub async fn with_computed_values(
    pool: &PgPool,
    viewer: &Viewer,
    mut block: BlockRow,
) -> Result<BlockRow, AppError> {
    if block.block_type != BlockType::Page {
        return Ok(block);
    }
    let Some(parent_id) = block.parent_id else {
        return Ok(block);
    };
    let parent = match blocks::get_block(pool, parent_id).await {
        Ok(p) if p.block_type == BlockType::Collection => p,
        Ok(_) | Err(AppError::NotFound(_)) => return Ok(block),
        Err(e) => return Err(e),
    };
    let schema = crate::services::collection_service::parse_schema(&parent.properties)?;
    compute_entries(pool, viewer, &schema, std::slice::from_mut(&mut block)).await?;
    Ok(block)
}

// ============================================================
// Aggregation, in-memory filtering and sorting of computed values
// ============================================================

/// Empty = absent, null, blank text, empty list, or a computation error.
pub fn is_empty_value(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.trim().is_empty(),
        Some(Value::Array(a)) => a.is_empty(),
        Some(Value::Object(_)) => true,
        _ => false,
    }
}

fn decimal_of(v: &Value) -> Option<Decimal> {
    let n = v.as_number()?;
    let s = n.to_string();
    Decimal::from_str(&s)
        .or_else(|_| Decimal::from_scientific(&s))
        .ok()
}

fn decimal_value(d: Decimal) -> Value {
    let d = d.normalize();
    if d.is_integer()
        && let Some(i) = d.to_i64()
    {
        return Value::from(i);
    }
    // Parsing the exact decimal text gives the closest double, which
    // prints back as the short form ("0.3", not "0.30000000000000004").
    d.to_string()
        .parse::<f64>()
        .ok()
        .and_then(serde_json::Number::from_f64)
        .map(Value::Number)
        .unwrap_or(Value::Null)
}

/// Collapse `values` with `f`. Sums and averages are exact decimals, so
/// a budget of cents adds up to the cent (MEMORY: IEEE-754 sums).
pub fn aggregate<'a>(values: impl Iterator<Item = Option<&'a Value>>, f: Aggregate) -> Value {
    let values: Vec<Option<&Value>> = values.collect();
    match f {
        Aggregate::Count => Value::from(values.len() as i64),
        Aggregate::CountValues => {
            Value::from(values.iter().filter(|v| !is_empty_value(**v)).count() as i64)
        }
        Aggregate::CountEmpty => {
            Value::from(values.iter().filter(|v| is_empty_value(**v)).count() as i64)
        }
        Aggregate::CountChecked => Value::from(
            values
                .iter()
                .filter(|v| **v == Some(&Value::Bool(true)))
                .count() as i64,
        ),
        Aggregate::CountUnchecked => Value::from(
            values
                .iter()
                .filter(|v| **v != Some(&Value::Bool(true)))
                .count() as i64,
        ),
        Aggregate::Sum | Aggregate::Average => {
            let nums: Vec<Decimal> = values
                .iter()
                .filter_map(|v| v.and_then(decimal_of))
                .collect();
            let mut sum = Decimal::ZERO;
            for n in &nums {
                match sum.checked_add(*n) {
                    Some(s) => sum = s,
                    None => {
                        return error_value(CellError::new(
                            "COMPUTE_TOTAL_TOO_LARGE",
                            "total is too large",
                        ));
                    }
                }
            }
            if f == Aggregate::Sum {
                return decimal_value(sum);
            }
            if nums.is_empty() {
                return Value::Null;
            }
            match sum.checked_div(Decimal::from(nums.len() as i64)) {
                Some(avg) => decimal_value(avg.round_dp(10)),
                None => error_value(CellError::new(
                    "COMPUTE_AVERAGE_TOO_LARGE",
                    "average is too large",
                )),
            }
        }
        Aggregate::Min | Aggregate::Max => {
            let present: Vec<&Value> = values
                .iter()
                .filter_map(|v| *v)
                .filter(|v| !is_empty_value(Some(v)))
                .collect();
            let pick_max = f == Aggregate::Max;
            let nums: Vec<(Decimal, &Value)> = present
                .iter()
                .filter_map(|v| decimal_of(v).map(|d| (d, *v)))
                .collect();
            if !nums.is_empty() {
                let best = nums
                    .iter()
                    .copied()
                    .reduce(|a, b| {
                        if (b.0 > a.0) == pick_max && b.0 != a.0 {
                            b
                        } else {
                            a
                        }
                    })
                    .expect("non-empty");
                return best.1.clone();
            }
            let dates: Vec<(DateTime<Utc>, &Value)> = present
                .iter()
                .filter_map(|v| v.as_str().and_then(parse_date).map(|d| (d, *v)))
                .collect();
            dates
                .iter()
                .copied()
                .reduce(|a, b| {
                    if (b.0 > a.0) == pick_max && b.0 != a.0 {
                        b
                    } else {
                        a
                    }
                })
                .map(|(_, v)| v.clone())
                .unwrap_or(Value::Null)
        }
    }
}

fn operand_number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().replace(',', ".").parse::<f64>().ok(),
        _ => None,
    }
}

fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Array(a) => a.iter().map(value_text).collect::<Vec<_>>().join(", "),
        _ => String::new(),
    }
}

/// Order two present values: numbers numerically, dates chronologically,
/// otherwise case-insensitive text.
fn compare_present(a: &Value, b: &Value) -> std::cmp::Ordering {
    if let (Some(x), Some(y)) = (a.as_f64(), b.as_f64()) {
        return x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal);
    }
    if let (Value::Bool(x), Value::Bool(y)) = (a, b) {
        return x.cmp(y);
    }
    if let (Some(x), Some(y)) = (
        a.as_str().and_then(parse_date),
        b.as_str().and_then(parse_date),
    ) {
        return x.cmp(&y);
    }
    value_text(a)
        .to_lowercase()
        .cmp(&value_text(b).to_lowercase())
}

/// In-memory filter for a computed column. Mirrors the SQL semantics
/// of stored columns: `not_equals` keeps empty cells (`IS DISTINCT
/// FROM`), `not_contains` and comparisons drop them (`NOT ILIKE` / `>`
/// on NULL).
pub fn matches_filter(v: Option<&Value>, op: FilterOperator, operand: Option<&Value>) -> bool {
    let empty = is_empty_value(v);
    match op {
        FilterOperator::IsEmpty => return empty,
        FilterOperator::IsNotEmpty => return !empty,
        _ => {}
    }
    let Some(operand) = operand else { return false };
    let equal = || -> bool {
        let Some(v) = v.filter(|_| !empty) else {
            return false;
        };
        if let (Some(x), Some(y)) = (v.as_f64(), operand_number(operand)) {
            return x == y;
        }
        if let (Value::Bool(x), Value::Bool(y)) = (v, operand) {
            return x == y;
        }
        value_text(v).to_lowercase() == value_text(operand).to_lowercase()
    };
    let contains = || -> bool {
        let Some(v) = v.filter(|_| !empty) else {
            return false;
        };
        value_text(v)
            .to_lowercase()
            .contains(&value_text(operand).to_lowercase())
    };
    let cmp = || -> Option<std::cmp::Ordering> {
        let v = v.filter(|_| !empty)?;
        if let (Some(x), Some(y)) = (v.as_f64(), operand_number(operand)) {
            return x.partial_cmp(&y);
        }
        if v.is_number() {
            return None;
        }
        Some(compare_present(v, operand))
    };
    use std::cmp::Ordering::*;
    match op {
        FilterOperator::Equals => equal(),
        FilterOperator::NotEquals => !equal(),
        FilterOperator::Contains => contains(),
        FilterOperator::NotContains => !empty && !contains(),
        FilterOperator::Gt => cmp() == Some(Greater),
        FilterOperator::Gte => matches!(cmp(), Some(Greater | Equal)),
        FilterOperator::Lt => cmp() == Some(Less),
        FilterOperator::Lte => matches!(cmp(), Some(Less | Equal)),
        _ => false,
    }
}

/// Sort `entries` in memory by `group_by` (ascending) then `sorts`,
/// empties last in both directions — the same shape as the SQL
/// `ORDER BY … NULLS LAST`. The sort is stable, so ties keep the
/// incoming (manual) order.
pub fn sort_entries(
    schema: &[Property],
    entries: &mut [BlockRow],
    group_by: Option<&str>,
    sorts: &[Sort],
) {
    let mut keys: Vec<(String, SortDirection)> = Vec::new();
    if let Some(g) = group_by.and_then(|g| find(schema, g)) {
        keys.push((g.name.clone(), SortDirection::Asc));
    }
    for s in sorts {
        if let Some(p) = find(schema, &s.property) {
            keys.push((p.name.clone(), s.direction));
        }
    }
    entries.sort_by(|a, b| {
        for (name, dir) in &keys {
            let (va, vb) = (cell(a, name), cell(b, name));
            let (ea, eb) = (is_empty_value(va), is_empty_value(vb));
            let ord = match (ea, eb) {
                (true, true) => std::cmp::Ordering::Equal,
                (true, false) => std::cmp::Ordering::Greater,
                (false, true) => std::cmp::Ordering::Less,
                (false, false) => {
                    let o = compare_present(va.expect("present"), vb.expect("present"));
                    if *dir == SortDirection::Desc {
                        o.reverse()
                    } else {
                        o
                    }
                }
            };
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
        }
        std::cmp::Ordering::Equal
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn prop(name: &str, t: PropertyType, formula: Option<&str>) -> Property {
        Property {
            name: name.into(),
            property_type: t,
            semantic_tags: vec![],
            decorators: vec![],
            behavioral_tags: vec![],
            options: vec![],
            target_collection_id: None,
            formula: formula.map(String::from),
            rollup: None,
            total: None,
            protection: None,
        }
    }

    fn entry(values: Value) -> BlockRow {
        BlockRow {
            id: Uuid::new_v4(),
            block_type: BlockType::Page,
            parent_id: None,
            sort_order: 0.0,
            version: 0,
            properties: json!({ "title": "Row", "values": values }),
            encryption_tier: 0,
            alive: true,
            created_by: None,
            updated_by: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    fn run_local(schema: &[Property], e: &mut BlockRow) {
        let plan = Plan::new(schema);
        for (name, why) in &plan.broken {
            set_value(e, name, error_value(why.clone()));
        }
        for step in &plan.local {
            run_step(schema, step, e);
        }
    }

    #[test]
    fn arithmetic_uses_decimal_division_not_integer_division() {
        let schema = vec![
            prop("Title", PropertyType::Text, None),
            prop("Qty", PropertyType::Number, None),
            prop("Half", PropertyType::Formula, Some(r#"prop("Qty") / 2"#)),
        ];
        let mut e = entry(json!({ "Qty": 5 }));
        run_local(&schema, &mut e);
        assert_eq!(cell(&e, "Half"), Some(&json!(2.5)));
    }

    #[test]
    fn a_failed_cell_says_why_with_a_code_and_the_values_its_text_needs() {
        let schema = vec![
            prop("Title", PropertyType::Text, None),
            prop("Code", PropertyType::Text, None),
            prop(
                "Parsed",
                PropertyType::Formula,
                Some(r#"number(prop("Code"))"#),
            ),
            prop(
                "Uses parsed",
                PropertyType::Formula,
                Some(r#"prop("Parsed") + 1"#),
            ),
            prop(
                "Later",
                PropertyType::Formula,
                Some(r#"date_add(now(), 1, "fortnights")"#),
            ),
        ];
        let mut e = entry(json!({ "Code": "abc" }));
        run_local(&schema, &mut e);
        let parsed = cell(&e, "Parsed").unwrap();
        assert_eq!(parsed["code"], "COMPUTE_NOT_A_NUMBER");
        assert_eq!(parsed["params"]["value"], "abc");
        // A formula reading a failed cell names that column, with its own code.
        let uses = cell(&e, "Uses parsed").unwrap();
        assert_eq!(uses["code"], "COMPUTE_DEPENDENCY_FAILED");
        assert_eq!(uses["params"]["column"], "Parsed");
        let later = cell(&e, "Later").unwrap();
        assert_eq!(later["code"], "COMPUTE_UNKNOWN_UNIT");
        assert_eq!(later["params"]["unit"], "fortnights");
    }

    #[test]
    fn formulas_chain_in_dependency_order_whatever_the_column_order() {
        let schema = vec![
            prop("Title", PropertyType::Text, None),
            prop("Total", PropertyType::Formula, Some(r#"prop("Net") * 1.2"#)),
            prop(
                "Net",
                PropertyType::Formula,
                Some(r#"prop("Price") * prop("Qty")"#),
            ),
            prop("Price", PropertyType::Number, None),
            prop("Qty", PropertyType::Number, None),
        ];
        let mut e = entry(json!({ "Price": 10, "Qty": 3 }));
        run_local(&schema, &mut e);
        assert_eq!(cell(&e, "Net"), Some(&json!(30)));
        assert_eq!(cell(&e, "Total"), Some(&json!(36)));
    }

    #[test]
    fn conditions_text_and_dates_evaluate() {
        let schema = vec![
            prop("Title", PropertyType::Text, None),
            prop("Done", PropertyType::Boolean, None),
            prop("Due", PropertyType::Date, None),
            prop(
                "Open",
                PropertyType::Formula,
                Some(r#"if prop("Done") { 0 } else { 1 }"#),
            ),
            prop(
                "Open2",
                PropertyType::Formula,
                Some(r#"if_else(prop("Done"), 0, 1)"#),
            ),
            prop(
                "Label",
                PropertyType::Formula,
                Some(r#"upper(prop("Title")) + " #" + 3"#),
            ),
            prop(
                "Left",
                PropertyType::Formula,
                Some(r#"date_between(prop("Due"), date("2026-01-01"), "days")"#),
            ),
            prop(
                "Next",
                PropertyType::Formula,
                Some(r#"date_add(prop("Due"), 1, "months")"#),
            ),
        ];
        let mut e = entry(json!({ "Done": false, "Due": "2026-01-11T00:00:00Z" }));
        run_local(&schema, &mut e);
        assert_eq!(cell(&e, "Open"), Some(&json!(1)));
        assert_eq!(cell(&e, "Open2"), Some(&json!(1)));
        assert_eq!(cell(&e, "Label"), Some(&json!("ROW #3")));
        assert_eq!(cell(&e, "Left"), Some(&json!(10)));
        assert_eq!(cell(&e, "Next"), Some(&json!("2026-02-11T00:00:00Z")));
    }

    #[test]
    fn a_failing_formula_reports_an_error_instead_of_a_value() {
        let schema = vec![
            prop("Title", PropertyType::Text, None),
            prop("Qty", PropertyType::Number, None),
            prop("Bad", PropertyType::Formula, Some(r#"prop("Qty") / 0"#)),
            prop(
                "Uses bad",
                PropertyType::Formula,
                Some(r#"prop("Bad") + 1"#),
            ),
        ];
        let mut e = entry(json!({ "Qty": 1 }));
        run_local(&schema, &mut e);
        assert!(error_of(cell(&e, "Bad").unwrap()).is_some());
        assert!(error_of(cell(&e, "Uses bad").unwrap()).is_some());
    }

    #[test]
    fn a_computed_column_name_cannot_reach_undeclared_columns() {
        // Only literal prop("…") names are dependencies; a built name
        // would dodge cycle detection, so it must fail.
        let schema = vec![
            prop("Title", PropertyType::Text, None),
            prop("Qty", PropertyType::Number, None),
            prop("Sneaky", PropertyType::Formula, Some(r#"prop("Q" + "ty")"#)),
        ];
        let mut e = entry(json!({ "Qty": 1 }));
        run_local(&schema, &mut e);
        assert!(error_of(cell(&e, "Sneaky").unwrap()).is_some());
    }

    #[test]
    fn out_of_range_date_arithmetic_is_an_error_not_a_panic() {
        let schema = vec![
            prop("Title", PropertyType::Text, None),
            prop(
                "Far",
                PropertyType::Formula,
                Some(r#"date_add(today(), 1e300, "days")"#),
            ),
            prop(
                "Far2",
                PropertyType::Formula,
                Some(r#"date_add(today(), 1e18, "weeks")"#),
            ),
        ];
        let mut e = entry(json!({}));
        run_local(&schema, &mut e);
        assert!(error_of(cell(&e, "Far").unwrap()).is_some());
        assert!(error_of(cell(&e, "Far2").unwrap()).is_some());
    }

    #[test]
    fn closures_are_refused_so_work_stays_bounded_by_formula_length() {
        // No loops in expression mode, but nested closures over array
        // literals would multiply (401 × 401 calls, and Rhai does not
        // count the operations of closures a native `reduce` invokes).
        // Closures are therefore compiled out (`no_function`).
        let arr = format!("[{}0]", "0,".repeat(400));
        let src = format!("{arr}.reduce(|s, x| s + {arr}.reduce(|t, y| t + y, 0), 0)");
        assert!(src.len() <= MAX_FORMULA_LEN);
        let schema = vec![prop("Title", PropertyType::Text, None)];
        assert!(validate_formula(&schema, "Loop", &src).is_err());
        let schema = vec![
            prop("Title", PropertyType::Text, None),
            prop("Loop", PropertyType::Formula, Some(&src)),
        ];
        let mut e = entry(json!({}));
        run_local(&schema, &mut e);
        assert!(error_of(cell(&e, "Loop").unwrap()).is_some());
    }

    #[test]
    fn native_text_functions_refuse_oversized_output() {
        let schema = vec![
            prop("Title", PropertyType::Text, None),
            prop("A", PropertyType::Text, None),
            prop("B", PropertyType::Text, None),
            prop(
                "Blow",
                PropertyType::Formula,
                Some(r#"replace_all(prop("A"), "a", prop("B"))"#),
            ),
            prop(
                "Join",
                PropertyType::Formula,
                Some(r#"join([prop("A"), prop("A")], prop("B"))"#),
            ),
        ];
        let big = "a".repeat(10_000);
        let mut e = entry(json!({ "A": big, "B": big }));
        run_local(&schema, &mut e);
        assert!(error_of(cell(&e, "Blow").unwrap()).is_some());
        assert!(error_of(cell(&e, "Join").unwrap()).is_some());
    }

    #[test]
    fn statements_are_refused_at_definition() {
        let schema = vec![prop("Title", PropertyType::Text, None)];
        assert!(validate_formula(&schema, "F", "let x = 1; x").is_err());
        assert!(validate_formula(&schema, "F", "while true {}").is_err());
    }

    #[test]
    fn self_and_circular_references_are_refused() {
        let schema = vec![
            prop("Title", PropertyType::Text, None),
            prop("A", PropertyType::Formula, Some(r#"prop("B") + 1"#)),
            prop("B", PropertyType::Number, None),
        ];
        assert!(validate_formula(&schema, "C", r#"prop("C")"#).is_err());
        // Turning B into a formula over A closes the loop A → B → A.
        let err = validate_formula(&schema, "B", r#"prop("a") * 2"#).unwrap_err();
        assert!(matches!(err, AppError::Refused(r) if r.code == "VALIDATION_ERROR_FORMULA_CYCLE"));
        assert!(validate_formula(&schema, "C", r#"prop("A") * 2"#).is_ok());
    }

    #[test]
    fn missing_reference_message_does_not_look_like_a_stale_filter() {
        let schema = vec![prop("Title", PropertyType::Text, None)];
        let AppError::Refused(r) = validate_formula(&schema, "F", r#"prop("Ghost")"#).unwrap_err()
        else {
            panic!()
        };
        // Its own code, naming the column for the text on screen: never
        // the stale-filter code, which would offer to remove a filter.
        assert_eq!(r.code, "VALIDATION_ERROR_FORMULA_UNKNOWN_COLUMN");
        assert_eq!(r.params["column"], "Ghost");
    }

    #[test]
    fn circular_schema_on_disk_yields_errors_not_a_hang() {
        let schema = vec![
            prop("Title", PropertyType::Text, None),
            prop("A", PropertyType::Formula, Some(r#"prop("B")"#)),
            prop("B", PropertyType::Formula, Some(r#"prop("A")"#)),
        ];
        let mut e = entry(json!({}));
        run_local(&schema, &mut e);
        assert!(error_of(cell(&e, "A").unwrap()).is_some());
        assert!(error_of(cell(&e, "B").unwrap()).is_some());
    }

    #[test]
    fn sums_are_exact_decimals() {
        let vals = [json!(0.1), json!(0.2), json!("x"), Value::Null];
        let out = aggregate(vals.iter().map(Some), Aggregate::Sum);
        assert_eq!(out, json!(0.3));
        let out = aggregate(vals.iter().map(Some), Aggregate::Average);
        assert_eq!(out, json!(0.15));
        assert_eq!(aggregate(std::iter::empty(), Aggregate::Sum), json!(0));
        assert_eq!(
            aggregate(std::iter::empty(), Aggregate::Average),
            Value::Null
        );
    }

    #[test]
    fn counts_min_and_max() {
        let vals = [json!(true), json!(false), Value::Null, json!(3), json!(-2)];
        let it = || vals.iter().map(Some);
        assert_eq!(aggregate(it(), Aggregate::Count), json!(5));
        assert_eq!(aggregate(it(), Aggregate::CountValues), json!(4));
        assert_eq!(aggregate(it(), Aggregate::CountEmpty), json!(1));
        assert_eq!(aggregate(it(), Aggregate::CountChecked), json!(1));
        assert_eq!(aggregate(it(), Aggregate::CountUnchecked), json!(4));
        assert_eq!(aggregate(it(), Aggregate::Min), json!(-2));
        assert_eq!(aggregate(it(), Aggregate::Max), json!(3));
        let dates = [json!("2026-01-02T00:00:00Z"), json!("2025-12-31T00:00:00Z")];
        assert_eq!(
            aggregate(dates.iter().map(Some), Aggregate::Min),
            json!("2025-12-31T00:00:00Z")
        );
    }

    #[test]
    fn filters_compare_numbers_numerically_and_keep_empties_on_negations() {
        let ten = json!(10);
        assert!(matches_filter(
            Some(&ten),
            FilterOperator::Gt,
            Some(&json!(9))
        ));
        assert!(!matches_filter(
            Some(&ten),
            FilterOperator::Gt,
            Some(&json!(10))
        ));
        assert!(matches_filter(
            Some(&ten),
            FilterOperator::Equals,
            Some(&json!("10"))
        ));
        assert!(matches_filter(
            None,
            FilterOperator::NotEquals,
            Some(&json!(1))
        ));
        assert!(!matches_filter(None, FilterOperator::Lt, Some(&json!(1))));
        assert!(matches_filter(
            Some(&json!("Hello")),
            FilterOperator::Contains,
            Some(&json!("ell"))
        ));
        assert!(!matches_filter(
            None,
            FilterOperator::NotContains,
            Some(&json!("a"))
        ));
        assert!(matches_filter(
            Some(&error_value(CellError::new("COMPUTE_EVAL_FAILED", "x"))),
            FilterOperator::IsEmpty,
            None
        ));
    }

    #[test]
    fn sorting_puts_empties_last_in_both_directions() {
        let schema = vec![
            prop("Title", PropertyType::Text, None),
            prop("N", PropertyType::Formula, None),
        ];
        let mut rows = vec![
            entry(json!({ "N": 2 })),
            entry(json!({})),
            entry(json!({ "N": 10 })),
        ];
        let sorts = |d| {
            vec![Sort {
                property: "n".into(),
                direction: d,
            }]
        };
        sort_entries(&schema, &mut rows, None, &sorts(SortDirection::Asc));
        let got: Vec<_> = rows.iter().map(|r| cell(r, "N").cloned()).collect();
        assert_eq!(got, vec![Some(json!(2)), Some(json!(10)), None]);
        sort_entries(&schema, &mut rows, None, &sorts(SortDirection::Desc));
        let got: Vec<_> = rows.iter().map(|r| cell(r, "N").cloned()).collect();
        assert_eq!(got, vec![Some(json!(10)), Some(json!(2)), None]);
    }
}
