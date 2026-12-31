//! Saved filters only inspect the signed-in owner's live tasks. The private
//! adapter can still decline a request for compatibility with older clients.
mod direct;
mod turns;
use std::collections::{HashMap, HashSet};

use axum::{
    Extension,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{Days, NaiveDate};
use memchr::memmem::Finder;
use serde::Serialize;
use serde_json::{Value, value::RawValue};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    ApiError, User,
    database::PREPARE,
    js_trim, mobile_day,
    mobile_tasks::{CHILD_COUNTS, COMMENT_COUNT, Match, TASK_COLUMNS},
    not_found,
    pagination::param,
    parse_uuid,
};

pub(crate) async fn web<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(id): Path<String>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let Some(id) = parse_uuid(&id) else {
        return Err(ApiError::not_found("Filter not found"));
    };
    let Some(today) = param(&params, "today").and_then(calendar_date) else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    view::<DIRECT>(pool, user.id, id, today, None).await
}

pub(crate) async fn mobile<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(id): Path<String>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let Some(id) = parse_uuid(&id) else {
        return Ok(not_found("Filter not found."));
    };
    let (today, zone) =
        match mobile_day::<DIRECT>(&pool, &user.id, param(&params, "timeZone")).await {
            Ok(day) => day,
            Err(response) => return Ok(response),
        };
    view::<DIRECT>(pool, user.id, id, today, Some(zone)).await
}

#[derive(FromRow)]
struct Item {
    #[sqlx(flatten)]
    task: Match,
    position: i64,
}

/// The names that a query can look for, prepared once for all of its terms.
#[derive(Default)]
struct Names {
    projects: Vec<(Uuid, String)>,
    nested: HashMap<Uuid, Vec<Uuid>>,
    sections: Vec<(Uuid, String)>,
}

impl Names {
    fn new(projects: Vec<(Uuid, String, Option<Uuid>)>, sections: Vec<(Uuid, String)>) -> Self {
        let mut nested: HashMap<_, Vec<_>> = HashMap::new();
        for (id, _, parent) in &projects {
            if let Some(parent) = parent {
                nested.entry(*parent).or_default().push(*id);
            }
        }
        let projects = projects
            .into_iter()
            .map(|(id, name, _)| (id, normal(&name)));
        let sections = sections.into_iter().map(|(id, name)| (id, normal(&name)));
        Self {
            projects: projects.collect(),
            nested,
            sections: sections.collect(),
        }
    }
    /// The projects with a name like `pattern`, with those nested in them if
    /// they count too.
    fn under(&self, pattern: &str, nested: bool) -> HashSet<Uuid> {
        let pattern = Wildcard::new(pattern);
        let named = self.projects.iter().filter(|(_, name)| pattern.fits(name));
        let mut ids: HashSet<_> = named.map(|(id, _)| *id).collect();
        let mut next: Vec<_> = ids.iter().copied().filter(|_| nested).collect();
        while let Some(id) = next.pop() {
            for child in self.nested.get(&id).into_iter().flatten() {
                if ids.insert(*child) {
                    next.push(*child);
                }
            }
        }
        ids
    }
}

// Each task is held once, however many groups it is in. The fields are in the
// order that serde_json gives a map's keys.
#[derive(Serialize)]
struct Group<'a> {
    tasks: Vec<&'a RawValue>,
    title: &'a str,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Page<'a> {
    #[serde(rename_all = "camelCase")]
    App {
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        account_limit: bool,
        filter: &'a Value,
        groups: &'a [Group<'a>],
        query_error: Option<&'a str>,
        time_zone: &'a str,
        today: NaiveDate,
    },
    #[serde(rename_all = "camelCase")]
    Web {
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        account_limit: bool,
        error: Option<&'a str>,
        filter: &'a Value,
        groups: &'a [Group<'a>],
    },
}

/// What every answer about a filter has.
struct Head {
    filter: Value,
    zone: Option<String>,
    today: NaiveDate,
}

