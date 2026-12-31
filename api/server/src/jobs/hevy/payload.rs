use super::*;
use unicode_normalization::UnicodeNormalization;

fn normalized(s: &str) -> String {
    s.nfkc()
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn clipped(s: &Value, n: usize, fallback: &str) -> String {
    let text = s.as_str().unwrap_or("").trim();
    let mut size = 0;
    if text.is_empty() {
        return fallback.into();
    }
    text.chars()
        .take_while(|c| {
            size += c.len_utf16();
            size <= n
        })
        .collect()
}
const WEIGHT: u8 = 1;
const REPS: u8 = 2;
const DURATION: u8 = 4;
const DISTANCE: u8 = 8;
fn fields(kind: &str) -> u8 {
    match kind {
        "weight_reps"
        | "bodyweight_assisted_reps"
        | "bodyweight_assisted"
        | "assisted_bodyweight" => WEIGHT | REPS,
        "reps" | "reps_only" | "bodyweight" | "bodyweight_reps" => REPS,
        "duration" => DURATION,
        "weight_duration" => WEIGHT | DURATION,
        "distance_duration" => DISTANCE | DURATION,
        "short_distance_weight" => DISTANCE | WEIGHT,
        _ => 0,
    }
}
fn template(
    data: &Value,
    exercise: &Value,
    name: &str,
    used: u8,
    preferred: Option<&str>,
) -> Option<String> {
    if let Some(id) = id(&exercise["external"]) {
        return Some(id);
    }
    let key = normalized(name);
    data["templates"]
        .as_array()?
        .iter()
        .filter_map(|t| {
            let kind = t["tracking"].as_str()?;
            let held = fields(kind);
            if held == 0 || held & used != used {
                return None;
            }
            let linked = !exercise["id"].is_null() && t["canonical"] == exercise["id"];
            let named = normalized(t["name"].as_str()?) == key;
            if !linked && !named {
                return None;
            }
            Some((
                !linked,
                !named,
                preferred.is_some_and(|p| p != kind),
                id(&t["id"])?,
            ))
        })
        .min()
        .map(|(_, _, _, s)| s)
        .or_else(|| id(&exercise["remembered"]))
}
fn custom(e: &Value) -> Value {
    let muscle = e["primary"]
        .get(0)
        .and_then(Value::as_str)
        .unwrap_or("other");
    let others = e["secondary"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| *m != muscle)
        .collect::<Vec<_>>();
    let equipment = match e["equipment"].as_str().unwrap_or("") {
        "cable" => "other",
        s @ ("barbell" | "dumbbell" | "kettlebell" | "machine" | "plate" | "resistance_band"
        | "suspension" | "other") => s,
        _ => "none",
    };
    let mut body = json!({"exercise":{"title":clipped(&e["name"],100,"Exercise"),"exercise_type":e["tracking"],"equipment_category":equipment,"muscle_group":muscle}});
    if !others.is_empty() {
        body["exercise"]["other_muscles"] = json!(others);
    }
    body
}
fn group(sets: &[Value]) -> (Value, u8) {
    let mut used = 0;
    let mut notes = Vec::new();
    let sets=sets.iter().map(|s|{
        if let Some(note)=s["notes"].as_str().map(str::trim).filter(|s|!s.is_empty()) && !notes.contains(&note){notes.push(note)}
        for (key,mask) in [("weight_kg",WEIGHT),("reps",REPS),("duration_seconds",DURATION),("distance_meters",DISTANCE)]{
            if !s[key].is_null(){used|=mask}
        }
        let kind=s["type"].as_str().filter(|v|matches!(*v,"warmup"|"failure"|"dropset")).unwrap_or("normal");
        json!({"type":kind,"weight_kg":s["weight_kg"].as_f64(),"reps":s["reps"],"distance_meters":s["distance_meters"],"duration_seconds":s["duration_seconds"],"custom_metric":null})
    }).collect::<Vec<_>>();
    (
        json!({"superset_id":null,"notes":(!notes.is_empty()).then(||notes.join("\n")),"sets":sets}),
        used,
    )
}
impl Export<'_> {
    pub(super) async fn body(&self) -> Result<Value, Failure> {
        let w = &self.row["workout"];
        let stamp = |t: &Value| {
            time(t)
                .map(|t| {
                    chrono::DateTime::from_timestamp(t.timestamp(), 0)
                        .unwrap()
                        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
                })
                .ok_or(Failure::Stop("This workout has no start or end time."))
        };
        let (start, end) = (stamp(&w["start"])?, stamp(&w["end"])?);
        let mut out = Vec::new();
        if w["sport"] == "strength" {
            let sets = self.row["sets"]
                .as_array()
                .filter(|s| !s.is_empty())
                .ok_or(Failure::Stop("This workout has no exercises to send."))?;
            for group_sets in sets.chunk_by(|a, b| {
                a["exercise"]["id"] == b["exercise"]["id"]
                    && (!a["exercise"].is_null() || a["name"] == b["name"])
            }) {
                let e = &group_sets[0]["exercise"];
                let name = e["name"]
                    .as_str()
                    .or(group_sets[0]["name"].as_str())
                    .unwrap_or("");
                let (mut item, used) = group(group_sets);
                let picked = match template(&self.row, e, name, used, None) {
                    Some(id) => id,
                    None if e["id"].is_null() => {
                        return Err(Failure::Stop(
                            "An exercise on this workout is no longer available.",
                        ));
                    }
                    None => self.ensure_template(e, name, used).await?,
                };
                item["exercise_template_id"] = json!(picked);
                out.push(item);
            }
        } else {
            let reason = Failure::Stop("Hevy has no matching exercise for this activity.");
            let name = match w["sport"].as_str() {
                Some("run") => "Running",
                Some("ride") => "Cycling",
                Some("walk") => "Walking",
                Some("hike") => "Hiking",
                _ => return Err(reason),
            };
            let (used, kind) = if w["distance"].is_null() {
                (DURATION, "duration")
            } else {
                (DURATION | DISTANCE, "distance_duration")
            };
            let picked = template(&self.row, &Value::Null, name, used, Some(kind)).ok_or(reason)?;
            let (mut item, _) =
                group(&[json!({"distance_meters":w["distance"],"duration_seconds":w["duration"]})]);
            item["exercise_template_id"] = json!(picked);
            out.push(item);
        }
        Ok(
            json!({"workout":{"title":clipped(&w["title"],200,"Workout"),"description":w["notes"].as_str().map(str::trim).filter(|s|!s.is_empty()),
            "is_private":w["visibility"]=="private","start_time":start,"end_time":end,"exercises":out}}),
        )
    }
    async fn search_template(
        &self,
        name: &str,
        used: u8,
    ) -> Result<Option<(String, bool)>, Failure> {
        let key = normalized(name);
        for page in 1..=20 {
            self.step("touch", json!({})).await?;
            let value = self
                .call(
                    Method::GET,
                    &format!("/v1/exercise_templates?page={page}&pageSize=100"),
                    None,
                )
                .await?;
            let count = value["page_count"].as_u64().ok_or(Failure::Unknown)?;
            let list = value["exercise_templates"]
                .as_array()
                .or(value["data"].as_array())
                .ok_or(Failure::Unknown)?;
            if let Some(hit) = list
                .iter()
                .filter_map(|entry| {
                    let kind = entry["type"]
                        .as_str()
                        .unwrap_or("")
                        .trim()
                        .to_lowercase()
                        .replace([' ', '-'], "_");
                    let held = match fields(&kind) {
                        0 => WEIGHT | REPS,
                        n => n,
                    };
                    if normalized(entry["title"].as_str()?) != key || held & used != used {
                        return None;
                    }
                    Some((id(&entry["id"])?, entry["is_custom"] == true))
                })
                .min()
            {
                return Ok(Some(hit));
            }
            if page >= count {
                return Ok(None);
            }
        }
        Err(Failure::Unknown)
    }
    async fn ensure_template(&self, e: &Value, name: &str, used: u8) -> Result<String, Failure> {
        let arg = json!({"exercise":e["id"]});
        let claim = self.step("template", arg.clone()).await?;
        if let Some(s) = claim.as_str() {
            return Ok(s.into());
        }
        if !claim.is_object() {
            return Err(Failure::Busy);
        }
        let mut remember = false;
        let mut refused = false;
        let result = async {
            if let Some((id, custom)) = self.search_template(name, used).await? {
                remember = custom && claim["attempted"] == true;
                return Ok(id);
            }
            if self.step("creating", arg).await? != true {
                return Err(Failure::Busy);
            }
            match self
                .call(Method::POST, "/v1/exercise_templates", Some(&custom(e)))
                .await
            {
                Ok(v) => {
                    if let Some(id) = id(&v["id"])
                        .or_else(|| id(&v["exercise"]["id"]))
                        .or_else(|| id(&v["exercise_template"]["id"]))
                    {
                        remember = true;
                        return Ok(id);
                    }
                }
                Err(Failure::Refused(status)) => {
                    refused = true;
                    return Err(if status == 403 {
                        Failure::Stop("Hevy's custom exercise limit is reached.")
                    } else {
                        Failure::Refused(status)
                    });
                }
                Err(_) => {}
            }
            let (hit, custom) = self
                .search_template(name, used)
                .await?
                .ok_or(Failure::Unknown)?;
            remember = custom;
            Ok(hit)
        }
        .await;
        if self.step("link",json!({"exercise":e["id"],"remote":result.as_ref().ok().filter(|_|remember),"refused":refused})).await?!=true{return Err(Failure::Busy)}
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn match_only_compatible_exercises() {
        let data = json!({"templates":[{"id":"a","canonical":"x","name":"Lift","tracking":"reps_only"},{"id":"z","canonical":"x","name":"Bench","tracking":"weight_reps"},{"id":"b","name":"Lift","tracking":"weight_reps"}]});
        let e = json!({"id":"x","remembered":"custom"});
        assert_eq!(template(&data, &e, "Lift", WEIGHT, None).unwrap(), "z");
        assert_eq!(template(&data, &e, "Lift", REPS, None).unwrap(), "a");
        assert_eq!(
            template(&data, &e, "Lift", DURATION, None).unwrap(),
            "custom"
        );
        assert_eq!(
            template(&data, &Value::Null, " ＬＩＦＴ ", WEIGHT, None).unwrap(),
            "b"
        );
    }
    #[test]
    fn set_notes_and_metrics() {
        let (v, used) = group(&[
            json!({"type":"warmup","notes":" one ","reps":0}),
            json!({"notes":"one","weight_kg":1.2}),
            json!({"notes":"two","type":"unknown"}),
        ]);
        assert_eq!(v["notes"], "one\ntwo");
        assert_eq!(used, WEIGHT | REPS);
        assert_eq!(v["sets"][2]["type"], "normal");
        assert_eq!(v["sets"][0]["type"], "warmup");
        assert_eq!(
            custom(&json!({"equipment":"cable","primary":["legs"],"secondary":["legs","back"]}))["exercise"]
                ["other_muscles"],
            json!(["back"])
        );
    }
}
