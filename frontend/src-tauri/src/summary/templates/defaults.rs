/// Embedded default templates using compile-time inclusion
///
/// These templates are bundled into the binary and serve as fallbacks
/// when custom templates are not available.

/// Daily standup template for engineering/product teams
pub const DAILY_STANDUP: &str = include_str!("../../../templates/daily_standup.json");

/// Standard meeting notes template
pub const STANDARD_MEETING: &str = include_str!("../../../templates/standard_meeting.json");

/// Sales call notes: deal status, objections, commitments, CRM update
pub const SALES_CALL: &str = include_str!("../../../templates/sales_call.json");

/// Insurance sales call notes: coverage, health details mentioned, plans quoted
pub const INSURANCE_SALES_CALL: &str = include_str!("../../../templates/insurance_sales_call.json");

/// Internal meeting notes: decisions, action items, open questions
pub const INTERNAL_MEETING: &str = include_str!("../../../templates/internal_meeting.json");

/// Client review notes: sentiment, requests, renewal signals
pub const CLIENT_REVIEW: &str = include_str!("../../../templates/client_review.json");

/// Registry of all built-in templates
///
/// Maps template identifiers to their embedded JSON content
pub fn get_builtin_templates() -> Vec<(&'static str, &'static str)> {
    vec![
        ("sales_call", SALES_CALL),
        ("insurance_sales_call", INSURANCE_SALES_CALL),
        ("internal_meeting", INTERNAL_MEETING),
        ("client_review", CLIENT_REVIEW),
        ("daily_standup", DAILY_STANDUP),
        ("standard_meeting", STANDARD_MEETING),
    ]
}

/// Get a built-in template by identifier
///
/// # Arguments
/// * `id` - Template identifier (e.g., "daily_standup", "standard_meeting")
///
/// # Returns
/// The template JSON content if found, None otherwise
pub fn get_builtin_template(id: &str) -> Option<&'static str> {
    match id {
        "sales_call" => Some(SALES_CALL),
        "insurance_sales_call" => Some(INSURANCE_SALES_CALL),
        "internal_meeting" => Some(INTERNAL_MEETING),
        "client_review" => Some(CLIENT_REVIEW),
        "daily_standup" => Some(DAILY_STANDUP),
        "standard_meeting" => Some(STANDARD_MEETING),
        _ => None,
    }
}

/// List all built-in template identifiers
pub fn list_builtin_template_ids() -> Vec<&'static str> {
    vec![
        "sales_call",
        "insurance_sales_call",
        "internal_meeting",
        "client_review",
        "daily_standup",
        "standard_meeting",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_builtin_templates_valid_json() {
        for (id, content) in get_builtin_templates() {
            let parsed = crate::summary::templates::validate_and_parse_template(content);
            assert!(parsed.is_ok(), "Built-in template '{}' is invalid: {:?}", id, parsed.err());
            let result = serde_json::from_str::<serde_json::Value>(content);
            assert!(
                result.is_ok(),
                "Built-in template '{}' contains invalid JSON: {:?}",
                id,
                result.err()
            );
        }
    }

    #[test]
    fn test_get_builtin_template() {
        assert!(get_builtin_template("daily_standup").is_some());
        assert!(get_builtin_template("standard_meeting").is_some());
        assert!(get_builtin_template("sales_call").is_some());
        assert!(get_builtin_template("insurance_sales_call").is_some());
        assert!(get_builtin_template("internal_meeting").is_some());
        assert!(get_builtin_template("client_review").is_some());
        assert!(get_builtin_template("nonexistent").is_none());
    }
}
