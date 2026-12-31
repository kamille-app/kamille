fn muscle(key: &str) -> &'static str {
    match key {
        "abdominals" | "abs" => "abdominals",
        "shoulders" | "shoulder" | "delts" => "shoulders",
        "biceps" | "bicep" => "biceps",
        "triceps" | "tricep" => "triceps",
        "forearms" | "forearm" => "forearms",
        "quadriceps" | "quadricep" | "quads" => "quadriceps",
        "hamstrings" | "hamstring" => "hamstrings",
        "calves" | "calf" => "calves",
        "glutes" | "glute" => "glutes",
        "abductors" | "abductor" => "abductors",
        "adductors" | "adductor" => "adductors",
        "lats" | "lat" => "lats",
        "upper_back" | "middle_back" => "upper_back",
        "traps" | "trap" | "trapezius" => "traps",
        "lower_back" => "lower_back",
        "chest" => "chest",
        "cardio" => "cardio",
        "neck" => "neck",
        "full_body" | "fullbody" => "full_body",
        "other" => "other",
        _ => "other",
    }
}
fn tracking(key: &str) -> &'static str {
    match key {
        "weight_reps" => "weight_reps",
        "reps" | "reps_only" => "reps_only",
        "bodyweight_reps" | "bodyweight" => "bodyweight_reps",
        "bodyweight_assisted_reps" | "bodyweight_assisted" | "assisted_bodyweight" => {
            "bodyweight_assisted_reps"
        }
        "duration" => "duration",
        "weight_duration" => "weight_duration",
        "distance_duration" => "distance_duration",
        "short_distance_weight" => "short_distance_weight",
        _ => "weight_reps",
    }
}
fn equipment(key: &str) -> &'static str {
    match key {
        "barbell" | "ez bar" | "ez-bar" => "barbell",
        "dumbbell" => "dumbbell",
        "kettlebell" => "kettlebell",
        "machine" | "smith machine" => "machine",
        "cable" => "cable",
        "band" | "resistance band" => "resistance_band",
        "plate" => "plate",
        "suspension" | "trx" => "suspension",
        "bodyweight" | "body weight" => "none",
        _ => "",
    }
}
use super::*;

fn key(v: &Value) -> String {
    v.as_str()
        .unwrap_or("")
        .to_lowercase()
        .split(|c: char| c == '-' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("_")
}
impl Sync<'_> {
    pub(super) async fn templates(&self, stats: &mut Stats, cursor: &mut Value) -> Result<()> {
        if !self.manual
            && self.grant["templates"] == true
            && cursor["exerciseTemplatesFailed"] != true
            && time(&cursor["exerciseTemplatesSyncedAt"])
                .is_some_and(|t| Utc::now() - t < chrono::TimeDelta::days(1))
        {
            return Ok(());
        }
        let lookup =
            crate::jobs::exercise_link::shared_lookup(self.step("catalog", &Value::Null).await?)
                .map_err(|_| Failure::Database)?;
        let mut seen = vec![];
        let mut parsed = 0;
        loop {
            let (items, last) = self
                .page("exercise_templates", stats.pages_fetched + 1)
                .await?;
            stats.pages_fetched += 1;
            let mut templates = vec![];
            for x in items {
                let Some(k) = id(&x["id"]) else { continue };
                seen.push(k.clone());
                let Some(name) = x["title"].as_str().map(str::trim).filter(|s| !s.is_empty())
                else {
                    continue;
                };
                let primary = muscle(&key(&x["primary_muscle_group"]));
                let mut secondary = vec![];
                for s in x["secondary_muscle_groups"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    let label = key(s);
                    let m = muscle(&label);
                    if !label.is_empty() && m != primary && !secondary.contains(&m) {
                        secondary.push(m)
                    }
                }
                let eq = name
                    .strip_suffix(')')
                    .and_then(|s| s.rsplit_once('('))
                    .map(|(_, s)| equipment(&s.trim().to_lowercase()))
                    .filter(|s| !s.is_empty());
                templates.push(json!({"id":k,"name":name,"canonical":lookup(name),"type":tracking(&key(&x["type"])),"equipment":eq,"primary":primary,"secondary":secondary}));
            }
            parsed += templates.len();
            self.step("templates", &json!(templates)).await?;
            if last {
                break;
            }
        }
        if parsed > 0 {
            self.step("templates_done", &json!(seen)).await?;
        }
        cursor["exerciseTemplatesSyncedAt"] = json!(Utc::now());
        cursor["exerciseTemplatesFailed"] = json!(false);
        Ok(())
    }
}
