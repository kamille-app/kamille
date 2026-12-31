//! Website only. The caller supplies the account from the verified session
//! and owns first-use inserts and comparisons against a stored mailbox digest.
use serde_json::{Value, json};

pub(crate) fn preferences(stored: &Value) -> Value {
    let email = |key: &str| stored[key] != false;
    let bell = |key: &str| stored["inApp"][key] != false;
    // Even a null or malformed summaries field supersedes the legacy select.
    let enabled = |period: &str| match stored.get("summaries") {
        Some(flags) => flags[period] == true,
        None => stored["summary"] == period,
    };
    let daily = enabled("daily");
    let weekly = enabled("weekly");
    let monthly = enabled("monthly");
    let summary = match (daily, weekly, monthly) {
        (true, false, false) => "daily",
        (false, true, false) => "weekly",
        (false, false, true) => "monthly",
        _ => "off",
    };
    json!({
        "follows": email("follows"),
        "likes": email("likes"),
        "comments": email("comments"),
        "syncFailures": email("syncFailures"),
        "checkInReady": email("checkInReady"),
        "inApp": {
            "follows": bell("follows"),
            "likes": bell("likes"),
            "comments": bell("comments"),
            "syncFailures": bell("syncFailures"),
            "followRequests": bell("followRequests"),
            "reconnectNeeded": bell("reconnectNeeded"),
            "importFinished": bell("importFinished"),
            "checkInReady": bell("checkInReady"),
        },
        "summary": summary,
        "summaries": { "daily": daily, "weekly": weekly, "monthly": monthly },
        "summaryTrouble": null,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_false_opts_out_and_only_public_switches_are_returned() {
        let result = preferences(&json!({
            "likes": false, "comments": "false", "syncFailures": 0,
            "account": {}, "summarySentThrough": "2026-01-01",
            "inApp": {"comments":false, "followRequests":false, "moderation":false}
        }));
        assert_eq!(
            result,
            json!({
                "follows":true, "likes":false, "comments":true, "syncFailures":true,
                "checkInReady":true, "summary":"off", "summaryTrouble":null,
                "summaries":{"daily":false, "weekly":false, "monthly":false},
                "inApp":{
                    "follows":true, "likes":true, "comments":false, "syncFailures":true,
                    "followRequests":false, "reconnectNeeded":true, "importFinished":true,
                    "checkInReady":true
                }
            })
        );
    }

    #[test]
    fn summaries_override_legacy_even_when_malformed_or_multiple() {
        let legacy = preferences(&json!({"summary":"weekly"}));
        assert_eq!(legacy["summary"], "weekly");
        assert_eq!(legacy["summaries"]["weekly"], true);
        for flags in [
            json!(null),
            json!([]),
            json!({"daily":"true"}),
            json!({"weekly":false}),
        ] {
            assert_eq!(
                preferences(&json!({"summary":"weekly", "summaries":flags})),
                preferences(&json!({}))
            );
        }
        let multiple = preferences(&json!({"summaries":{"daily":true,"monthly":true}}));
        assert_eq!(multiple["summary"], "off");
        assert_eq!(
            multiple["summaries"],
            json!({"daily":true, "weekly":false, "monthly":true})
        );
    }
}
