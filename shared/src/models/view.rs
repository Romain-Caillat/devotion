//! Story 2.4: View configuration (filter, sort, group-by) for a
//! `collection-view` block.
//!
//! The shapes defined here back the persisted `properties` JSONB of a
//! view block and the transport payloads for the REST `view-config`
//! endpoint plus the `collectionEntries(filters, sorts, groupBy)`
//! GraphQL read path.
//!
//! **Wire discipline:** every field that defaults to "absent" uses
//! `skip_serializing_if` so an empty / unset config serializes to the
//! same object the Story 2.1 `BlockType::CollectionView::default_properties()`
//! produces (`{ "viewType": "table" }` after the service layer rewrites
//! the shape). Task 1.5 has explicit regression gates.

use serde::{Deserialize, Serialize};

use crate::models::property::PropertyType;

// ============================================================
// ViewConfig — the persisted filter / sort / group-by shape
// ============================================================

/// Complete filter / sort / group-by configuration for one view.
///
/// All fields default to empty / None and serialize as absent when
/// empty, so an unconfigured view round-trips as `{}` — the caller
/// (service layer) is responsible for merging with the `viewType`
/// header.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ViewConfig {
    /// Story 2.5 — Table / Kanban dispatcher. Serialized only when
    /// non-default (Table) so pre-2.5 empty configs still round-trip
    /// to `{}` (Task 4 regression gate). Kanban configs carry
    /// `"viewType": "kanban"` explicitly.
    #[serde(default, skip_serializing_if = "ViewType::is_table")]
    pub view_type: ViewType,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<Filter>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sorts: Vec<Sort>,
    /// Canonical property name (case-preserving) when grouping is on.
    /// `None` ↔ grouping off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_by: Option<String>,
}

impl ViewConfig {
    /// `true` when the config has no filters, no sorts, and no group-by,
    /// AND the view type is Table. Story 2.4's original fast-path rule
    /// extended in 2.5: Kanban configs ALWAYS traverse the filter
    /// builder even when filters/sorts are empty, because grouping must
    /// always apply (see Story 2.5 Dev Notes §Architecture Compliance).
    pub fn is_default(&self) -> bool {
        matches!(self.view_type, ViewType::Table)
            && self.filters.is_empty()
            && self.sorts.is_empty()
            && self.group_by.is_none()
    }
}

/// Frontend rendering dispatcher stored on the `collection-view`
/// block's `properties.viewType`. Closed at compile time; all five
/// variants land by Story 2.8 (Timeline being the last one).
///
/// `Default = Table` so a freshly-created view block is consistent
/// with `BlockType::CollectionView::default_properties()`.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ViewType {
    #[default]
    Table,
    Kanban,
    Calendar,
    Gallery,
    Timeline,
}

impl ViewType {
    /// Used by `ViewConfig`'s `skip_serializing_if` to keep pre-2.5 empty
    /// configs bit-identical on the wire.
    pub fn is_table(&self) -> bool {
        matches!(self, ViewType::Table)
    }
}

impl std::str::FromStr for ViewType {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "table" => Ok(ViewType::Table),
            "kanban" => Ok(ViewType::Kanban),
            "calendar" => Ok(ViewType::Calendar),
            "gallery" => Ok(ViewType::Gallery),
            "timeline" => Ok(ViewType::Timeline),
            _ => Err(format!("Invalid view type: {s}")),
        }
    }
}

/// One row of the Filter popover. `property` is the canonical property
/// name from the parent collection's schema; operator/value must be
/// compatible with that property's type — enforced by
/// [`Filter::validate_value_against`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Filter {
    pub property: String,
    pub operator: FilterOperator,
    /// `None` for operators that take no value (`IsEmpty` / `IsNotEmpty`).
    /// `Some(v)` for every other operator; the shape of `v` depends on
    /// the property's `PropertyType` (see the operator matrix).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
}

