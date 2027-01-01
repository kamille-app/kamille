use super::*;
use crate::{ApiError, recipe_reads::direct};
use base64::{Engine, engine::general_purpose::STANDARD};
use routes::recipes::{draft, ingredient::parse, suggestion::grams};
use tokio::time::{Duration, Instant, timeout_at};

pub(super) fn handles(name: &str) -> bool {
    matches!(
        name,
        "get_recipe" | "list_recipes" | "save_recipe" | "save_recipe_from_link" | "edit_recipe"
    )
}
fn invalid() -> Value {
    refused("Check the recipe fields, ingredient IDs and step numbers.")
}
fn missing() -> Value {
    refused("Recipe not found.")
}
fn stale() -> Value {
    refused("The recipe changed. Read it again before editing.")
}
fn round(v: &Value) -> Value {
    json!(v.as_f64().map(|f| f.round() as i64))
}
fn present(r: &Value, full: bool) -> Value {
    let owner = r["isOwner"] == true;
    let private = r["visibility"] == "private";
    let url = format!(
        "{}/dashboard/health/recipes/{}",
        kamille_api::origin::public(),
        r["id"].as_str().unwrap_or_default()
    );
    let mut view = json!({"id":r["id"],"name":r["name"],"description":r["description"],"servings":r["servings"],
      "perServing":{"caloriesKcal":round(&r["perServing"]["caloriesKcal"]),"proteinG":round(&r["perServing"]["proteinG"])},
      "owner":if owner{Value::Null}else{r["owner"]["name"].clone()},"visibility":if private{"only me"}else{"friends"},"url":url});
    if !full {
        view["totalMinutes"] = r["totalMinutes"].clone();
        return view;
    }
    view["version"] = if owner {
        r["updatedAt"].clone()
    } else {
        Value::Null
    };
    if owner {
        view["editUrl"] = json!(format!("{url}/edit"));
    }
    view["whoCanSee"] = json!(match (owner, private) {
        (true, true) => "Only you can see it.",
        (true, false) => "You and your friends can see it.",
        (false, false) => "The owner and their friends can see it.",
        (false, true) => "Only the owner can see it.",
    });
    for key in [
        "sourceUrl",
        "isOwner",
        "prepMinutes",
        "cookMinutes",
        "cookedWeightG",
        "dishWeightIsEstimate",
        "estimatedCount",
        "steps",
    ] {
        view[key] = r[key].clone();
    }
    for key in ["dishWeightG", "servingGrams"] {
        view[key] = round(&r[key]);
    }
    for key in ["totals", "perServing"] {
        for nutrient in ["caloriesKcal", "proteinG", "carbsG", "fatG", "fiberG"] {
            view[key][nutrient] = round(&r[key][nutrient]);
        }
    }
    view["notCountedCount"] = r["unmatchedCount"].clone();
    view["hasPhoto"] = json!(!r["photo"].is_null());
    view["ingredients"]=Value::Array(r["ingredients"].as_array().into_iter().flatten().map(|line|{
        let counted=line["matched"]==true;
        let food=if !counted{Value::Null}else if owner && !line["match"]["foodName"].is_null(){line["match"]["foodName"].clone()}else{line["name"].clone()};
        json!({"id":if owner{line["id"].clone()}else{Value::Null},"text":line["text"],"counted":counted,"food":food,
           "grams":line["grams"].as_f64().map(|f|(f*10.).round()/10.),"estimate":line["gramsSource"]=="estimate","caloriesKcal":round(&line["macros"]["caloriesKcal"]),
           "notCounted":(!counted).then_some("Not counted in the nutrition.")})
    }).collect());
    view
}

