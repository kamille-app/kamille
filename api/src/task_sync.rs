//! Mobile task sync. Both transports share cursor and row projections.
//! The direct API also handles initial copies and linked provider threads.
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{FromRow, PgPool, Row};

use crate::{
    ApiError, User,
    database::PREPARE,
    mobile_tasks::{CHILD_COUNTS, Match, TASK_COLUMNS},
    pagination::{invalid, param},
    parse_uuid,
};

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/v1/tasks/sync", get(sync))
}

const DAY: i64 = 86_400_000;
const KINDS: [&str; 6] = ["project", "section", "label", "filter", "task", "comment"];

#[derive(Debug, PartialEq)]
struct Point {
    at: i64,
    snapshot: String,
}

struct Round {
    next: Point,
    kind: String,
    id: String,
}

struct Cursor {
    run: String,
    since: Option<Point>,
    round: Option<Round>,
}

fn tag(user: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(user.as_bytes()))[..12].to_owned()
}

// Check the range and the strictly increasing in-progress XIDs before
// casting untrusted text to pg_snapshot. xmin itself may still be running.
fn point(time: &Value, snapshot: &Value) -> Option<Point> {
    let at = time.as_i64()?;
    if at.unsigned_abs() >= 1 << 53 {
        return None;
    }
    let snapshot = snapshot.as_str()?;
    let xid = |part: &str| {
        part.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| part.parse::<i64>().ok())
            .flatten()
    };
    let mut fields = snapshot.splitn(3, ':');
    let min = xid(fields.next()?)?;
    let max = xid(fields.next()?)?;
    let running = fields.next()?;
    if min == 0 || min > max {
        return None;
    }
    if !running.is_empty() {
        let mut previous = min - 1;
        for part in running.split(',') {
            let current = xid(part)?;
            if current <= previous || current >= max {
                return None;
            }
            previous = current;
        }
    }
    Some(Point {
        at,
        snapshot: snapshot.to_owned(),
    })
}

impl Cursor {
    fn decode(user: &str, raw: &str) -> Option<Self> {
        let bytes = URL_SAFE_NO_PAD.decode(raw).ok()?;
        let parts: Vec<Value> = serde_json::from_slice(&bytes).ok()?;
        let [name, account, run, at, snapshot, rest @ ..] = parts.as_slice() else {
            return None;
        };
        if name != "tasks-sync" || account != &tag(user) {
            return None;
        }
        let since = if at.is_null() && snapshot.is_null() && !rest.is_empty() {
            None
        } else {
            Some(point(at, snapshot)?)
        };
        let round = match rest {
            [] => None,
            [next, snapshot, kind, id] if KINDS.contains(&kind.as_str()?) => {
                let id = id.as_str()?;
                parse_uuid(id)?;
                Some(Round {
                    next: point(next, snapshot)?,
                    kind: kind.as_str()?.to_owned(),
                    // The comparison is text COLLATE "C", including case.
                    id: id.to_owned(),
                })
            }
            _ => return None,
        };
        let run = run.as_str()?;
        if run.contains('\0') {
            return None;
        }
        Some(Self {
            run: run.to_owned(),
            since,
            round,
        })
    }

    fn encode(&self, user: &str) -> String {
        let mut parts = vec![
            json!("tasks-sync"),
            json!(tag(user)),
            json!(self.run),
            json!(self.since.as_ref().map(|p| p.at)),
            json!(self.since.as_ref().map(|p| &p.snapshot)),
        ];
        if let Some(round) = &self.round {
            parts.extend([
                json!(round.next.at),
                json!(round.next.snapshot),
                json!(round.kind),
                json!(round.id),
            ]);
        }
        URL_SAFE_NO_PAD.encode(Value::Array(parts).to_string())
    }

    fn advance(mut self, now: Point, more: bool, last: Option<&Change>) -> Self {
        if last.is_none()
            && self.round.is_none()
            && self.since.as_ref().is_some_and(|p| p.at > now.at - DAY)
        {
            return self;
        }
        // Even the last page of a round must advance to its FIRST snapshot.
        // The client then polls once more for concurrent changes behind it.
        let next = self.round.take().map_or(now, |round| round.next);
        if let Some(last) = last.filter(|_| more) {
            self.round = Some(Round {
                next,
                kind: last.kind.clone(),
                id: last.id.clone(),
            });
        } else {
            self.since = Some(next);
        }
        self
    }
}

