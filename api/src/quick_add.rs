//! Preview simple titles, priorities and labels. Bun owns the full quick-add
//! grammar and initializes an Inbox for accounts without a live one.
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use regex::Regex;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::sync::LazyLock;

use crate::{ApiError, User, database::PREPARE, pagination::param};

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/v1/tasks/quick-add", get(quick_add))
}

// A possible date, time, repeat or project anywhere defers the whole input.
// typed-date also treats periods and commas *inside* words as separators.
// Its weekday lookup uses "in", which also finds "constructor".
static COMPLEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)[0-9#@]|(?:^|[.,])(?:tod|today|tom|tomorrow|tmr|next|weekend|",
        r"sun|sunday|mon|monday|tue|tues|tuesday|wed|wednesday|thu|thur|thurs|",
        r"thursday|fri|friday|sat|saturday|constructor|noon|midday|midnight|",
        r"every|ev|everyday|after)(?:$|[.,!])"
    ))
    .unwrap()
});

struct Preview<'a> {
    title: String,
    labels: Vec<&'a str>,
    priority: Option<u8>,
    matches: Vec<Value>,
}

fn preview(text: &str) -> Option<Preview<'_>> {
    let mut title = String::new();
    let mut labels: Vec<&str> = Vec::new();
    let mut priority = None;
    let mut matches = Vec::new();
    let mut offset = 0;
    // Each JS whitespace separator takes one UTF-16 unit, including repeated spaces.
    for word in text.split(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}') {
        let start = offset;
        offset += word.encode_utf16().count() + 1;
        let token = word.trim_end_matches([',', ';', '.']);
        let kind = if let [b'p' | b'P', level @ b'1'..=b'4'] = token.as_bytes() {
            priority = Some(level - b'0');
            Some("priority")
        } else if let Some(name) = token.strip_prefix('@') {
            if !name.is_ascii() || !(1..=60).contains(&name.len()) || name.contains('@') {
                return None;
            }
            if !labels.iter().any(|l| l.eq_ignore_ascii_case(name)) {
                labels.push(name);
            }
            Some("label")
        } else if COMPLEX.is_match(token) {
            return None;
        } else {
            None
        };
        let rest = if let Some(kind) = kind {
            // Both supported token kinds are ASCII, so their byte and UTF-16 lengths agree.
            matches.push(json!({"type":kind,"start":start,"end":start+token.len(),"text":token}));
            &word[token.len()..]
        } else {
            word
        };
        if !rest.is_empty() {
            if !title.is_empty() && !rest.starts_with([',', ';', '.']) {
                title.push(' ');
            }
            title.push_str(rest);
        }
    }
    Some(Preview {
        title,
        labels,
        priority,
        matches,
    })
}

async fn quick_add(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    // No supported result depends on today. Keep Intl zone validation, dismissed
    // matches and ArkType errors in Bun.
    let text = param(&params, "text").unwrap_or_default();
    if text.is_empty()
        || text.contains('\0')
        || text.encode_utf16().count() > 500
        || param(&params, "ignore").is_some()
        || param(&params, "timeZone").is_some_and(|zone| zone != "UTC")
    {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let Some(result) = preview(text) else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let known = sqlx::query_scalar::<_, Vec<String>>(
        "SELECT ARRAY(SELECT name FROM task_labels
                       WHERE $2 AND user_id = $1 AND deleted_at IS NULL
                       ORDER BY item_order, name)
          WHERE EXISTS (SELECT 1 FROM task_projects
                         WHERE user_id = $1 AND is_inbox AND deleted_at IS NULL)",
    )
    .bind(&user.id)
    .bind(!result.labels.is_empty())
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(ApiError::mobile)?;
    let Some(known) = known else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    Ok(render(result, &known).map_or_else(
        || StatusCode::NO_CONTENT.into_response(),
        |body| Json(body).into_response(),
    ))
}

fn render<'a>(mut result: Preview<'a>, known: &'a [String]) -> Option<Value> {
    // Leave Unicode case mapping to JavaScript on both sides of a label match.
    if known.iter().any(|name| !name.is_ascii()) {
        return None;
    }
    for label in &mut result.labels {
        if let Some(name) = known.iter().find(|name| name.eq_ignore_ascii_case(label)) {
            *label = name;
        }
    }
    Some(json!({
        "title":result.title, "priority":result.priority, "labels":result.labels,
        "projectId":null, "due":null, "matches":result.matches
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_offsets_and_label_casing_match_the_mobile_contract() {
        let result = preview("🥛  @milk, P4 @MILK p1").unwrap();
        assert_eq!(
            render(result, &["Milk".into()]).unwrap(),
            json!({
                "title":"🥛,", "due":null, "projectId":null, "priority":1, "labels":["Milk"],
                "matches":[
                    {"type":"label","start":4,"end":9,"text":"@milk"},
                    {"type":"priority","start":11,"end":13,"text":"P4"},
                    {"type":"label","start":14,"end":19,"text":"@MILK"},
                    {"type":"priority","start":20,"end":22,"text":"p1"}
                ]
            })
        );
    }

    #[test]
    fn any_calendar_or_project_candidate_defers_the_entire_preview() {
        for text in [
            "p1 tomorrow",
            "on.thurs",
            "this,weekend",
            "next month",
            "at MIDDAY",
            "every!day",
            "after 2 days",
            "every day",
            "p2 #Office",
            "Call 9am",
            "constructor",
        ] {
            assert!(preview(text).is_none(), "{text}");
        }
    }
}