impl Head {
    fn write(&self, groups: &[Group], error: Option<&str>, account_limit: bool) -> Vec<u8> {
        let page = if let Some(time_zone) = &self.zone {
            Page::App {
                account_limit,
                filter: &self.filter,
                groups,
                query_error: error,
                time_zone,
                today: self.today,
            }
        } else {
            Page::Web {
                account_limit,
                error,
                filter: &self.filter,
                groups,
            }
        };
        serde_json::to_vec(&page).expect("a page has only text keys")
    }
    /// The query itself can't be shown, and changing it can help.
    fn refuse(&self, message: &str) -> Vec<u8> {
        self.write(&[], Some(message), false)
    }
    /// No filter of this account can be shown, whatever its query.
    fn full(&self, message: &str) -> Vec<u8> {
        self.write(&[], Some(message), true)
    }
}

/// The open tasks a filter looks through, the text in their descriptions, the
/// projects or sections it looks for by name, and the size of its groups
/// together, all well above what people keep.
const OPEN_TASKS: i64 = 5000;
const NAMES: usize = 5000;
const TEXT: i64 = 8 << 20;
const PAGE: usize = 8 << 20;

const OPEN: &str = "tasks t JOIN task_projects p ON p.id=t.project_id AND p.user_id=$1";
const LIVE: &str = "t.user_id=$1 AND t.deleted_at IS NULL AND NOT t.checked
            AND p.deleted_at IS NULL AND p.archived_at IS NULL
            AND (t.section_id IS NULL OR EXISTS (
                SELECT 1 FROM task_sections s WHERE s.id=t.section_id AND s.user_id=$1))";

fn failed(mobile: bool) -> ApiError {
    if mobile {
        ApiError::Mobile
    } else {
        ApiError::Web(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list filter tasks",
        )
    }
}

async fn view<const DIRECT: bool>(
    pool: PgPool,
    owner: String,
    id: Uuid,
    today: NaiveDate,
    zone: Option<String>,
) -> Result<Response, ApiError> {
    let mobile = zone.is_some();
    let Some(turn) = turns::take(&owner).await else {
        return Ok(turns::busy(mobile));
    };
    // A query goes on in the database after its client has gone. In a task of
    // its own the view keeps its turn until it is really over.
    let work = async move { load::<DIRECT>(&pool, &owner, id, today, zone, turn).await };
    tokio::spawn(work)
        .await
        .unwrap_or_else(|_| Err(failed(mobile)))
}

/// Runs what can take longer than a request may hold up others.
async fn aside<T: Send + 'static>(
    mobile: bool,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| failed(mobile))
}