/// Operators supported by the filter engine. See
/// [`OPERATOR_TYPE_MATRIX`] and [`FilterOperator::is_compatible_with`]
/// for the per-property-type allow-list.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum FilterOperator {
    Equals,
    NotEquals,
    // text-family
    Contains,
    NotContains,
    StartsWith,
    EndsWith,
    // number-family
    Gt,
    Gte,
    Lt,
    Lte,
    // date-family
    Before,
    After,
    OnOrBefore,
    OnOrAfter,
    // universal
    IsEmpty,
    IsNotEmpty,
    // multi-select-family
    ContainsAny,
    ContainsAll,
}

impl FilterOperator {
    /// Return `true` if the snake_case wire string matches this variant.
    /// Used by the GraphQL resolver to convert `FilterInputGql.operator`
    /// back into a typed enum.
    pub fn as_str(&self) -> &'static str {
        match self {
            FilterOperator::Equals => "equals",
            FilterOperator::NotEquals => "not_equals",
            FilterOperator::Contains => "contains",
            FilterOperator::NotContains => "not_contains",
            FilterOperator::StartsWith => "starts_with",
            FilterOperator::EndsWith => "ends_with",
            FilterOperator::Gt => "gt",
            FilterOperator::Gte => "gte",
            FilterOperator::Lt => "lt",
            FilterOperator::Lte => "lte",
            FilterOperator::Before => "before",
            FilterOperator::After => "after",
            FilterOperator::OnOrBefore => "on_or_before",
            FilterOperator::OnOrAfter => "on_or_after",
            FilterOperator::IsEmpty => "is_empty",
            FilterOperator::IsNotEmpty => "is_not_empty",
            FilterOperator::ContainsAny => "contains_any",
            FilterOperator::ContainsAll => "contains_all",
        }
    }

    /// True when this operator is in the allow-list for the given
    /// `PropertyType`. Single source of truth for the matrix; both the
    /// Rust validator and the frontend operator picker consume this.
    pub fn is_compatible_with(&self, property_type: PropertyType) -> bool {
        operators_for(property_type).contains(self)
    }

    /// `true` when this operator takes a value (every operator except
    /// `IsEmpty` / `IsNotEmpty`).
    pub fn takes_value(&self) -> bool {
        !matches!(self, FilterOperator::IsEmpty | FilterOperator::IsNotEmpty)
    }
}

impl std::fmt::Display for FilterOperator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for FilterOperator {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "equals" => Ok(FilterOperator::Equals),
            "not_equals" => Ok(FilterOperator::NotEquals),
            "contains" => Ok(FilterOperator::Contains),
            "not_contains" => Ok(FilterOperator::NotContains),
            "starts_with" => Ok(FilterOperator::StartsWith),
            "ends_with" => Ok(FilterOperator::EndsWith),
            "gt" => Ok(FilterOperator::Gt),
            "gte" => Ok(FilterOperator::Gte),
            "lt" => Ok(FilterOperator::Lt),
            "lte" => Ok(FilterOperator::Lte),
            "before" => Ok(FilterOperator::Before),
            "after" => Ok(FilterOperator::After),
            "on_or_before" => Ok(FilterOperator::OnOrBefore),
            "on_or_after" => Ok(FilterOperator::OnOrAfter),
            "is_empty" => Ok(FilterOperator::IsEmpty),
            "is_not_empty" => Ok(FilterOperator::IsNotEmpty),
            "contains_any" => Ok(FilterOperator::ContainsAny),
            "contains_all" => Ok(FilterOperator::ContainsAll),
            _ => Err(format!("Invalid filter operator: {s}")),
        }
    }
}

const COMPUTED_OPERATORS: &[FilterOperator] = &[
    FilterOperator::Equals,
    FilterOperator::NotEquals,
    FilterOperator::Contains,
    FilterOperator::NotContains,
    FilterOperator::Gt,
    FilterOperator::Gte,
    FilterOperator::Lt,
    FilterOperator::Lte,
    FilterOperator::IsEmpty,
    FilterOperator::IsNotEmpty,
];

