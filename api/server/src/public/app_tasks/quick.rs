mod calendar;
pub(in crate::public) mod repeat;
use super::*;
use crate::{ApiError, database::PREPARE, mobile_day, pagination::invalid};
use chrono::NaiveDate;
use repeat::Repeat;
use serde_json::Value;
use std::collections::HashSet;

type Project = (String, String);
pub(super) async fn get(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
    Query(params): Query<QueryPairs>,
) -> Response {
    let Some(text) = param(&params, "text")
        .filter(|s| !s.is_empty() && !s.contains('\0') && s.encode_utf16().count() <= 500)
    else {
        return invalid(vec![
            json!({"path":"text","message":"text must be 1 to 500 characters"}),
        ]);
    };
    let mut ignored = HashSet::new();
    for (_, entry) in params.iter().filter(|(k, _)| k == "ignore") {
        let Some((kind, word)) = entry.split_once(':').filter(|(k, _)| {
            matches!(*k, "date" | "recurrence" | "priority" | "project" | "label")
        }) else {
            return invalid(vec![
                json!({"path":"ignore","message":"ignore must be the type and text of a match"}),
            ]);
        };
        ignored.insert(format!("{kind}:{}", word.to_lowercase()));
    }
    let (day, _) = match mobile_day(&pool, &user.id, param(&params, "timeZone")).await {
        Ok(d) => d,
        Err(e) => return e,
    };
    match resolve(&pool, &user, writer, text, day, &ignored).await {
        Ok(value) => Json(value).into_response(),
        Err(e) => e,
    }
}

/// Nothing is saved here, except an inbox for an account that has none.
fn unread(e: ApiError) -> Response {
    use crate::public::{Repeat, contract};
    match contract::busy(&e.into_response()) {
        Some(_) => Contract::App.busy(Repeat::Safe),
        None => Contract::App.error(StatusCode::INTERNAL_SERVER_ERROR),
    }
}

pub(in crate::public) async fn resolve(
    pool: &PgPool,
    user: &User,
    writer: Writer,
    text: &str,
    day: NaiveDate,
    ignored: &HashSet<String>,
) -> Result<Value, Response> {
    let projects = sqlx::query_as::<_, Project>(
        "SELECT id::text,name FROM task_projects WHERE user_id=$1 AND deleted_at IS NULL AND archived_at IS NULL ORDER BY is_inbox DESC,child_order,created_at,id",
    );
    let inbox = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT FROM task_projects WHERE user_id=$1 AND is_inbox AND deleted_at IS NULL)",
    );
    let failed = |e| unread(ApiError::mobile(e));
    let inbox = inbox.bind(&user.id).persistent(*PREPARE);
    if !inbox.fetch_one(pool).await.map_err(failed)? {
        task_reads::ensure_inbox(writer, user)
            .await
            .map_err(unread)?;
    }
    let projects = projects.bind(&user.id).persistent(*PREPARE);
    let mut projects = projects.fetch_all(pool).await.map_err(failed)?;
    projects.sort_by_key(|(_, p)| std::cmp::Reverse(p.encode_utf16().count()));
    let labels=sqlx::query_scalar::<_,String>("SELECT name FROM task_labels WHERE user_id=$1 AND deleted_at IS NULL ORDER BY item_order,name")
        .bind(&user.id).persistent(*PREPARE).fetch_all(pool).await.map_err(failed)?;
    Ok(parse(text, day, &projects, &labels, ignored))
}