async fn load<const DIRECT: bool>(
    pool: &PgPool,
    owner: &str,
    id: Uuid,
    today: NaiveDate,
    zone: Option<String>,
    turn: turns::Turn,
) -> Result<Response, ApiError> {
    let mobile = zone.is_some();
    let error = |e| {
        if mobile {
            ApiError::mobile(e)
        } else {
            ApiError::database(e, "Failed to list filter tasks")
        }
    };
    let filter = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object('id',id,'name',name,'query',query,'color',color,
            'isFavorite',is_favorite,'version',version,
            CASE WHEN $3 THEN 'order' ELSE 'itemOrder' END, item_order)
           FROM task_filters WHERE id=$2 AND user_id=$1 AND deleted_at IS NULL",
    )
    .bind(owner)
    .bind(id)
    .bind(mobile)
    .persistent(*PREPARE)
    .fetch_optional(pool)
    .await
    .map_err(error)?;
    let Some(filter) = filter else {
        return if mobile {
            Ok(not_found("Filter not found."))
        } else {
            Err(ApiError::not_found("Filter not found"))
        };
    };
    let query = filter["query"].as_str().unwrap_or_default().to_owned();
    let head = Head {
        filter,
        zone,
        today,
    };
    let mut projects = Vec::new();
    let mut sections = Vec::new();
    if query.contains('#') {
        projects = sqlx::query_as(
            "SELECT id,name,parent_project_id FROM task_projects
             WHERE user_id=$1 AND deleted_at IS NULL AND archived_at IS NULL LIMIT $2",
        )
        .bind(owner)
        .bind(NAMES as i64 + 1)
        .persistent(*PREPARE)
        .fetch_all(pool)
        .await
        .map_err(error)?;
    }
    if query.contains('/') {
        sections = sqlx::query_as(
            "SELECT id,name FROM task_sections WHERE user_id=$1 AND deleted_at IS NULL LIMIT $2",
        )
        .bind(owner)
        .bind(NAMES as i64 + 1)
        .persistent(*PREPARE)
        .fetch_all(pool)
        .await
        .map_err(error)?;
    }
    if projects.len().max(sections.len()) > NAMES {
        return Ok(turn.reply(head.refuse(
            "It looks for a project or section by name, which works with up to 5,000 of them.",
        )));
    }
    let compiled = aside(mobile, move || {
        let names = Names::new(projects, sections);
        if DIRECT {
            return direct::compile(&query, today, &names).map(Some);
        }
        Ok(compile(&query, today, &names)
            .map(|groups| groups.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()))
    });
    let groups: direct::Groups = match compiled.await? {
        Ok(Some(groups)) => groups,
        Ok(None) => return Ok(StatusCode::NO_CONTENT.into_response()),
        Err(message) => return Ok(turn.reply(head.refuse(&message))),
    };
    let size = format!(
        "SELECT count(*), coalesce(sum(size), 0)::bigint FROM (
            SELECT octet_length(t.description) AS size FROM {OPEN} WHERE {LIVE} LIMIT $2) open"
    );
    let (open, text) = sqlx::query_as::<_, (i64, i64)>(&size)
        .bind(owner)
        .bind(OPEN_TASKS + 1)
        .persistent(*PREPARE)
        .fetch_one(pool)
        .await
        .map_err(error)?;
    if open > OPEN_TASKS {
        return Ok(turn.reply(head.full(
            "Filters can't be shown while you have more than 5,000 open tasks. Complete or delete some first.",
        )));
    }
    if text > TEXT {
        return Ok(turn.reply(head.full(
            "Filters can't be shown while your open tasks have more than 8 MB of descriptions. Shorten or complete some first.",
        )));
    }
    // JS sorts stably but Bun reads tasks without an initial ORDER BY. When
    // two matching tasks tie even at millisecond precision, defer that view.
    let sql = format!(
        "SELECT {TASK_COLUMNS}, p.name AS project_name, p.is_inbox, {COMMENT_COUNT} AS comment_count,
            dense_rank() OVER (ORDER BY t.priority DESC, t.due_date NULLS LAST,
                CASE WHEN t.due_date IS NOT NULL THEN left(t.due_time::text,5) END NULLS LAST,
                t.child_order, date_trunc('milliseconds',t.created_at)) AS position
           FROM {OPEN}
           {CHILD_COUNTS}
          WHERE {LIVE}
          ORDER BY position,t.id LIMIT $2"
    );
    let items = sqlx::query_as::<_, Item>(&sql)
        .bind(owner)
        .bind(OPEN_TASKS)
        .persistent(*PREPARE)
        .fetch_all(pool)
        .await
        .map_err(error)?;
    let body = aside(mobile, move || show::<DIRECT>(&head, &groups, items)).await?;
    Ok(match body {
        Some(body) => turn.reply(body),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

/// The answer with the tasks of each group.
fn show<const DIRECT: bool>(
    head: &Head,
    groups: &direct::Groups,
    items: Vec<Item>,
) -> Option<Vec<u8>> {
    let mut lists = vec![Vec::new(); groups.len()];
    let mut last = vec![None; groups.len()];
    let mut tasks = Vec::new();
    let mut total = 0;
    for item in items {
        let task = Candidate::from(item.task);
        let mut times = 0;
        for (index, (_, matches)) in groups.iter().enumerate() {
            if matches(&task) {
                if !DIRECT && last[index].replace(item.position) == Some(item.position) {
                    return None;
                }
                lists[index].push(tasks.len());
                times += 1;
            }
        }
        if times > 0 {
            let data = if head.zone.is_some() {
                task.task.mobile_item()
            } else {
                task.task.web_result()["task"].take()
            };
            let data = serde_json::value::to_raw_value(&data).expect("a task has only text keys");
            // Counted as it is sent, with the comma after it.
            total += (data.get().len() + 1) * times;
            if total > PAGE {
                let message = "It matches too many tasks to show together. Make it narrower.";
                return Some(head.refuse(message));
            }
            tasks.push(data);
        }
    }
    let groups: Vec<_> = groups
        .iter()
        .zip(lists)
        .map(|((title, _), list)| Group {
            tasks: list.into_iter().map(|i| &*tasks[i]).collect(),
            title,
        })
        .collect();
    Some(head.write(&groups, None, false))
}

/// A task with the names that terms look for, prepared once for all of them.
struct Candidate {
    task: Match,
    title: String,
    names: Vec<String>,
}

impl From<Match> for Candidate {
    fn from(task: Match) -> Self {
        Self {
            title: normal(&task.content),
            names: task.labels.iter().map(|label| normal(label)).collect(),
            task,
        }
    }
}

impl std::ops::Deref for Candidate {
    type Target = Match;
    fn deref(&self) -> &Match {
        &self.task
    }
}

type Predicate = Box<dyn Fn(&Candidate) -> bool + Send + Sync>;

pub(crate) fn validate(query: &str) -> Result<(), String> {
    direct::compile(
        query,
        NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        &Names::default(),
    )
    .map(|_| ())
}

fn compile<'a>(
    query: &'a str,
    today: NaiveDate,
    names: &Names,
) -> Option<Vec<(&'a str, Predicate)>> {
    // Keep compilation and result expansion bounded. Escapes, malformed
    // expressions and localized dates use the reference parser.
    if query.len() > 2048 || query.contains(['\\', '\n', '\r']) || query.matches(',').count() >= 16
    {
        return None;
    }
    query
        .split(',')
        .map(|raw| {
            let title = js_trim(raw);
            Some((title, expression(title, today, names, 0)?))
        })
        .collect()
}

// Split on the lowest-precedence top-level operator. Parentheses and unary
// negation are processed only after OR and AND, matching filter-query.ts.
fn expression(raw: &str, today: NaiveDate, names: &Names, depth: u8) -> Option<Predicate> {
    let text = js_trim(raw);
    if depth > 32 || text.is_empty() {
        return None;
    }
    let mut level = 0u16;
    let mut and = None;
    let mut or = None;
    for (i, c) in text.char_indices() {
        match c {
            '(' => level += 1,
            ')' => level = level.checked_sub(1)?,
            '|' if level == 0 => or = Some(i),
            '&' if level == 0 => and = Some(i),
            _ => {}
        }
    }
    if level != 0 {
        return None;
    }
    let nested = |part: &str| expression(part, today, names, depth + 1);
    if let Some(i) = or.or(and) {
        let left = nested(&text[..i])?;
        let right = nested(&text[i + 1..])?;
        return Some(if or.is_some() {
            Box::new(move |t| left(t) || right(t))
        } else {
            Box::new(move |t| left(t) && right(t))
        });
    }
    if let Some(rest) = text.strip_prefix('!') {
        let inner = nested(rest)?;
        return Some(Box::new(move |t| !inner(t)));
    }
    if let Some(body) = text.strip_prefix('(') {
        return nested(body.strip_suffix(')')?);
    }
    if text.contains(['(', ')']) {
        return None;
    }
    term::<false>(text, today, names)
}

fn normal(s: &str) -> String {
    s.split(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

#[cfg(test)]
fn wildcard(pattern: &str, name: &str) -> bool {
    Wildcard::new(pattern).fits(&normal(name))
}

/// A pattern where `*` stands for anything, prepared for many names. Each piece
/// between two stars is looked for after the one before it.
struct Wildcard {
    head: String,
    pieces: Vec<Finder<'static>>,
    tail: Option<String>,
}

impl Wildcard {
    fn new(pattern: &str) -> Self {
        let mut parts = pattern.split('*');
        let head = parts.next().unwrap_or_default().to_owned();
        let mut parts: Vec<_> = parts.collect();
        let tail = parts.pop().map(str::to_owned);
        let pieces = parts.into_iter().filter(|piece| !piece.is_empty());
        Self {
            head,
            pieces: pieces
                .map(|piece| Finder::new(piece).into_owned())
                .collect(),
            tail,
        }
    }
    /// `name` is already `normal`.
    fn fits(&self, name: &str) -> bool {
        let Some(tail) = &self.tail else {
            return name == self.head;
        };
        let Some(mut rest) = name.as_bytes().strip_prefix(self.head.as_bytes()) else {
            return false;
        };
        for piece in &self.pieces {
            let Some(at) = piece.find(rest) else {
                return false;
            };
            rest = &rest[at + piece.needle().len()..];
        }
        rest.ends_with(tail.as_bytes())
    }
}

fn term<const DIRECT: bool>(raw: &str, today: NaiveDate, names: &Names) -> Option<Predicate> {
    let lower = normal(raw);
    if let Some(pattern) = lower.strip_prefix('#') {
        let children = pattern.starts_with('#');
        let pattern = js_trim(pattern.strip_prefix('#').unwrap_or(pattern));
        let ids = names.under(pattern, children);
        return Some(Box::new(move |t| ids.contains(&t.project_id)));
    }
    if let Some(pattern) = lower.strip_prefix('/') {
        let pattern = Wildcard::new(js_trim(pattern));
        let ids: HashSet<_> = names
            .sections
            .iter()
            .filter(|(_, name)| pattern.fits(name))
            .map(|(id, _)| *id)
            .collect();
        return Some(Box::new(move |t| {
            t.section_id.is_some_and(|id| ids.contains(&id))
        }));
    }
    if let Some(pattern) = lower.strip_prefix('@') {
        let pattern = Wildcard::new(js_trim(pattern));
        return Some(Box::new(move |t| {
            t.names.iter().any(|name| pattern.fits(name))
        }));
    }
    if let Some(search) = lower.strip_prefix("search:") {
        let words = js_trim(search);
        if words.is_empty() {
            return None;
        }
        let words = Finder::new(words).into_owned();
        return Some(Box::new(move |t| words.find(t.title.as_bytes()).is_some()));
    }
    Some(match lower.as_str() {
        "p1" | "priority 1" => Box::new(|t| t.priority == 4),
        "p2" | "priority 2" => Box::new(|t| t.priority == 3),
        "p3" | "priority 3" => Box::new(|t| t.priority == 2),
        "p4" | "priority 4" | "no priority" => Box::new(|t| t.priority == 1),
        "all" | "view all" | "no assignee" => Box::new(|_| true),
        "assigned" | "shared" => Box::new(|_| false),
        "no labels" | "no label" => Box::new(|t| t.labels.is_empty()),
        "overdue" | "od" => Box::new(move |t| t.due_date.is_some_and(|d| d < today)),
        "no date" | "no due date" => Box::new(|t| t.due_date.is_none()),
        "no time" => Box::new(|t| t.due_date.is_some() && t.due_time.is_none()),
        "recurring" => Box::new(|t| t.due_date.is_some() && t.due_is_recurring),
        "no deadline" => Box::new(|t| t.deadline_date.is_none()),
        "subtask" | "subtasks" => Box::new(|t| t.parent_task_id.is_some()),
        _ => return date_term::<DIRECT>(raw, today),
    })
}

fn calendar_date(raw: &str) -> Option<NaiveDate> {
    let day = raw.parse::<NaiveDate>().ok()?;
    (raw.len() == 10 && raw >= "0100-01-01" && day.to_string() == raw).then_some(day)
}

fn date_term<const DIRECT: bool>(raw: &str, today: NaiveDate) -> Option<Predicate> {
    let (field, relation, value) = if let Some((key, value)) = raw.split_once(':') {
        let key = key.to_ascii_lowercase();
        let (field, relation) = key.split_once(' ').unwrap_or((&key, "on"));
        if !matches!(relation, "on" | "after" | "before") || relation == "on" && key.contains(' ') {
            return None;
        }
        let field: fn(&Match) -> Option<NaiveDate> = match field {
            "due" | "date" => |t| t.due_date,
            "deadline" => |t| t.deadline_date,
            "created" => |t| calendar_date(&t.created_at[..10]),
            _ => return None,
        };
        (
            field,
            relation.to_owned(),
            js_trim(value).to_ascii_lowercase(),
        )
    } else {
        (
            (|t: &Match| t.due_date) as fn(&Match) -> Option<NaiveDate>,
            "on".to_owned(),
            normal(raw),
        )
    };
    if relation == "on" {
        let range = value.strip_prefix("next ").unwrap_or(&value);
        if let Some(days) = range
            .strip_suffix(" days")
            .or_else(|| range.strip_suffix(" day"))
        {
            if !days.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let stop = today.checked_add_days(Days::new(days.parse().ok()?))?;
            if stop.to_string().len() != 10 {
                return None;
            }
            return Some(Box::new(move |t| {
                field(t).is_some_and(|d| d >= today && d < stop)
            }));
        }
    }
    let word = normal(&value);
    if DIRECT && matches!(word.as_str(), "no date" | "no due date") {
        return Some(Box::new(move |t| relation == "on" && field(t).is_none()));
    }
    let day = match word.as_str() {
        "today" => today,
        "tomorrow" | "tom" => today.succ_opt()?,
        "yesterday" => today.pred_opt()?,
        _ if DIRECT => {
            direct::date(&word, NaiveDate::from_ymd_opt(2026, 1, 1)?)?;
            let Some(d) = direct::date(&word, today) else {
                return Some(Box::new(|_| false));
            };
            d
        }
        _ => calendar_date(&value)?,
    };
    if day.to_string().len() != 10 {
        return None;
    }
    Some(Box::new(move |t| {
        field(t).is_some_and(|d| match relation.as_str() {
            "before" => d < day,
            "after" => d > day,
            _ => d == day,
        })
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcards_are_anchored_and_do_not_overlap() {
        assert!(wildcard("r*k*ll", "  ROCK   and Roll"));
        assert!(!wildcard("rock*k", "Rock"));
        assert!(!wildcard("a*b", "aba"));
        assert!(wildcard("**", ""));
    }
    #[test]
    fn uncertain_queries_defer_as_a_whole() {
        let names = Names::default();
        let day = calendar_date("2026-01-01").unwrap();
        for query in [
            "all,",
            "today |",
            "p1 & (p2",
            "p1(p2)",
            "workspace: Acme",
            "due: someday",
            "p1,unknown",
            "#A \\& B",
        ] {
            assert!(compile(query, day, &names).is_none(), "{query}");
        }
        assert!(
            compile(
                "p1 | !(@x & overdue), ##project, created before: 2026-01-31",
                day,
                &names
            )
            .is_some()
        );
    }
    #[test]
    fn deeply_nested_projects_are_found_in_little_time() {
        // A chain where each project is stored before the one it is in.
        let ids: Vec<_> = (0..2000).map(|_| Uuid::new_v4()).collect();
        let chain = (0..ids.len()).rev().map(|i| {
            let parent = i.checked_sub(1).map(|parent| ids[parent]);
            (ids[i], format!("Level {i}"), parent)
        });
        let names = Names::new(chain.collect(), Vec::new());
        assert_eq!(names.nested.len(), 1999);
        let started = std::time::Instant::now();
        let query = vec!["##level 0"; 100].join("|");
        let day = calendar_date("2026-01-01").unwrap();
        assert!(direct::compile(&query, day, &names).is_ok());
        assert!(started.elapsed().as_secs() < 5);
        assert_eq!(names.under("level 0", true).len(), 2000);
        assert_eq!(names.under("level 1998", true).len(), 2);
        assert_eq!(names.under("LEVEL 1998", false).len(), 0);
        assert_eq!(names.under("level 1998", false).len(), 1);
    }
}
