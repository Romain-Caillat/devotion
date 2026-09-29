//! platform/work-offline — what a database lets each device keep.
//!
//! Stored on the collection as `properties.offline`. Absent means
//! [`OfflinePolicy::Visited`]. Pure shape: both write paths (the
//! dedicated route and the generic PATCH) parse through this one enum,
//! so the accepted values cannot drift apart.

/// Replication policy of a database on the devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfflinePolicy {
    /// Downloaded in the background and kept fresh.
    Always,
    /// Kept once visited (the default).
    Visited,
    /// Never written to a device's storage.
    Never,
}

impl OfflinePolicy {
    pub const WIRE_VALUES: [&'static str; 3] = ["always", "visited", "never"];

    pub fn from_wire_str(s: &str) -> Option<Self> {
        match s {
            "always" => Some(Self::Always),
            "visited" => Some(Self::Visited),
            "never" => Some(Self::Never),
            _ => None,
        }
    }

    pub fn as_wire_str(self) -> &'static str {
        match self {
            Self::Always => "always",
            Self::Visited => "visited",
            Self::Never => "never",
        }
    }

    /// Parse a JSON value as a policy: only the three strings pass.
    pub fn from_json(value: &serde_json::Value) -> Option<Self> {
        value.as_str().and_then(Self::from_wire_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_three_policies_parse() {
        for s in OfflinePolicy::WIRE_VALUES {
            assert_eq!(
                OfflinePolicy::from_wire_str(s).map(|p| p.as_wire_str()),
                Some(s)
            );
        }
        for bad in [
            serde_json::json!("Always"),
            serde_json::json!(null),
            serde_json::json!(1),
            serde_json::json!(""),
        ] {
            assert_eq!(OfflinePolicy::from_json(&bad), None, "{bad}");
        }
    }
}