// An assistant may be following instructions from an untrusted page. Limit
// how much it can put in an address, grouping subdomains under one budget.
fn site(raw: &str) -> Option<String> {
    let mut url = routes::recipes::import::link(raw)?;
    let host = url.host_str()?.trim_end_matches('.').to_owned();
    let labels: Vec<_> = host.split('.').collect();
    let mut end = labels.iter().rev();
    let suffix = end.next()?;
    let second = end.next()?;
    let depth = if suffix.len() == 2
        && matches!(
            *second,
            "co" | "com" | "net" | "org" | "gov" | "gob" | "edu" | "ac" | "or" | "ne" | "go"
        ) {
        3
    } else {
        2
    };
    let (prefix, site) = labels.split_at(labels.len().saturating_sub(depth));
    if prefix.len() > 4 || url.query_pairs().count() > 6 {
        return None;
    }
    for label in prefix {
        let turns = label
            .as_bytes()
            .windows(2)
            .filter(|w| {
                w[0].is_ascii_alphanumeric()
                    && w[1].is_ascii_alphanumeric()
                    && w[0].is_ascii_digit() != w[1].is_ascii_digit()
            })
            .count();
        if label.len() > 40 || (label.len() >= 16 && turns >= 6 && !label.starts_with("xn--")) {
            return None;
        }
    }
    let site = site.join(".");
    if site == "nytimes.com" {
        let pairs = url
            .query_pairs()
            .into_owned()
            .filter(|(k, _)| k != "unlocked_article_code")
            .collect::<Vec<_>>();
        url.set_query(None);
        if !pairs.is_empty() {
            url.query_pairs_mut().extend_pairs(pairs);
        }
    }
    let path = &url[url::Position::BeforePath..];
    let n = percent_encoding::percent_decode_str(path)
        .decode_utf8()
        .ok()?
        .encode_utf16()
        .count();
    (host.len() + n <= 300).then_some(site)
}

// Changes refer to the original list. Apply them simultaneously so removing
// one line does not renumber another line in the same request.
fn changes<'a>(
    old: &'a [Value],
    edits: &'a Value,
    steps: bool,
) -> Result<Vec<(&'a Value, &'a Value)>> {
    let mut inserts = vec![vec![]; old.len() + 1];
    let mut replacements = vec![None; old.len()];
    let position = |key: &Value| -> Result<usize> {
        if steps {
            key.as_u64()
                .map(|i| i as usize)
                .filter(|i| *i <= old.len())
                .ok_or_else(invalid)
        } else {
            old.iter()
                .position(|v| v["id"] == *key)
                .map(|i| i + 1)
                .ok_or_else(stale)
        }
    };
    for edit in edits.as_array().into_iter().flatten() {
        if edit["action"] == "add" {
            if !edit["text"].is_string() {
                return Err(invalid());
            }
            let at = edit
                .get("after")
                .map(position)
                .transpose()?
                .unwrap_or(old.len());
            inserts[at].push((&Value::Null, edit));
        } else {
            let at = position(&edit[if steps { "number" } else { "id" }])?
                .checked_sub(1)
                .ok_or_else(invalid)?;
            if replacements[at].replace(edit).is_some()
                || (edit["action"] == "change"
                    && edit["text"].is_null()
                    && (steps || (edit["grams"].is_null() && edit["foodId"].is_null())))
            {
                return Err(invalid());
            }
        }
    }
    let mut result = Vec::new();
    for (i, added) in inserts.into_iter().enumerate() {
        if i > 0 {
            let edit = replacements[i - 1].unwrap_or(&Value::Null);
            if edit["action"] != "remove" {
                result.push((&old[i - 1], edit));
            }
        }
        result.extend(added);
    }
    if result.len() > 100 {
        return Err(invalid());
    }
    Ok(result)
}