struct Change {
    kind: String,
    id: String,
    item: Option<Value>,
}

fn present(
    user: &str,
    cursor: Cursor,
    now: Point,
    changes: Vec<Change>,
    more: bool,
    direct: bool,
) -> Option<Value> {
    let has_more = more || cursor.round.is_some();
    let next = cursor.advance(now, more, changes.last());
    let mut body = json!({
        "cursor": next.encode(user), "reset": false, "hasMore": has_more,
        "projects": [], "sections": [], "labels": [], "filters": [], "tasks": [], "comments": [],
        "deleted": {
            "projectIds": [], "sectionIds": [], "labelIds": [], "filterIds": [], "taskIds": [], "commentIds": []
        }
    });
    // The query deduplicates by (kind, key). A live project must never
    // suppress a deleted label with the same client-generated UUID.
    // Bun does not order live rows, so defer ambiguous lists.
    for change in &changes {
        if let Some(item) = &change.item {
            let list = body[format!("{}s", change.kind)].as_array_mut()?;
            if !direct && !list.is_empty() {
                return None;
            }
            list.push(item.clone());
        } else {
            body["deleted"][format!("{}Ids", change.kind)]
                .as_array_mut()?
                .push(json!(change.id));
        }
    }
    Some(body)
}

fn page_limit(params: &[(String, String)]) -> Option<usize> {
    let raw = param(params, "limit").unwrap_or("500");
    raw.parse::<usize>().ok().filter(|n| {
        raw.len() <= 3 && raw.bytes().all(|b| b.is_ascii_digit()) && (1..=500).contains(n)
    })
}

fn invalid_limit() -> Response {
    invalid(vec![
        json!({"path":"limit", "message":"limit must be from 1 to 500"}),
    ])
}

async fn sync(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let Some(limit) = page_limit(&params) else {
        return Ok(invalid_limit());
    };
    let Some(cursor) = param(&params, "cursor").and_then(|v| Cursor::decode(&user.id, v)) else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    Ok(
        match read(&pool, &user.id, cursor, limit)
            .await
            .map_err(ApiError::mobile)?
        {
            Some(body) => Json(body).into_response(),
            None => StatusCode::NO_CONTENT.into_response(),
        },
    )
}

async fn read(
    pool: &PgPool,
    user: &str,
    cursor: Cursor,
    limit: usize,
) -> Result<Option<Value>, sqlx::Error> {
    let (kind, id) = cursor
        .round
        .as_ref()
        .map_or(("", ""), |round| (&round.kind, &round.id));
    // One statement for account eligibility, log, cursor and current records.
    // Without task links or comments, the indirect thread marks expand to
    // nothing and direct comment marks are tombstones. No comment text grant.
    let Some(since) = &cursor.since else {
        return Ok(None);
    };
    let sql = projection(
        r#"
        WITH eligible AS MATERIALIZED (
            SELECT floor(extract(epoch FROM now()) * 1000)::bigint AS at_ms,
                   pg_current_snapshot()::text AS snapshot
             WHERE extract(epoch FROM pg_postmaster_start_time())::text = $6
               AND $7::bigint > floor(extract(epoch FROM now()) * 1000)::bigint - $8::bigint
               AND NOT EXISTS (SELECT FROM public.kamille_api_todoist WHERE user_id = $1)
               AND NOT EXISTS (SELECT FROM todoist_links WHERE user_id = $1 AND kind = 'task')
               AND NOT EXISTS (SELECT FROM todoist_comments WHERE user_id = $1)
        ), page AS MATERIALIZED (
            SELECT DISTINCT kind COLLATE "C" AS kind, key COLLATE "C" AS key
              FROM public.task_sync_log mark
             WHERE user_id = $1
               AND xid >= pg_snapshot_xmin($2::text::pg_snapshot)
               AND NOT pg_visible_in_snapshot(xid, $2::text::pg_snapshot)
               AND kind IN ('project','section','label','filter','task','comment')
               AND NOT EXISTS (
                    SELECT FROM tasks other
                     WHERE other.id = CASE mark.kind WHEN 'task' THEN mark.key::uuid END
                       AND other.user_id <> $1)
               AND (kind COLLATE "C", key COLLATE "C") > ($3::text, $4::text)
             ORDER BY 1, 2 LIMIT $5
        )
 "#,
        false,
    );
    let rows = sqlx::query(&sql)
        .bind(user)
        .bind(&since.snapshot)
        .bind(kind)
        .bind(id)
        .bind(limit as i64 + 1)
        .bind(&cursor.run)
        .bind(since.at)
        .bind(90 * DAY)
        .persistent(*PREPARE)
        .fetch_all(pool)
        .await?;
    let Some(first) = rows.first() else {
        return Ok(None);
    };
    let now = Point {
        at: first.try_get("at_ms")?,
        snapshot: first.try_get("snapshot")?,
    };
    assemble(user, cursor, now, &rows, limit, None)
}

