//! App exercise records, including unlinked imports during history repair.
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::json;
use sqlx::{FromRow, PgPool};
use std::{cmp::Ordering, collections::HashMap};
use uuid::Uuid;

use crate::{
    ApiError, User,
    exercise_reads::kilograms,
    fitness::{LoggedSet, summarize},
    nutrition::js_trim,
    pagination::{invalid, is_timestamp, param},
    parse_uuid,
};

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/v1/fitness/records", get(records))
}

struct Position {
    last: Option<String>,
    name: String,
    id: Option<String>,
}

impl Position {
    fn encode(&self) -> String {
        URL_SAFE_NO_PAD.encode(json!(["records", self.last, self.name, self.id]).to_string())
    }

    fn decode(raw: &str) -> Option<Self> {
        let bytes = URL_SAFE_NO_PAD.decode(raw).ok()?;
        let (tag, last, name, id): (String, Option<String>, String, Option<String>) =
            serde_json::from_slice(&bytes).ok()?;
        let pos = Self { last, name, id };
        (tag == "records"
            && pos.last.as_deref().is_none_or(is_timestamp)
            && !pos.name.contains('\0')
            && pos.id.as_deref().is_none_or(|s| parse_uuid(s).is_some())
            && pos.encode() == raw)
            .then_some(pos)
    }

    // On tied timestamps, only use byte ordering where it agrees with
    // localeCompare("en"). Check the cursor as well as adjacent sorted rows.
    fn needs_locale(&self, other: &Self) -> bool {
        let simple = |s: &str| s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b' ');
        self.last == other.last
            && self.name != other.name
            && (!simple(&self.name)
                || !simple(&other.name)
                || self.name.eq_ignore_ascii_case(&other.name))
    }

    fn compare(&self, other: &Self) -> Ordering {
        let folded = |b: u8| b.to_ascii_lowercase();
        other
            .last
            .cmp(&self.last)
            .then_with(|| {
                self.name
                    .bytes()
                    .map(folded)
                    .cmp(other.name.bytes().map(folded))
            })
            .then_with(|| self.name.cmp(&other.name))
            .then_with(|| self.id.cmp(&other.id))
    }
}

#[derive(FromRow)]
struct LinkedSet {
    exercise_id: Option<Uuid>,
    #[sqlx(flatten)]
    set: LoggedSet,
}