/// Per-type operator allow-list — the single source of truth backing
/// [`FilterOperator::is_compatible_with`] and the frontend picker.
pub const OPERATOR_TYPE_MATRIX: &[(PropertyType, &[FilterOperator])] = &[
    (
        PropertyType::Text,
        &[
            FilterOperator::Equals,
            FilterOperator::NotEquals,
            FilterOperator::Contains,
            FilterOperator::NotContains,
            FilterOperator::StartsWith,
            FilterOperator::EndsWith,
            FilterOperator::IsEmpty,
            FilterOperator::IsNotEmpty,
        ],
    ),
    (
        PropertyType::Number,
        &[
            FilterOperator::Equals,
            FilterOperator::NotEquals,
            FilterOperator::Gt,
            FilterOperator::Gte,
            FilterOperator::Lt,
            FilterOperator::Lte,
            FilterOperator::IsEmpty,
            FilterOperator::IsNotEmpty,
        ],
    ),
    (
        PropertyType::Date,
        &[
            FilterOperator::Equals,
            FilterOperator::NotEquals,
            FilterOperator::Before,
            FilterOperator::After,
            FilterOperator::OnOrBefore,
            FilterOperator::OnOrAfter,
            FilterOperator::IsEmpty,
            FilterOperator::IsNotEmpty,
        ],
    ),
    (
        PropertyType::Boolean,
        &[
            FilterOperator::Equals,
            FilterOperator::NotEquals,
            FilterOperator::IsEmpty,
            FilterOperator::IsNotEmpty,
        ],
    ),
    (
        PropertyType::Select,
        &[
            FilterOperator::Equals,
            FilterOperator::NotEquals,
            FilterOperator::IsEmpty,
            FilterOperator::IsNotEmpty,
        ],
    ),
    (
        PropertyType::MultiSelect,
        &[
            FilterOperator::ContainsAny,
            FilterOperator::ContainsAll,
            FilterOperator::IsEmpty,
            FilterOperator::IsNotEmpty,
        ],
    ),
    (
        PropertyType::Relation,
        &[
            FilterOperator::Equals,
            FilterOperator::NotEquals,
            FilterOperator::IsEmpty,
            FilterOperator::IsNotEmpty,
        ],
    ),
    (
        PropertyType::File,
        &[
            FilterOperator::Equals,
            FilterOperator::NotEquals,
            FilterOperator::IsEmpty,
            FilterOperator::IsNotEmpty,
        ],
    ),
    // Computed columns — their result may be a number, a text, a date or
    // a boolean, so they take the operators that make sense on any
    // scalar. Evaluated in memory after the SQL pass
    // (`view_service::list_filtered_entries`).
    (PropertyType::Formula, COMPUTED_OPERATORS),
    (PropertyType::Rollup, COMPUTED_OPERATORS),
    // Disabled type — empty allow-list. `validate_new_property`
    // prevents it from appearing in a schema, so any filter against it
    // is rejected as "incompatible operator" further upstream.
    (PropertyType::ApiEmbed, &[]),
];

fn operators_for(property_type: PropertyType) -> &'static [FilterOperator] {
    OPERATOR_TYPE_MATRIX
        .iter()
        .find(|(t, _)| *t == property_type)
        .map(|(_, ops)| *ops)
        .unwrap_or(&[])
}