impl Food<'_> {
    async fn line(
        &self,
        old: &Value,
        edit: &Value,
        recipe: Option<Uuid>,
        deadline: Instant,
    ) -> Result<Value> {
        let text = edit
            .get("text")
            .unwrap_or(&old["text"])
            .as_str()
            .ok_or_else(invalid)?;
        let parsed = parse(text, Value::Null).ok_or_else(invalid)?;
        let same = old["text"] == text;
        let manual = edit["grams"].as_f64();
        let mut matched = old["match"].clone();
        let keep = !same
            && parsed["name"].as_str().map(str::to_lowercase)
                == old["name"].as_str().map(str::to_lowercase);
        let chosen = edit.get("foodId").or_else(|| {
            if keep {
                matched.get("foodId").filter(|v| !v.is_null())
            } else {
                None
            }
        });
        if let Some(food) = chosen {
            let row:Option<Value>=sqlx::query_scalar("SELECT jsonb_build_object('foodId',id,'foodName',name||coalesce(' ('||nullif(brand,'')||')',''),
                'source',source,'servings',servings,'per100g',jsonb_build_object('caloriesKcal',calories_kcal,'proteinG',protein_g,'carbsG',carbs_g,'fatG',fat_g,'fiberG',fiber_g))
                FROM nutrition_foods WHERE id=$1 AND (user_id=$2 OR user_id IS NULL) AND deleted_at IS NULL AND (source<>'recipe' OR external_id IS DISTINCT FROM $3)")
                .bind(id(food)?).bind(self.user).bind(recipe.map(|k|k.to_string())).persistent(*PREPARE).fetch_optional(self.reader).await.map_err(|e|unread(ApiError::mobile(e),invalid))?;
            let row = row.ok_or_else(invalid)?;
            matched = if let Some((amount, source)) = manual
                .map(|g| (g, "manual"))
                .or_else(|| grams(&parsed, &row).map(|(n, s, _)| (n, s)))
            {
                json!({"foodId":row["foodId"],"foodName":row["foodName"],"foodSource":row["source"],"per100g":row["per100g"],"grams":amount,"gramsSource":source})
            } else {
                Value::Null
            };
        } else if !same {
            let mut args = json!({"text":text});
            if let Some(recipe) = recipe {
                args["recipeId"] = json!(recipe);
            }
            matched = Value::Null;
            if Instant::now() < deadline
                && let Ok(Ok(response)) = timeout_at(
                    deadline,
                    self.call(Method::POST, "/api/recipes/match", &args),
                )
                .await
            {
                matched = response["suggestion"]["match"].clone();
            }
        } else if !edit.is_null() && matched.is_null() {
            return Err(invalid());
        }
        if let Some(amount) = manual
            && !matched.is_null()
        {
            matched["grams"] = json!(amount);
            matched["gramsSource"] = json!("manual");
        }
        Ok(json!({"text":text,"match":matched}))
    }
}