async fn records(
    native: Option<Extension<crate::exercise_reads::NativeFitness>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let mut issues = Vec::new();
    let raw = param(&params, "limit").unwrap_or("20");
    let limit = raw.parse::<usize>().ok().filter(|n| {
        raw.len() <= 3 && raw.bytes().all(|b| b.is_ascii_digit()) && (1..=100).contains(n)
    });
    if limit.is_none() {
        issues.push(json!({"path":"limit","message":"limit must be from 1 to 100"}));
    }
    let cursor = param(&params, "cursor");
    let after = cursor.and_then(Position::decode);
    if cursor.is_some() && after.is_none() {
        issues
            .push(json!({"path":"cursor","message":"cursor must be a nextCursor from this list"}));
    }
    let text = js_trim(param(&params, "q").unwrap_or_default());
    if text.encode_utf16().count() > 120 || text.contains('\0') {
        issues.push(json!({"path":"q","message":"q must be at most 120 characters"}));
    }
    let Some(limit) = limit.filter(|_| issues.is_empty()) else {
        return Ok(invalid(issues));
    };

    if crate::exercise_reads::defer_link(&pool, &user.id, native.as_ref()).await? {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }

    // Group by linked ID, even after a rename or archival. A link can disappear
    // between the preflight above and this statement, so keep the left join.
    let rows = sqlx::query_as::<_, LinkedSet>(
        r#"SELECT e.id AS exercise_id, coalesce(e.name, s.exercise_name) AS exercise_name,
                  a.id AS activity_id, a.title,
                  to_char(coalesce(a.start_time, a.created_at), 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS performed_at,
                  s.set_type IS NOT DISTINCT FROM 'warmup' AS warmup,
                  s.weight_kg::float8 AS weight_kg, s.reps
             FROM activity_sets s
             JOIN activities a ON a.id = s.activity_id
             LEFT JOIN exercises e ON e.id = s.exercise_id AND (e.user_id IS NULL OR e.user_id = $1)
            WHERE a.user_id = $1 AND a.sport = 'strength'
              AND a.status = 'active' AND a.deleted_at IS NULL
            ORDER BY a.start_time, a.id, s.order_index"#,
    )
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(ApiError::mobile)?;

    let direct = native.is_some();
    // First reserve linked groups. Unlinked sets join an exact display-name
    // match or get a separate record with a null id, never a foreign id.
    let mut groups = HashMap::<(Option<Uuid>, String), Vec<LoggedSet>>::new();
    let mut names = HashMap::new();
    let mut imported = Vec::new();
    for row in rows {
        let Some(id) = row.exercise_id else {
            if !direct {
                return Ok(StatusCode::NO_CONTENT.into_response());
            }
            imported.push(row.set);
            continue;
        };
        let name = row.set.exercise_name.clone();
        let group = groups.entry((Some(id), name.clone())).or_default();
        if group.is_empty() {
            names.insert(name, id);
        }
        group.push(row.set);
    }
    for set in imported {
        if !set.exercise_name.is_empty() {
            groups
                .entry((
                    names.get(&set.exercise_name).copied(),
                    set.exercise_name.clone(),
                ))
                .or_default()
                .push(set);
        }
    }
    // English standard collation uses ICU root ordering. A stable UTF-16
    // tiebreaker also keeps canonically equivalent names on separate pages.
    #[cfg(feature = "native-auth")]
    let collator = if direct {
        Some(
            icu_collator::Collator::try_new(Default::default(), Default::default())
                .map_err(|_| ApiError::Mobile)?,
        )
    } else {
        None
    };
    let compare = |a: &Position, b: &Position| {
        #[cfg(feature = "native-auth")]
        if let Some(c) = &collator {
            return b
                .last
                .cmp(&a.last)
                .then_with(|| c.compare(&a.name, &b.name))
                .then_with(|| a.name.encode_utf16().cmp(b.name.encode_utf16()))
                .then_with(|| a.id.cmp(&b.id));
        }
        a.compare(b)
    };
    let needle = text.to_lowercase();
    let mut matching = Vec::new();
    for ((id, name), sets) in &groups {
        if !name.to_lowercase().contains(&needle) {
            continue;
        }
        let summary = summarize(sets);
        let pos = Position {
            last: summary.sessions.last().map(|s| s.performed_at.to_owned()),
            name: name.clone(),
            id: id.map(|id| id.to_string()),
        };
        if let Some(cursor) = &after {
            if !direct && cursor.needs_locale(&pos) {
                return Ok(StatusCode::NO_CONTENT.into_response());
            }
            if !compare(cursor, &pos).is_lt() {
                continue;
            }
        }
        matching.push((pos, summary));
    }
    matching.sort_by(|a, b| compare(&a.0, &b.0));
    if !direct
        && matching
            .windows(2)
            .any(|pair| pair[0].0.needs_locale(&pair[1].0))
    {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }

    let next = (matching.len() > limit).then(|| matching[limit - 1].0.encode());
    let items: Vec<_> = matching
        .into_iter()
        .take(limit)
        .map(|(pos, summary)| {
            let sessions = &summary.sessions;
            let recent: Vec<_> = sessions[sessions.len().saturating_sub(12)..]
                .iter()
                .map(|s| json!({"performedAt":s.performed_at,"volumeKg":kilograms(s.volume_kg)}))
                .collect();
            json!({
                "exerciseId": pos.id, "name": pos.name, "lastPerformedAt": pos.last,
                "estimatedOneRepMaxKg": summary.estimated.map(|r| kilograms(r.value_kg)),
                "heaviestWeightKg": summary.heaviest.map(|r| kilograms(r.value_kg)),
                "bestSetVolumeKg": summary.best_volume.map(|r| kilograms(r.value_kg)),
                "recentVolumes": recent,
            })
        })
        .collect();
    Ok(Json(json!({"items":items,"nextCursor":next})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn position(last: Option<&str>, name: &str, id: Option<&str>) -> Position {
        Position {
            last: last.map(str::to_owned),
            name: name.to_owned(),
            id: id.map(str::to_owned),
        }
    }

    #[test]
    fn records_cursor_preserves_optional_fields_and_exact_id_case() {
        let id = "AA123456-1234-4234-8234-123456789ABC";
        for pos in [
            position(None, "Élévation", None),
            position(Some("2026-12-04T12:34:56.987Z"), "Press", Some(id)),
        ] {
            let raw = pos.encode();
            assert_eq!(Position::decode(&raw).unwrap().encode(), raw);
            assert!(Position::decode(&(raw + "=")).is_none());
        }
        for pos in [
            position(Some("bad"), "Press", None),
            position(None, "Press", Some("bad")),
            position(None, "Press\0", None),
        ] {
            assert!(Position::decode(&pos.encode()).is_none());
        }
    }

    #[test]
    fn records_order_checks_locale_only_for_date_ties() {
        let date = Some("2026-12-04T12:34:56.987Z");
        let curl = position(date, "curl", None);
        let press = position(date, "Press", None);
        assert!(curl.compare(&press).is_lt());
        assert!(!curl.needs_locale(&press));
        assert!(curl.needs_locale(&position(date, "Curl", None)));
        assert!(curl.needs_locale(&position(date, "Élévation", None)));
        assert!(!curl.needs_locale(&position(None, "Élévation", None)));
        assert!(curl.compare(&position(None, "A", None)).is_lt());
        assert!(curl.compare(&position(date, "curl", Some("a"))).is_lt());
    }
}