fn projection(prefix: &str, direct: bool) -> String {
    let count = if direct {
        crate::mobile_tasks::COMMENT_COUNT
    } else {
        "0::bigint"
    };
    format!(
        r#"{prefix}
        SELECT e.at_ms, e.snapshot, r.kind, r.key,
               CASE
                 WHEN p.id IS NOT NULL THEN json_build_object(
                    'id', p.id, 'parentId', p.parent_project_id, 'name', p.name,
                    'description', p.description, 'color', p.color, 'viewStyle', p.view_style,
                    'order', p.child_order, 'isInbox', p.is_inbox, 'isFavorite', p.is_favorite,
                    'isCollapsed', p.is_collapsed, 'isArchived', p.archived_at IS NOT NULL,
                    'version', p.version, 'createdAt', to_char(p.created_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
                    'updatedAt', to_char(p.updated_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'))
                 WHEN s.id IS NOT NULL THEN json_build_object(
                    'id', s.id, 'projectId', s.project_id, 'name', s.name,
                    'description', s.description, 'order', s.section_order,
                    'isArchived', s.archived_at IS NOT NULL, 'version', s.version,
                    'createdAt', to_char(s.created_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
                    'updatedAt', to_char(s.updated_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'))
                 WHEN l.id IS NOT NULL THEN json_build_object(
                    'id', l.id, 'name', l.name, 'color', l.color, 'order', l.item_order,
                    'isFavorite', l.is_favorite, 'version', l.version)
                 WHEN f.id IS NOT NULL THEN json_build_object(
                    'id', f.id, 'name', f.name, 'query', f.query, 'color', f.color,
                    'order', f.item_order, 'isFavorite', f.is_favorite, 'version', f.version)
               END AS item,
               (p.parent_project_id IS NOT NULL AND NOT EXISTS (
                    SELECT FROM task_projects parent WHERE parent.user_id = $1 AND parent.id = p.parent_project_id))
               OR (s.id IS NOT NULL AND NOT EXISTS (
                    SELECT FROM task_projects project WHERE project.user_id = $1 AND project.id = s.project_id))
               OR (NOT {direct} AND r.kind = 'task' AND t.id IS NULL)
               OR (t.id IS NOT NULL AND t.deleted_at IS NULL AND (
                   tp.id IS NULL OR (t.section_id IS NOT NULL AND NOT EXISTS (
                       SELECT FROM task_sections ts WHERE ts.user_id = $1 AND ts.id = t.section_id))
                   OR (t.parent_task_id IS NOT NULL AND NOT EXISTS (
                       SELECT FROM tasks parent WHERE parent.user_id = $1 AND parent.id = t.parent_task_id))
               )) AS unsupported,
               t.id IS NOT NULL AND t.deleted_at IS NULL AS live_task,
               {TASK_COLUMNS}, tp.name AS project_name, tp.is_inbox, {count} AS comment_count
          FROM eligible e
          LEFT JOIN page r ON true
          LEFT JOIN task_projects p ON r.kind = 'project' AND p.user_id = $1 AND p.id = r.key::uuid AND p.deleted_at IS NULL
          LEFT JOIN task_sections s ON r.kind = 'section' AND s.user_id = $1 AND s.id = r.key::uuid AND s.deleted_at IS NULL
          LEFT JOIN task_labels l ON r.kind = 'label' AND l.user_id = $1 AND l.id = r.key::uuid AND l.deleted_at IS NULL
          LEFT JOIN task_filters f ON r.kind = 'filter' AND f.user_id = $1 AND f.id = r.key::uuid AND f.deleted_at IS NULL
          LEFT JOIN tasks t ON r.kind = 'task' AND t.user_id = $1 AND t.id = r.key::uuid
          LEFT JOIN task_projects tp ON tp.user_id = $1 AND tp.id = t.project_id
          {CHILD_COUNTS}
         ORDER BY r.kind COLLATE "C", r.key COLLATE "C"
    "#
    )
}

fn assemble(
    user: &str,
    cursor: Cursor,
    now: Point,
    rows: &[sqlx::postgres::PgRow],
    limit: usize,
    comments: Option<&Value>,
) -> Result<Option<Value>, sqlx::Error> {
    let mut changes = Vec::new();
    for (index, row) in rows.iter().take(limit).enumerate() {
        let Some(kind) = row.try_get::<Option<String>, _>("kind")? else {
            break; // Eligible account, empty page.
        };
        // A task mark may name a parent. Without an owned row we cannot
        // distinguish a hard delete from a malformed cross-account link.
        if row.try_get("unsupported")? {
            return Ok(None);
        }
        let item = if kind == "comment" {
            comments.and_then(|items| {
                items[index]["comment"]
                    .as_object()
                    .map(|_| items[index]["comment"].clone())
            })
        } else if row.try_get("live_task")? {
            Some(Match::from_row(row)?.mobile_item())
        } else {
            row.try_get("item")?
        };
        changes.push(Change {
            kind,
            id: row.try_get("key")?,
            item,
        });
    }
    Ok(present(
        user,
        cursor,
        now,
        changes,
        rows.len() > limit,
        comments.is_some(),
    ))
}

#[cfg(feature = "native-auth")]
pub(crate) async fn direct(
    pool: &PgPool,
    writer: &PgPool,
    user: &str,
    params: &[(String, String)],
) -> Result<(Response, bool), ApiError> {
    let Some(limit) = page_limit(params) else {
        return Ok((invalid_limit(), false));
    };
    let previous = param(params, "cursor").and_then(|raw| Cursor::decode(user, raw));
    let prior=previous.as_ref().map_or_else(||json!({}),|c|{
        let round=c.round.as_ref();
        let since=c.since.as_ref();
        json!({"run":c.run,"at":since.or_else(||round.map(|r|&r.next)).map(|p|p.at),
            "snapshot":since.map(|p|&p.snapshot),"kind":round.map(|r|&r.kind),"id":round.map(|r|&r.id)})
    });
    let mut page =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_task_sync_page($1,$2,$3,$4)")
            .bind(user)
            .bind(uuid::Uuid::new_v4())
            .bind(prior)
            .bind(limit as i32)
            .persistent(*PREPARE)
            .fetch_one(writer)
            .await
            .map_err(ApiError::mobile)?;
    let now = point(&page["at"], &page["snapshot"]).ok_or(ApiError::Mobile)?;
    let reset = page["reset"].as_bool().ok_or(ApiError::Mobile)?;
    let cursor = if reset {
        Cursor {
            run: page["run"].as_str().ok_or(ApiError::Mobile)?.to_owned(),
            since: None,
            round: None,
        }
    } else {
        previous.ok_or(ApiError::Mobile)?
    };
    let schedule = cursor.round.is_none();
    let refs = &mut page["refs"];
    for entry in refs.as_array_mut().ok_or(ApiError::Mobile)? {
        if entry["comment"].is_object() {
            let mut item = crate::public::display_comment(&entry["comment"], true);
            item["taskId"] = entry["comment"]["taskId"].clone();
            entry["comment"] = item;
        }
    }
    let sql = projection(
        "WITH eligible AS (SELECT 0::bigint AS at_ms,''::text AS snapshot),
        page AS (SELECT kind,key FROM jsonb_to_recordset($2::jsonb) AS x(kind text,key text))",
        true,
    );
    let rows = sqlx::query(&sql)
        .bind(user)
        .bind(&*refs)
        .persistent(*PREPARE)
        .fetch_all(pool)
        .await
        .map_err(ApiError::mobile)?;
    let mut body = assemble(user, cursor, now, &rows, limit, Some(refs))
        .map_err(ApiError::mobile)?
        .ok_or(ApiError::Mobile)?;
    body["reset"] = json!(reset);
    Ok((Json(body).into_response(), schedule))
}

#[cfg(test)]
mod tests {
    use super::*;

    // JSON.stringify + Buffer.toString("base64url") from the Bun contract.
    const POLL: &str = "WyJ0YXNrcy1zeW5jIiwiUkc5Ny1QUWdNRW9YIiwiMS4wMDAwMDAiLDcsIjM6MTA6Myw5Il0";
    const USER: &str = "poll-user";

    fn poll() -> Cursor {
        Cursor::decode(USER, POLL).unwrap()
    }

    fn now(at: i64) -> Point {
        Point {
            at,
            snapshot: "11:11:".to_owned(),
        }
    }

    #[test]
    fn snapshots_must_be_valid_before_the_database_cast() {
        assert_eq!(poll().encode(USER), POLL);
        assert!(Cursor::decode("someone else", POLL).is_none());
        for bad in [
            "",
            "0:1:",
            "1:0:",
            "1:1:1",
            "1:2:0",
            "2:3:1",
            "1:3:1,1",
            "1:3:2,1",
            "1:3:2,",
            "1:3:2:",
            "+1:2:",
            "1:9223372036854775808:",
        ] {
            assert!(point(&json!(1), &json!(bad)).is_none(), "{bad}");
        }
        assert!(point(&json!(1_i64 << 53), &json!("1:2:")).is_none());
        assert!(point(&json!(1), &json!("1:9223372036854775807:1")).is_some());
    }

    #[test]
    fn unchanged_polls_refresh_at_one_day_and_changes_advance_immediately() {
        let empty = |at| present(USER, poll(), now(at), vec![], false, false).unwrap();
        assert_eq!(empty(DAY + 6)["cursor"], POLL);
        let refreshed = empty(DAY + 7);
        let updated = Cursor::decode(USER, refreshed["cursor"].as_str().unwrap()).unwrap();
        assert_eq!(updated.since, Some(now(DAY + 7)));
        assert_eq!(refreshed["hasMore"], false);
        let change = Change {
            kind: "label".into(),
            id: "removed".into(),
            item: None,
        };
        let changed = present(USER, poll(), now(8), vec![change], false, false).unwrap();
        assert_eq!(changed["deleted"]["labelIds"], json!(["removed"]));
        assert_eq!(
            Cursor::decode(USER, changed["cursor"].as_str().unwrap())
                .unwrap()
                .since,
            Some(now(8))
        );
    }

    #[test]
    fn pages_keep_the_first_snapshot_even_if_the_tail_disappears() {
        let change = Change {
            kind: "task".into(),
            id: "96e0df30-e107-45f8-9356-13ee103abc88".into(),
            item: None,
        };
        let first = present(USER, poll(), now(10), vec![change], true, false).unwrap();
        assert_eq!(first["hasMore"], true);
        let cursor = Cursor::decode(USER, first["cursor"].as_str().unwrap()).unwrap();
        assert_eq!(cursor.since, poll().since);
        assert_eq!(cursor.round.as_ref().unwrap().next, now(10));
        let last = present(USER, cursor, now(20), vec![], false, false).unwrap();
        assert_eq!(last["hasMore"], true);
        let cursor = Cursor::decode(USER, last["cursor"].as_str().unwrap()).unwrap();
        assert_eq!(cursor.since, Some(now(10)));
        assert!(cursor.round.is_none());
    }
}
