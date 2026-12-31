//! The baseline stored in todoist_links is shared with the original
//! consumer. Its references are provider IDs, never local UUIDs.
use super::*;
use chrono::{NaiveDate, NaiveTime};

fn fit(v: &Value, n: usize, fallback: &str) -> String {
    text(v)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
        .chars()
        .take(n)
        .collect()
}
fn color(v: &Value) -> &str {
    match text(v) {
        Some(
            s @ ("berry_red" | "red" | "orange" | "yellow" | "olive_green" | "lime_green" | "green"
            | "mint_green" | "teal" | "sky_blue" | "light_blue" | "blue" | "grape" | "violet"
            | "lavender" | "magenta" | "salmon" | "grey" | "taupe"),
        ) => s,
        _ => "charcoal",
    }
}
pub(super) fn day(v: &Value) -> Option<NaiveDate> {
    text(v)?.parse().ok()
}
fn clock(v: &Value) -> Option<String> {
    let s = text(v)?;
    let t = NaiveTime::parse_from_str(s, "%H:%M:%S%.f")
        .or_else(|_| NaiveTime::parse_from_str(s, "%H:%M"))
        .ok()?;
    Some(t.format("%H:%M:%S").to_string())
}
// Fixed-time datetimes are first converted to local wall time in Postgres.
fn due(date: &Value, time: &Value, zone: &Value, repeats: bool, rule: &Value) -> Value {
    let Some(d) = day(date) else {
        return Value::Null;
    };
    let t = clock(time);
    if repeats && let Some(s) = text(rule) {
        return json!({"date":d,"time":t,"repeat":s.trim().to_lowercase()});
    }
    json!({"date":d,"time":t,"timezone":if t.is_some(){zone}else{&Value::Null}})
}
pub(super) fn remote(kind: &str, v: &Value) -> Result<Value, ()> {
    let name = &v["name"];
    let fav = v["is_favorite"] == true;
    let parent = remote_id(&v["parent_id"]);
    let order = v["child_order"].as_i64().unwrap_or(0);
    let project = || remote_id(&v["project_id"]).ok_or(());
    let archived = v["is_archived"] == true;
    let style = text(&v["view_style"])
        .filter(|s| matches!(*s, "board" | "calendar"))
        .unwrap_or("list");
    let color = color(&v["color"]);
    Ok(match kind {
        "project" => {
            json!({"name":fit(name,120,"Untitled project"),"parentId":parent,"color":color,"viewStyle":style,"isFavorite":fav,"isCollapsed":v["is_collapsed"]==true,"archived":archived})
        }
        "section" => {
            json!({"name":fit(name,120,"Untitled section"),"projectId":project()?,"archived":archived})
        }
        "label" => json!({"name":fit(name,60,"label"),"color":color,"isFavorite":fav}),
        "filter" => {
            json!({"name":fit(name,60,"Filter"),"query":fit(&v["query"],1024,"view all"),"color":color,"isFavorite":fav})
        }
        "task" => {
            let labels = array(&v["labels"])
                .iter()
                .filter(|s| text(s).is_some())
                .map(|s| fit(s, 60, "label"))
                .collect::<Vec<_>>();
            let duration = &v["duration"];
            let length = duration["amount"]
                .as_i64()
                .filter(|n| *n > 0 && *n <= i32::MAX as i64);
            let unit = text(&duration["unit"]).filter(|s| matches!(*s, "minute" | "day"));
            let due0 = &v["due"];
            let mut date = due0["date"].clone();
            let mut time = Value::Null;
            if let Some((a, b)) = text(&date).and_then(|s| s.split_once('T')) {
                time = json!(b);
                date = json!(a);
            }
            let due = due(
                &date,
                &time,
                &v["wallZone"],
                due0["is_recurring"] == true,
                &due0["string"],
            );
            if !due0.is_null() && (due.is_null() || !time.is_null() && due["time"].is_null()) {
                return Err(());
            }
            json!({"content":fit(&v["content"],500,"Untitled task"),"description":text(&v["description"]).unwrap_or(""),
 "projectId":project()?,"sectionId":remote_id(&v["section_id"]),"parentId":parent,"priority":v["priority"].as_i64().unwrap_or(1).clamp(1,4),
 "labels":labels,"due":due,"deadline":day(&v["deadline"]["date"]),"duration":length.zip(unit).map(|(n,u)|json!({"amount":n,"unit":u})),
 "checked":v["checked"]==true,"childOrder":order})
        }
        _ => return Err(()),
    })
}
pub(super) fn local(
    kind: &str,
    v: &Value,
    refs: &std::collections::HashMap<String, String>,
) -> Result<Value, ()> {
    let resolve = |key: &str| -> Result<Value, ()> {
        if v[key].is_null() {
            return Ok(Value::Null);
        }
        Ok(json!(refs.get(text(&v[key]).ok_or(())?).ok_or(())?))
    };
    let fav = &v["is_favorite"];
    let archived = !v["archived_at"].is_null();
    Ok(match kind {
        "project" => {
            json!({"name":v["name"],"parentId":resolve("parent_project_id")?,"color":v["color"],"viewStyle":v["view_style"],"isFavorite":fav,"isCollapsed":v["is_collapsed"],"archived":archived})
        }
        "section" => {
            json!({"name":v["name"],"projectId":resolve("project_id")?,"archived":archived})
        }
        "label" => json!({"name":v["name"],"color":v["color"],"isFavorite":fav}),
        "filter" => {
            json!({"name":v["name"],"query":v["query"],"color":v["color"],"isFavorite":fav})
        }
        "task" => {
            json!({"content":v["content"],"description":v["description"],"projectId":resolve("project_id")?,
 "sectionId":resolve("section_id")?,"parentId":resolve("parent_task_id")?,"priority":v["priority"],"labels":v["labels"],
 "due":due(&v["due_date"],&v["due_time"],&v["due_timezone"],v["due_is_recurring"]==true,&v["due_string"]),
 "deadline":v["deadline_date"],"duration":v["duration_amount"].as_i64().map(|n|json!({"amount":n,"unit":v["duration_unit"]})),
 "checked":v["checked"],"childOrder":v["child_order"]})
        }
        _ => return Err(()),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn baseline() {
        let remote=remote("task",&json!({"content":" Test ","project_id":42,"priority":9,"due":{"date":"2026-12-10T09:30","string":"Every day","is_recurring":true}})).unwrap();
        let local=local("task",&json!({"content":"Test","description":"","project_id":"uuid","priority":4,"labels":[],"due_date":"2026-12-10","due_time":"09:30:00","due_string":"every day","due_is_recurring":true,"checked":false,"child_order":0}),&[("uuid".into(),"42".into())].into()).unwrap();
        assert_eq!(local, remote);
        assert_eq!(
            local["due"],
            json!({"date":"2026-12-10","time":"09:30:00","repeat":"every day"})
        );
    }
    #[test]
    fn references_and_bad_dates() {
        assert!(remote("task", &json!({"project_id":1,"due":{"date":"broken"}})).is_err());
        assert!(
            local(
                "section",
                &json!({"project_id":"no mapping"}),
                &Default::default()
            )
            .is_err()
        );
        assert_eq!(
            remote("label", &json!({"name":"  ","color":"unknown"})).unwrap(),
            json!({"name":"label","color":"charcoal","isFavorite":false})
        );
    }
}