struct Word<'a> {
    value: &'a str,
    lower: String,
    start: usize,
    end: usize,
    used: bool,
}
fn parse(
    input: &str,
    today: NaiveDate,
    projects: &[Project],
    labels: &[String],
    ignored: &HashSet<String>,
) -> Value {
    let mut words = Vec::new();
    let mut pos = 0;
    for raw in input.split_whitespace() {
        let start = pos + input[pos..].find(raw).unwrap();
        pos = start + raw.len();
        let short = raw.trim_end_matches([',', ';', '.']);
        let value = if short.is_empty() { raw } else { short };
        words.push(Word {
            value,
            lower: value.to_lowercase(),
            start,
            end: start + value.len(),
            used: false,
        });
    }
    let dismissed =
        |kind: &str, text: &str| ignored.contains(&format!("{kind}:{}", text.to_lowercase()));
    let mut tokens = Vec::new();
    let mut project = None;
    for i in 0..words.len() {
        let start = words[i].start;
        if !words[i].value.starts_with('#') || words[i].value.len() < 2 {
            continue;
        }
        for (id, name) in projects {
            let Some(raw) = input[start + 1..].get(..name.len()) else {
                continue;
            };
            let end = start + 1 + name.len();
            if raw.to_lowercase() != name.to_lowercase()
                || input[end..]
                    .chars()
                    .next()
                    .is_some_and(|c| !c.is_whitespace() && !",;.".contains(c))
            {
                continue;
            }
            if !dismissed("project", &input[start..end]) {
                for word in words[i..].iter_mut().take_while(|w| w.start < end) {
                    word.used = true;
                }
                tokens.push((start, end, "project"));
                project = Some(id);
            }
            break;
        }
    }
    let mut priority = None;
    let mut chosen: Vec<&str> = vec![];
    for w in &mut words {
        if w.used {
            continue;
        }
        let kind = if let Some(label) = w
            .value
            .strip_prefix('@')
            .filter(|s| !s.is_empty() && !s.contains('@') && s.encode_utf16().count() <= 60)
            && !dismissed("label", w.value)
        {
            let key = label.to_lowercase();
            if !chosen.iter().any(|name| name.to_lowercase() == key) {
                chosen.push(
                    labels
                        .iter()
                        .find(|s| s.to_lowercase() == key)
                        .map_or(label, String::as_str),
                );
            }
            "label"
        } else if let [b'p', n @ b'1'..=b'4'] = w.lower.as_bytes()
            && !dismissed("priority", w.value)
        {
            priority = Some(n - b'0');
            "priority"
        } else {
            continue;
        };
        tokens.push((w.start, w.end, kind));
        w.used = true;
    }
    let mut when = None;
    let mut repeat = None;
    let mut i = 0;
    while i < words.len() {
        let count = words[i..].iter().take(8).take_while(|w| !w.used).count();
        let mut step = 1;
        for len in (1..=count).rev() {
            let part = &words[i..i + len];
            let (start, end) = (part[0].start, part[len - 1].end);
            let raw = &input[start..end];
            let phrase = part
                .iter()
                .map(|w| w.lower.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            if let Some(rule) = Repeat::parse(&phrase, today) {
                if !dismissed("recurrence", raw) {
                    repeat = Some(((start, end, "recurrence"), rule, raw));
                }
            } else if let Some(found) = calendar::when(&phrase, today) {
                if !dismissed("date", raw) {
                    when = Some(((start, end, "date"), found));
                }
            } else {
                continue;
            }
            step = len;
            break;
        }
        i += step;
    }
    let fields = when.map(|(token, fields)| {
        tokens.push(token);
        fields
    });
    let due = if let Some((token, rule, raw)) = repeat {
        tokens.push(token);
        rule.first(today, fields.unwrap_or_default(), raw)
            .map(|(d, t, r)| json!({"date":d,"time":t,"timeZone":null,"recurrence":r}))
    } else {
        fields.map(
            |(d, t)| json!({"date":d.unwrap_or(today),"time":t,"timeZone":null,"recurrence":null}),
        )
    };
    tokens.sort_by_key(|t| t.0);
    let mut title = String::new();
    let mut cursor = 0;
    let mut matches = Vec::new();
    let offset = |n| input[..n].encode_utf16().count();
    for (start, end, kind) in tokens {
        if cursor < start {
            title.push_str(&input[cursor..start]);
        }
        title.push(' ');
        cursor = end;
        matches.push(
            json!({"type":kind,"text":&input[start..end],"start":offset(start),"end":offset(end)}),
        );
    }
    title.push_str(&input[cursor..]);
    let title = title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(" ,", ",")
        .replace(" ;", ";")
        .replace(" .", ".");
    json!({"title":title,"due":due,"priority":priority,"projectId":project,"labels":chosen,"matches":matches})
}

#[test]
#[ignore = "compares with the installed SPA parser via api/parity/ci.sh"]
fn quick_add_preview_matches_spa() {
    let output = std::process::Command::new("bun")
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .args(["--no-env-file", "api/parity/quick-add-examples.ts"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let projects = [
        ("list".into(), "Grocery List".into()),
        ("work".into(), "Work".into()),
    ];
    let mut count = 0;
    for line in String::from_utf8(output.stdout).unwrap().lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let today = case["today"].as_str().unwrap().parse().unwrap();
        let input = case["input"].as_str().unwrap();
        let ignored = serde_json::from_value(case["dismissed"].clone()).unwrap();
        let result = parse(input, today, &projects, &["Bills".into()], &ignored);
        assert_eq!(result, case["expected"], "{input} from {today}");
        count += 1;
    }
    assert!(count >= 130);
}