impl Filter {
    /// Validate the filter's value against the declared property type
    /// and operator. Returns `Ok(())` when the pair is well-formed.
    ///
    /// Rules:
    /// 1. `IsEmpty` / `IsNotEmpty` MUST carry no value.
    /// 2. Every other operator MUST carry a value.
    /// 3. `ContainsAny` / `ContainsAll` require a JSON array of strings.
    /// 4. All other value-taking operators run their value through
    ///    [`PropertyType::validate_value`] so downstream canonicalization
    ///    (UTC date, trimmed text, UUID parse, etc.) stays consistent
    ///    with the entry-write path.
    pub fn validate_value_against(&self, property_type: PropertyType) -> Result<(), String> {
        if !self.operator.is_compatible_with(property_type) {
            return Err(format!(
                "Operator '{}' is not compatible with property type '{}'",
                self.operator.as_str(),
                property_type_label(property_type),
            ));
        }

        if !self.operator.takes_value() {
            // is_empty / is_not_empty must carry no value.
            if self.value.is_some() {
                return Err(format!(
                    "Operator '{}' takes no value",
                    self.operator.as_str()
                ));
            }
            return Ok(());
        }

        // Value-taking operator — value must be present.
        let Some(value) = &self.value else {
            return Err(format!(
                "Operator '{}' requires a value",
                self.operator.as_str()
            ));
        };

        // Multi-select operators want a JSON array of strings.
        if matches!(
            self.operator,
            FilterOperator::ContainsAny | FilterOperator::ContainsAll
        ) {
            let arr = value.as_array().ok_or_else(|| {
                format!(
                    "Operator '{}' requires an array of strings",
                    self.operator.as_str()
                )
            })?;
            for item in arr {
                if !item.is_string() {
                    return Err(format!(
                        "Operator '{}' requires an array of strings",
                        self.operator.as_str()
                    ));
                }
            }
            return Ok(());
        }

        // Computed columns have no declared value type: any scalar is a
        // valid operand, compared at evaluation time.
        if property_type.is_computed() {
            if value.is_string() || value.is_number() || value.is_boolean() {
                return Ok(());
            }
            return Err(format!(
                "Operator '{}' requires a text, number or boolean value",
                self.operator.as_str()
            ));
        }

        // Every other value-taking operator: validate the value
        // against the property's declared type. Reuses the Story 2.3
        // entry-value canonicalizer so filter values and stored values
        // apply the exact same coercion rules.
        property_type.validate_value(value).map(|_| ())
    }
}

pub fn property_type_label(pt: PropertyType) -> &'static str {
    match pt {
        PropertyType::Text => "text",
        PropertyType::Number => "number",
        PropertyType::Date => "date",
        PropertyType::Boolean => "boolean",
        PropertyType::Select => "select",
        PropertyType::MultiSelect => "multi-select",
        PropertyType::Relation => "relation",
        PropertyType::File => "file",
        PropertyType::Formula => "formula",
        PropertyType::Rollup => "rollup",
        PropertyType::ApiEmbed => "api-embed",
    }
}

// ============================================================
// Sort — ordered by list position (primary, secondary, ...)
// ============================================================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Sort {
    pub property: String,
    pub direction: SortDirection,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SortDirection {
    Asc,
    Desc,
}

impl SortDirection {
    pub fn as_sql(&self) -> &'static str {
        match self {
            SortDirection::Asc => "ASC",
            SortDirection::Desc => "DESC",
        }
    }
}

impl std::str::FromStr for SortDirection {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "asc" => Ok(SortDirection::Asc),
            "desc" => Ok(SortDirection::Desc),
            _ => Err(format!("Invalid sort direction: {s}")),
        }
    }
}