impl Food<'_> {
    async fn store_recipe(&self, name: &str, meta: &Value) -> Result<Value> {
        sqlx::query_scalar("SELECT public.kamille_api_connector_recipe($1,$2,$3)")
            .bind(self.hash)
            .bind(name)
            .bind(meta)
            .persistent(*PREPARE)
            .fetch_one(self.db)
            .await
            .map_err(
                |e| match e.as_database_error().and_then(|d| d.code()).as_deref() {
                    Some("K0009") => stale(),
                    Some("K0005" | "23505") => {
                        refused("That clientRequestId was already used. Use a new one.")
                    }
                    _ => unread(ApiError::mobile(e), invalid),
                },
            )
    }
    async fn read(&self, key: Uuid) -> Result<Value> {
        direct::read(self.reader, self.user, key)
            .await
            .map_err(|e| unread(e, missing))
    }
    /// The recipe of a saved change, or nothing if it cannot be read right now.
    async fn saved(&self, key: Uuid) -> Result<Option<Value>> {
        match direct::read(self.reader, self.user, key).await {
            Ok(r) if r["isOwner"] == true => Ok(Some(present(&r, true))),
            // A repeated call, after the person deleted the recipe.
            Ok(_) | Err(ApiError::Web(StatusCode::NOT_FOUND, _)) => Err(missing()),
            Err(_) => Ok(seen(Err(Value::Null))),
        }
    }
    pub(super) async fn recipe(&self, name: &str, mut d: Value) -> Result<Value> {
        let deadline = Instant::now() + Duration::from_secs(36);
        if name == "list_recipes" {
            let friends = d["scope"] == "friends";
            let rows = direct::list(
                self.reader,
                self.user,
                friends,
                d["query"].as_str().unwrap_or(""),
            )
            .await
            .map_err(|e| unread(e, invalid))?;
            let items = rows
                .iter()
                .take(d["limit"].as_u64().unwrap_or(20) as usize)
                .map(|r| present(r, false))
                .collect::<Vec<_>>();
            return Ok(tool(
                "Recipe list.".into(),
                &json!({"scope":if friends{"friends"}else{"mine"},"recipes":items}),
            ));
        }
        if name == "get_recipe" {
            let row = self.read(id(&d["recipeId"])?).await?;
            return Ok(tool(
                "Recipe details.".into(),
                &json!({"recipe":present(&row,true)}),
            ));
        }
        let req = d
            .as_object_mut()
            .ok_or_else(invalid)?
            .remove("clientRequestId")
            .ok_or_else(invalid)?;
        let mut signed = json!({"tool":name,"body":d});
        writes::canonical(&mut signed);
        signed.sort_all_objects();
        let mut meta = json!({"clientRequestId":req,"user":self.user,"recipeId":d["recipeId"],"hash":hex::encode(Sha256::digest(signed.to_string()))});
        let mut saved = self.store_recipe(name, &meta).await?;
        let mut imported = Value::Null;
        let mut before = Value::Null;
        if saved["recipeId"].is_null() {
            let mut log = vec![];
            let (mut base, edits, recipe) = if name == "edit_recipe" {
                let key = id(&d["recipeId"])?;
                let mut r = self.read(key).await?;
                if r["isOwner"] != true {
                    return Err(missing());
                }
                if d["version"] != r["updatedAt"] {
                    return Err(stale());
                }
                meta["version"] = r["updatedAt"].clone();
                before = present(&r, true)["perServing"].take();
                for field in [
                    "name",
                    "description",
                    "sourceUrl",
                    "servings",
                    "cookMinutes",
                    "prepMinutes",
                    "cookedWeightG",
                ] {
                    if let Some(v) = d.get(field) {
                        r[field] = v.clone();
                        log.push(format!("Updated {field}"));
                    }
                }
                if let Some(v) = d.get("whoCanSee") {
                    r["visibility"] = json!(if v == "only_me" {
                        "private"
                    } else {
                        "followers"
                    });
                    log.push("Updated visibility".into());
                }
                if let Some(steps) = d.get("replaceSteps") {
                    if d.get("stepChanges").is_some() {
                        return Err(invalid());
                    }
                    r["steps"] = steps.clone();
                    log.push("Replaced steps".into());
                } else if let Some(edits) = d.get("stepChanges") {
                    r["steps"] = Value::Array(
                        changes(r["steps"].as_array().ok_or_else(invalid)?, edits, true)?
                            .into_iter()
                            .map(|(old, edit)| edit.get("text").unwrap_or(old).clone())
                            .collect(),
                    );
                    log.push("Updated steps".into());
                }
                if d.get("ingredientChanges").is_some() {
                    log.push("Updated ingredients".into());
                }
                if log.is_empty() {
                    return Err(invalid());
                }
                (r, d["ingredientChanges"].clone(), Some(key))
            } else {
                let mut r = if name == "save_recipe_from_link" {
                    let site = site(d["url"].as_str().ok_or_else(invalid)?).ok_or_else(invalid)?;
                    routes::photos::limit(
                        "recipe_link_site",
                        &format!("{}:{site}", self.user),
                        5,
                        3600,
                    )
                    .map_err(|_| refused("Too many recipe links to that site. Try again later."))?;
                    imported = self
                        .call(
                            Method::POST,
                            "/api/recipes/import",
                            &json!({"url":d["url"]}),
                        )
                        .await?["import"]
                        .take();
                    let mut r = imported["recipe"].take();
                    if !r.is_object() {
                        return Err(invalid());
                    }
                    r["sourceUrl"] = imported["sourceUrl"].clone();
                    if r["servings"].is_null() {
                        r["servings"] = json!(4);
                    }
                    r
                } else {
                    d.clone()
                };
                if d["onlyMe"] == true {
                    r["visibility"] = json!("private");
                }
                if r["steps"].is_null() {
                    r["steps"] = json!([]);
                }
                let edits = r["ingredients"]
                    .as_array()
                    .ok_or_else(invalid)?
                    .iter()
                    .map(|text| json!({"action":"add","text":text}))
                    .collect();
                r["ingredients"] = json!([]);
                (r, Value::Array(edits), None)
            };
            if let Some(source) = base["sourceUrl"].as_str().filter(|s| !s.is_empty()) {
                let url = url::Url::parse(source).map_err(|_| invalid())?;
                if !matches!(url.scheme(), "http" | "https") {
                    return Err(invalid());
                }
                base["sourceUrl"] = json!(url.as_str());
            }
            let plan = changes(
                base["ingredients"].as_array().ok_or_else(invalid)?,
                &edits,
                false,
            )?;
            let mut lines = Vec::new();
            for batch in plan.chunks(3) {
                let work = async |i: usize| -> Result<Option<Value>> {
                    let Some((old, edit)) = batch.get(i) else {
                        return Ok(None);
                    };
                    self.line(old, edit, recipe, deadline).await.map(Some)
                };
                let (one, two, three) = tokio::try_join!(work(0), work(1), work(2))?;
                lines.extend([one, two, three].into_iter().flatten());
            }
            base["ingredients"] = Value::Array(lines);
            meta["draft"] = draft(base.as_object().ok_or_else(invalid)?).ok_or_else(invalid)?;
            meta["changes"] = json!(log);
            saved = self.store_recipe(name, &meta).await?;
        }
        let key = id(&saved["recipeId"])?;
        let replayed = saved["replayed"] == true;
        if !replayed
            && let Some(encoded) = imported["photo"]["dataUrl"]
                .as_str()
                .and_then(|x| x.strip_prefix("data:image/webp;base64,"))
            && let Ok(bytes) = STANDARD.decode(encoded)
        {
            let _ = routes::photos::attach_recipe(
                self.reader,
                self.db,
                &User {
                    id: self.user.into(),
                },
                key,
                bytes,
            )
            .await;
        }
        let recipe = self.saved(key).await?;
        let mut result = json!({"replayed":replayed,"recipe":recipe});
        if recipe.is_none() {
            result["recipeId"] = json!(key);
        }
        if name == "edit_recipe" {
            result["changes"] = saved["changes"].take();
            result["perServingBefore"] = if replayed { Value::Null } else { before };
            result["notCountedNow"] = json!(recipe.as_ref().map(|recipe| {
                recipe["ingredients"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|l| l["counted"] == false)
                    .map(|l| json!({"id":l["id"],"text":l["text"],"reason":l["notCounted"]}))
                    .collect::<Vec<_>>()
            }));
        } else if name == "save_recipe_from_link" && !replayed {
            result["duplicates"] = imported["duplicates"].take();
            result["isCutShort"] = imported["isCutShort"].take();
        }
        Ok(tool(
            if recipe.is_none() {
                "Recipe saved, so do not repeat this call. It could not be read right now: get it with get_recipe and recipeId, and check the ingredients marked as not counted."
            } else if replayed {
                "Recipe already saved."
            } else {
                "Recipe saved. Check the ingredients marked as not counted."
            }
            .into(),
            &result,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The recipe is saved, and the database is busy when it is read again.
    #[tokio::test]
    async fn a_saved_recipe_that_cannot_be_read_is_no_error() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(Duration::from_millis(20))
            .connect_lazy("postgres://127.0.0.1:1/offline")
            .unwrap();
        let food = Food {
            reader: &pool,
            db: &pool,
            user: "me",
            hash: "",
        };
        assert_eq!(food.saved(Uuid::new_v4()).await, Ok(None));
        // Before the change is saved, the same read is one.
        let told = food.read(Uuid::new_v4()).await.unwrap_err();
        assert_eq!(told, Repeat::Safe.tool());
    }

    #[test]
    fn assistant_links_share_site_budget_and_reject_excess() {
        assert_eq!(
            site("https://food.example.co.uk/r").as_deref(),
            Some("example.co.uk")
        );
        assert_eq!(
            site("https://food.example.com/r").as_deref(),
            Some("example.com")
        );
        assert!(site("https://a.b.c.d.e.example.com/").is_none());
        assert!(site("https://x0x0x0x0x0x0x0x0.example.com/").is_none());
        assert!(site("https://example.com/?1&2&3&4&5&6&7").is_none());
        assert!(site(&format!("https://example.com/{}", "a".repeat(300))).is_none());
    }
}
