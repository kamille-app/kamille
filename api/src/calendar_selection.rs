//! Change the calendar selection under the same account lock as sync. Only
//! a committed, checked receipt can ask the gateway to start a provider run.
use crate::parse_uuid;
use serde::Deserialize;

pub(crate) const LIMIT: usize = 40960;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Input {
    calendar_ids: Vec<String>,
}
pub(crate) fn selection(body: &[u8]) -> Option<Vec<String>> {
    let Input { calendar_ids } = serde_json::from_slice(body).ok()?;
    (calendar_ids.len() <= 1000 && calendar_ids.iter().all(|s| parse_uuid(s).is_some()))
        .then_some(calendar_ids)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn accepts_only_the_requested_selection() {
        let id = "a0689a67-fc81-4dbc-950b-91a69d8c2ab2";
        let input = json!({"calendarIds":[id,id]});
        assert_eq!(
            selection(input.to_string().as_bytes()),
            Some(vec![id.to_owned(), id.to_owned()])
        );
        assert!(selection(json!({"calendarIds":vec![id;1001]}).to_string().as_bytes()).is_none());
        assert!(selection(br#"{"calendarIds":[],"userId":"other"}"#).is_none());
    }
}
