//! Best-effort linking on exercise reads. Only resolve exact, unambiguous names.
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashMap;
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

type Index = HashMap<String, Option<Uuid>>;
#[derive(Default)]
struct Exercises {
    templates: HashMap<String, Uuid>,
    owned: Index,
    shared: Index,
}

#[derive(Deserialize)]
struct Alias {
    alias: String,
    #[serde(rename = "externalId")]
    external_id: String,
}
#[derive(Deserialize)]
struct Logged {
    id: Uuid,
    parent: Uuid,
    kind: String,
    title: String,
    template: Option<String>,
    templates: Option<Vec<(String, String)>>,
}
#[derive(Deserialize)]
struct Page {
    batch: Vec<Logged>,
    #[serde(default)]
    catalog: Vec<(Uuid, String, String, String, Vec<String>)>,
    #[serde(default)]
    links: Vec<(String, Uuid)>,
}
fn space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}
fn display(name: &str) -> String {
    name.nfkc()
        .collect::<String>()
        .split(space)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
fn key(name: &str) -> String {
    display(name).to_lowercase()
}
fn stored(name: &str) -> String {
    let text = display(name);
    let units = text.encode_utf16().take(160).collect::<Vec<_>>();
    let text = String::from_utf16_lossy(&units);
    let name = text.trim_matches(space);
    if name.is_empty() {
        "Exercise".into()
    } else {
        name.into()
    }
}
fn claim(map: &mut Index, name: &str, id: Uuid) {
    let key = key(name);
    if !key.is_empty() {
        map.entry(key)
            .and_modify(|hit| {
                if *hit != Some(id) {
                    *hit = None
                }
            })
            .or_insert(Some(id));
    }
}
fn custom_id(user: &str, external: &str) -> Uuid {
    Uuid::new_v5(
        &Uuid::from_u128(0xd2b1f6f28c4b4e3fa0217b9c1d5e3f22),
        format!("{user}:{external}").as_bytes(),
    )
}

pub(super) fn shared_lookup(
    value: Value,
) -> Result<impl Fn(&str) -> Option<Uuid>, serde_json::Error> {
    let page: Page = serde_json::from_value(value)?;
    let names = Exercises::load(&page).shared;
    Ok(move |title: &str| names.get(&key(title)).copied().flatten())
}

impl Exercises {
    fn load(page: &Page) -> Self {
        let mut result = Self::default();
        let mut catalog = HashMap::new();
        for (id, source, external, name, aliases) in &page.catalog {
            if source == "catalog" {
                catalog.insert(external, *id);
                claim(&mut result.shared, name, *id);
                for alias in aliases {
                    claim(&mut result.shared, alias, *id);
                }
            } else {
                claim(&mut result.owned, name, *id);
                if source == "hevy" {
                    result.templates.insert(external.clone(), *id);
                }
            }
        }
        for (template, id) in &page.links {
            result.templates.entry(template.clone()).or_insert(*id);
        }
        let reviewed: Vec<Alias> = serde_json::from_str(include_str!("reviewed-aliases.json"))
            .expect("checked alias list");
        for alias in reviewed {
            if let Some(id) = catalog.get(&alias.external_id) {
                claim(&mut result.shared, &alias.alias, *id);
            }
        }
        result
    }
    fn assignments(&self, user: &str, batch: &[Logged]) -> Value {
        let mut names = HashMap::new();
        let mut rows = vec![];
        for row in batch {
            let full = key(&row.title);
            let title = stored(&row.title);
            let name = key(&title);
            let template = row
                .template
                .as_deref()
                .or_else(|| {
                    row.templates
                        .iter()
                        .flatten()
                        .find(|(t, id)| !id.trim_matches(space).is_empty() && key(t) == full)
                        .map(|(_, id)| id.as_str())
                })
                .map(|s| s.trim_matches(space))
                .filter(|s| !s.is_empty());
            let hit = template
                .and_then(|t| self.templates.get(t).copied())
                .or_else(|| self.owned.get(&name).copied().flatten())
                .or_else(|| self.shared.get(&name).copied().flatten());
            if hit.is_none() {
                names.insert(name.clone(), title);
            }
            rows.push((row, name, hit));
        }
        Value::Array(rows.into_iter().map(|(row,name,hit)|{
            let mut data=json!({"id":row.id,"parent":row.parent,"kind":row.kind,"title":row.title,"exercise":hit});
            if hit.is_none(){
                let external=format!("auto:{name}");
                data["name"]=json!(names[&name]);
                data["custom_id"]=json!(custom_id(user,&external));
                data["external_id"]=json!(external);
            }
            data
        }).collect())
    }
}

async fn apply(
    db: &PgPool,
    id: Uuid,
    lease: Uuid,
    batch: Option<Value>,
) -> Result<i32, sqlx::Error> {
    sqlx::query_scalar("SELECT public.kamille_worker_link_apply($1,$2,$3)")
        .bind(id)
        .bind(lease)
        .bind(batch)
        .fetch_one(db)
        .await
}
async fn link(db: &PgPool, id: Uuid, lease: Uuid, user: &str) -> Result<(), sqlx::Error> {
    let mut index = None;
    for _ in 0..2000 {
        let sqlx::types::Json(page): sqlx::types::Json<Page> =
            sqlx::query_scalar("SELECT public.kamille_worker_link_rows($1,$2,$3)")
                .bind(id)
                .bind(lease)
                .bind(index.is_none())
                .fetch_one(db)
                .await?;
        if page.batch.is_empty() {
            break;
        }
        let data = index
            .get_or_insert_with(|| Exercises::load(&page))
            .assignments(user, &page.batch);
        if apply(db, id, lease, Some(data)).await? == 0 {
            break;
        }
    }
    apply(db, id, lease, Some(json!([]))).await?;
    Ok(())
}
pub(super) async fn drain(db: &PgPool) -> Result<bool, sqlx::Error> {
    let job: Option<(Uuid, Uuid, String)> =
        sqlx::query_as("SELECT * FROM public.kamille_worker_link_claim()")
            .fetch_optional(db)
            .await?;
    let Some((id, lease, user)) = job else {
        return Ok(false);
    };
    if let Err(error) = link(db, id, lease, &user).await {
        let _ = apply(db, id, lease, None).await;
        return Err(error);
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn automatic_names_match_the_existing_linker() {
        assert_eq!(key(" Ｌunge\u{feff}   Plus "), "lunge plus");
        assert_eq!(stored("  "), "Exercise");
        assert_eq!(stored(&"💪".repeat(85)).chars().count(), 80);
        assert_eq!(
            custom_id("probe", "auto:lunge plus").to_string(),
            "b106674c-11a1-5234-b070-3f51c2f58799"
        );
    }
    #[test]
    fn template_wins_over_name_and_ambiguous_aliases_are_not_guessed() {
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        let c = Uuid::from_u128(3);
        let mut page = Page {
            catalog: vec![
                (
                    a,
                    "catalog".into(),
                    "Pullups".into(),
                    "Pullups".into(),
                    vec!["Shared".into()],
                ),
                (b, "catalog".into(), "other".into(), "Shared".into(), vec![]),
                (
                    c,
                    "hevy".into(),
                    "template".into(),
                    "Private".into(),
                    vec![],
                ),
            ],
            links: vec![("template".into(), b)],
            batch: vec![],
        };
        for title in ["Pull-Up", "Shared", "Private", "Pull Up"] {
            page.batch.push(Logged {
                id: a,
                parent: b,
                kind: "set".into(),
                title: title.into(),
                template: None,
                templates: Some(vec![("Pull Up".into(), " template ".into())]),
            });
        }
        let rows = Exercises::load(&page).assignments("user", &page.batch);
        assert_eq!(rows[0]["exercise"], json!(a));
        assert_eq!(rows[1]["external_id"], "auto:shared");
        assert_eq!(rows[2]["exercise"], json!(c));
        assert_eq!(rows[3]["exercise"], json!(c));
    }
}