impl std::fmt::Display for SortDirection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            SortDirection::Asc => "asc",
            SortDirection::Desc => "desc",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // ============================================================
    // ViewConfig wire-format discipline
    // ============================================================

    #[test]
    fn serde_round_trip_default_is_minimal_json() {
        // Regression gate: empty config MUST serialize to `{}` so a
        // freshly-created view's `properties` JSONB is bit-identical
        // to `BlockType::CollectionView::default_properties()` after
        // the `viewType` header is merged.
        let json = serde_json::to_value(ViewConfig::default()).unwrap();
        assert_eq!(json, serde_json::json!({}));
    }

    #[test]
    fn is_default_true_for_empty_config() {
        assert!(ViewConfig::default().is_default());
    }

    #[test]
    fn is_default_false_when_any_field_set() {
        let with_filter = ViewConfig {
            filters: vec![Filter {
                property: "Amount".to_string(),
                operator: FilterOperator::Gt,
                value: Some(json!(1)),
            }],
            ..Default::default()
        };
        assert!(!with_filter.is_default());

        let with_sort = ViewConfig {
            sorts: vec![Sort {
                property: "Title".to_string(),
                direction: SortDirection::Asc,
            }],
            ..Default::default()
        };
        assert!(!with_sort.is_default());

        let with_group = ViewConfig {
            group_by: Some("Status".to_string()),
            ..Default::default()
        };
        assert!(!with_group.is_default());
    }

    #[test]
    fn serde_round_trip_full_config() {
        let config = ViewConfig {
            view_type: ViewType::Table,
            filters: vec![
                Filter {
                    property: "Amount".to_string(),
                    operator: FilterOperator::Gt,
                    value: Some(json!(100)),
                },
                Filter {
                    property: "Status".to_string(),
                    operator: FilterOperator::IsEmpty,
                    value: None,
                },
            ],
            sorts: vec![Sort {
                property: "Due Date".to_string(),
                direction: SortDirection::Asc,
            }],
            group_by: Some("Status".to_string()),
        };

        let serialized = serde_json::to_value(&config).unwrap();
        let expected = serde_json::json!({
            "filters": [
                { "property": "Amount", "operator": "gt", "value": 100 },
                { "property": "Status", "operator": "is_empty" }
            ],
            "sorts": [
                { "property": "Due Date", "direction": "asc" }
            ],
            "groupBy": "Status"
        });
        assert_eq!(serialized, expected);

        let back: ViewConfig = serde_json::from_value(serialized).unwrap();
        assert_eq!(back, config);
    }

    #[test]
    fn serde_absent_filters_sorts_groupby_parse_as_empty() {
        let v: ViewConfig = serde_json::from_value(serde_json::json!({})).unwrap();
        assert!(v.filters.is_empty());
        assert!(v.sorts.is_empty());
        assert!(v.group_by.is_none());
    }

    // ============================================================
    // OPERATOR_TYPE_MATRIX — one assertion per row, both + and -
    // ============================================================

    #[test]
    fn operator_compatibility_matrix() {
        use FilterOperator::*;
        use PropertyType::*;

        let cases: &[(PropertyType, &[FilterOperator], &[FilterOperator])] = &[
            (
                Text,
                &[
                    Equals,
                    NotEquals,
                    Contains,
                    NotContains,
                    StartsWith,
                    EndsWith,
                    IsEmpty,
                    IsNotEmpty,
                ],
                &[Gt, Gte, Lt, Lte, Before, After, ContainsAny, ContainsAll],
            ),
            (
                Number,
                &[Equals, NotEquals, Gt, Gte, Lt, Lte, IsEmpty, IsNotEmpty],
                &[Contains, Before, After, ContainsAny],
            ),
            (
                Date,
                &[
                    Equals, NotEquals, Before, After, OnOrBefore, OnOrAfter, IsEmpty, IsNotEmpty,
                ],
                &[Contains, Gt, ContainsAny],
            ),
            (
                Boolean,
                &[Equals, NotEquals, IsEmpty, IsNotEmpty],
                &[Contains, Gt, Before, ContainsAny],
            ),
            (
                Select,
                &[Equals, NotEquals, IsEmpty, IsNotEmpty],
                &[Contains, Gt, Before, ContainsAny],
            ),
            (
                MultiSelect,
                &[ContainsAny, ContainsAll, IsEmpty, IsNotEmpty],
                &[Equals, NotEquals, Contains, Gt],
            ),
            (
                Relation,
                &[Equals, NotEquals, IsEmpty, IsNotEmpty],
                &[Contains, Gt, ContainsAny],
            ),
            (
                File,
                &[Equals, NotEquals, IsEmpty, IsNotEmpty],
                &[Contains, Gt, ContainsAny],
            ),
            (
                Formula,
                &[Equals, Contains, Gt, IsEmpty],
                &[ContainsAny, Before],
            ),
            (
                Rollup,
                &[Equals, Contains, Gt, IsEmpty],
                &[ContainsAny, Before],
            ),
            (ApiEmbed, &[], &[Equals, Contains, Gt]),
        ];

        for (pt, allowed, forbidden) in cases {
            for op in *allowed {
                assert!(
                    op.is_compatible_with(*pt),
                    "{op:?} should be compatible with {pt:?}"
                );
            }
            for op in *forbidden {
                assert!(
                    !op.is_compatible_with(*pt),
                    "{op:?} should NOT be compatible with {pt:?}"
                );
            }
        }
    }

    #[test]
    fn filter_operator_from_str_round_trip() {
        for op in [
            FilterOperator::Equals,
            FilterOperator::NotEquals,
            FilterOperator::Contains,
            FilterOperator::NotContains,
            FilterOperator::StartsWith,
            FilterOperator::EndsWith,
            FilterOperator::Gt,
            FilterOperator::Gte,
            FilterOperator::Lt,
            FilterOperator::Lte,
            FilterOperator::Before,
            FilterOperator::After,
            FilterOperator::OnOrBefore,
            FilterOperator::OnOrAfter,
            FilterOperator::IsEmpty,
            FilterOperator::IsNotEmpty,
            FilterOperator::ContainsAny,
            FilterOperator::ContainsAll,
        ] {
            let s = op.as_str();
            let parsed: FilterOperator = s.parse().unwrap();
            assert_eq!(parsed, op);
            assert_eq!(format!("{op}"), s);
        }

        assert!("unknown-op".parse::<FilterOperator>().is_err());
    }

    // ============================================================
    // Filter::validate_value_against
    // ============================================================

    #[test]
    fn filter_validate_rejects_value_on_empty_operators() {
        let filter = Filter {
            property: "Status".to_string(),
            operator: FilterOperator::IsEmpty,
            value: Some(json!("should-not-be-here")),
        };
        let err = filter
            .validate_value_against(PropertyType::Text)
            .unwrap_err();
        assert!(err.contains("takes no value"));
    }

    #[test]
    fn filter_validate_rejects_missing_value_on_value_operators() {
        let filter = Filter {
            property: "Amount".to_string(),
            operator: FilterOperator::Gt,
            value: None,
        };
        let err = filter
            .validate_value_against(PropertyType::Number)
            .unwrap_err();
        assert!(err.contains("requires a value"));
    }

    #[test]
    fn filter_validate_rejects_incompatible_operator() {
        let filter = Filter {
            property: "Title".to_string(),
            operator: FilterOperator::Gt,
            value: Some(json!("abc")),
        };
        let err = filter
            .validate_value_against(PropertyType::Text)
            .unwrap_err();
        assert!(err.contains("not compatible"));
    }

    #[test]
    fn filter_validate_normalizes_date_value_to_utc() {
        // Inherits the Story 2.3 `PropertyType::validate_value`
        // canonicalization. A filter with an offset-bearing ISO 8601
        // date is accepted — the pipeline normalizes before querying.
        let filter = Filter {
            property: "Due".to_string(),
            operator: FilterOperator::After,
            value: Some(json!("2026-05-01T02:00:00+02:00")),
        };
        filter.validate_value_against(PropertyType::Date).unwrap();
    }

    #[test]
    fn filter_validate_rejects_scalar_for_contains_any() {
        let filter = Filter {
            property: "Tags".to_string(),
            operator: FilterOperator::ContainsAny,
            value: Some(json!("red")),
        };
        let err = filter
            .validate_value_against(PropertyType::MultiSelect)
            .unwrap_err();
        assert!(err.contains("array of strings"));
    }

    #[test]
    fn filter_validate_rejects_non_string_items_in_contains_all() {
        let filter = Filter {
            property: "Tags".to_string(),
            operator: FilterOperator::ContainsAll,
            value: Some(json!(["red", 42])),
        };
        let err = filter
            .validate_value_against(PropertyType::MultiSelect)
            .unwrap_err();
        assert!(err.contains("array of strings"));
    }

    #[test]
    fn filter_validate_accepts_valid_contains_any() {
        let filter = Filter {
            property: "Tags".to_string(),
            operator: FilterOperator::ContainsAny,
            value: Some(json!(["red", "blue"])),
        };
        filter
            .validate_value_against(PropertyType::MultiSelect)
            .unwrap();
    }

    #[test]
    fn filter_validate_accepts_is_empty_without_value() {
        let filter = Filter {
            property: "Status".to_string(),
            operator: FilterOperator::IsEmpty,
            value: None,
        };
        filter.validate_value_against(PropertyType::Text).unwrap();
    }

    // ============================================================
    // SortDirection
    // ============================================================

    #[test]
    fn sort_direction_round_trip() {
        assert_eq!("asc".parse::<SortDirection>().unwrap(), SortDirection::Asc);
        assert_eq!(
            "desc".parse::<SortDirection>().unwrap(),
            SortDirection::Desc
        );
        assert_eq!(format!("{}", SortDirection::Asc), "asc");
        assert_eq!(format!("{}", SortDirection::Desc), "desc");
        assert_eq!(SortDirection::Asc.as_sql(), "ASC");
        assert_eq!(SortDirection::Desc.as_sql(), "DESC");
        assert!("sideways".parse::<SortDirection>().is_err());
    }

    // ============================================================
    // Story 2.5 — ViewType + ViewConfig.view_type wire discipline
    // ============================================================

    #[test]
    fn view_type_serializes_to_snake_case() {
        assert_eq!(
            serde_json::to_value(ViewType::Table).unwrap(),
            json!("table")
        );
        assert_eq!(
            serde_json::to_value(ViewType::Kanban).unwrap(),
            json!("kanban")
        );
        assert_eq!(
            serde_json::to_value(ViewType::Calendar).unwrap(),
            json!("calendar")
        );
        assert_eq!(
            serde_json::to_value(ViewType::Gallery).unwrap(),
            json!("gallery")
        );
        assert_eq!(
            serde_json::to_value(ViewType::Timeline).unwrap(),
            json!("timeline")
        );
    }

    #[test]
    fn view_type_rejects_unknown_string() {
        // Timeline (Story 2.8) is the LAST closed variant — every
        // historical placeholder is now real. Probe several synthetic
        // invalid names so a future author who spots `"foobar"` does
        // not assume one example is sufficient. The variations cover:
        // a plain unknown string, a casing mismatch (`"Gallery"` vs
        // canonical `"gallery"`), and the empty string.
        for probe in ["foobar", "banana", "Gallery", ""] {
            let err: Result<ViewType, _> = serde_json::from_value(json!(probe));
            assert!(
                err.is_err(),
                "unknown wire string {probe:?} must fail to deserialize",
            );
        }
    }

    #[test]
    fn view_type_accepts_calendar() {
        let parsed: ViewType = serde_json::from_value(json!("calendar")).unwrap();
        assert_eq!(parsed, ViewType::Calendar);
        let parsed: ViewType = "calendar".parse().unwrap();
        assert_eq!(parsed, ViewType::Calendar);
    }

    #[test]
    fn view_type_accepts_gallery() {
        let parsed: ViewType = serde_json::from_value(json!("gallery")).unwrap();
        assert_eq!(parsed, ViewType::Gallery);
        let parsed: ViewType = "gallery".parse().unwrap();
        assert_eq!(parsed, ViewType::Gallery);
    }

    #[test]
    fn view_type_accepts_timeline() {
        let parsed: ViewType = serde_json::from_value(json!("timeline")).unwrap();
        assert_eq!(parsed, ViewType::Timeline);
        let parsed: ViewType = "timeline".parse().unwrap();
        assert_eq!(parsed, ViewType::Timeline);
    }

    #[test]
    fn view_type_default_is_table() {
        assert_eq!(ViewType::default(), ViewType::Table);
    }

    #[test]
    fn serde_round_trip_kanban_explicitly_serializes_view_type() {
        let config = ViewConfig {
            view_type: ViewType::Kanban,
            filters: vec![],
            sorts: vec![],
            group_by: Some("Status".to_string()),
        };
        let serialized = serde_json::to_value(&config).unwrap();
        assert_eq!(
            serialized,
            json!({ "viewType": "kanban", "groupBy": "Status" })
        );
        let back: ViewConfig = serde_json::from_value(serialized).unwrap();
        assert_eq!(back, config);
    }

    #[test]
    fn serde_round_trip_calendar_explicitly_serializes_view_type() {
        let config = ViewConfig {
            view_type: ViewType::Calendar,
            filters: vec![],
            sorts: vec![],
            group_by: Some("Due".to_string()),
        };
        let serialized = serde_json::to_value(&config).unwrap();
        assert_eq!(
            serialized,
            json!({ "viewType": "calendar", "groupBy": "Due" })
        );
        let back: ViewConfig = serde_json::from_value(serialized).unwrap();
        assert_eq!(back, config);
    }

    #[test]
    fn serde_round_trip_gallery_explicitly_serializes_view_type() {
        // Story 2.7 — Gallery has no required axis property, so the
        // round-trip can omit `groupBy`. `viewType` MUST still appear
        // explicitly because Gallery is not the default variant.
        let config = ViewConfig {
            view_type: ViewType::Gallery,
            filters: vec![],
            sorts: vec![],
            group_by: None,
        };
        let serialized = serde_json::to_value(&config).unwrap();
        assert_eq!(serialized, json!({ "viewType": "gallery" }));
        let back: ViewConfig = serde_json::from_value(serialized).unwrap();
        assert_eq!(back, config);
    }

    #[test]
    fn serde_round_trip_timeline_explicitly_serializes_view_type() {
        // Story 2.8 — Timeline reuses `groupBy` as the Date axis
        // (mirror Calendar). The round-trip carries an explicit
        // Date-typed `groupBy`; `viewType` MUST appear explicitly
        // because Timeline is not the default variant.
        let config = ViewConfig {
            view_type: ViewType::Timeline,
            filters: vec![],
            sorts: vec![],
            group_by: Some("Due".to_string()),
        };
        let serialized = serde_json::to_value(&config).unwrap();
        assert_eq!(
            serialized,
            json!({ "viewType": "timeline", "groupBy": "Due" })
        );
        let back: ViewConfig = serde_json::from_value(serialized).unwrap();
        assert_eq!(back, config);
    }

    #[test]
    fn is_default_returns_false_for_kanban() {
        let config = ViewConfig {
            view_type: ViewType::Kanban,
            ..Default::default()
        };
        assert!(!config.is_default());
    }

    #[test]
    fn is_default_returns_false_for_calendar() {
        let config = ViewConfig {
            view_type: ViewType::Calendar,
            ..Default::default()
        };
        assert!(!config.is_default());
    }

    #[test]
    fn is_default_returns_false_for_gallery() {
        let config = ViewConfig {
            view_type: ViewType::Gallery,
            ..Default::default()
        };
        assert!(!config.is_default());
    }

    #[test]
    fn is_default_returns_false_for_timeline() {
        let config = ViewConfig {
            view_type: ViewType::Timeline,
            ..Default::default()
        };
        assert!(!config.is_default());
    }

    #[test]
    fn is_default_table_with_no_filters_is_true() {
        let config = ViewConfig {
            view_type: ViewType::Table,
            ..Default::default()
        };
        assert!(config.is_default());
    }
}
