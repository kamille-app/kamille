use super::*;
use ingredient::{parse, round_grams};
use regex::Regex;
use std::sync::LazyLock;
fn term(raw: &str, unit: bool) -> String {
    static NOTE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)[,;:+]| - | – |\b(?:plus|torn|cut into|cut in|divided|softened|melted|at room temperature|such as|if needed|if desired|to taste|for serving|for garnish|for the|to serve|optional|see note)\b").unwrap()
    });
    static OMIT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:small|medium|large|extra|fresh|freshly|finely|roughly|coarsely|chopped|diced|sliced|grated|peeled|boneless|crushed|about|approx\.?|approximately|of|packed|lightly|firmly|loosely|heaping|heaped|level|pure|pack|packs|packet|packets|ball|balls|good quality|good-quality)\b").unwrap()
    });
    static BRACKET: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\([^)]*\)|\[[^\]]*\]").unwrap());
    let plain = BRACKET.replace_all(raw, " ");
    let first = NOTE.split(&plain).next().unwrap_or_default();
    let cleaned = OMIT.replace_all(first, " ");
    let mut words = cleaned
        .split(|c: char| !(c.is_alphanumeric() || c == '&' || c == '\''))
        .filter(|s| !s.is_empty())
        .peekable();
    let mut selected = vec![];
    while let Some(w) = words.next() {
        if !unit && w.eq_ignore_ascii_case("whole") {
            continue;
        }
        if matches!(w.to_ascii_lowercase().as_str(), "minced" | "ground")
            && !words.peek().is_some_and(|n| {
                matches!(
                    n.to_ascii_lowercase().as_str(),
                    "beef"
                        | "pork"
                        | "chicken"
                        | "turkey"
                        | "lamb"
                        | "veal"
                        | "bison"
                        | "venison"
                        | "meat"
                        | "sausage"
                )
            })
        {
            continue;
        }
        if w.eq_ignore_ascii_case("or") && !selected.is_empty() {
            break;
        }
        selected.push(w);
    }
    let s = selected.join(" ");
    food_names::cut(
        if s.encode_utf16().count() < 2 {
            plain.trim()
        } else {
            &s
        },
        100,
    )
    .to_owned()
}
fn candidate(f: &Value) -> Value {
    let servings: Vec<_> = f["servings"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| json!({"label":s["label"],"gramWeight":s["gramWeight"]}))
        .collect();
    json!({"foodId":f["id"],"name":f["name"],"brand":f["brand"],"source":f["source"],"servings":servings,
        "per100g":{"caloriesKcal":f["caloriesKcal"],"proteinG":f["proteinG"],"carbsG":f["carbsG"],"fatG":f["fatG"],"fiberG":f["fiberG"]}})
}
fn amount(v: &Value) -> Option<f64> {
    v.as_str()?.parse().ok()
}
pub(in crate::public) fn grams(
    parsed: &Value,
    food: &Value,
) -> Option<(f64, &'static str, String)> {
    let range = !parsed["amountMax"].is_null();
    if let Some(n) = parsed["writtenGrams"].as_f64() {
        return Some(if range {
            (n, "estimate", "The middle of the range given".into())
        } else {
            (n, "weight", "Weight from the line".into())
        });
    }
    if food["source"] == "recipe" {
        return None;
    }
    let low = amount(&parsed["amount"])?;
    let n = (low + amount(&parsed["amountMax"]).unwrap_or(low)) / 2.;
    let unit = parsed["unit"].as_str().unwrap_or_default();
    for s in food["servings"].as_array().into_iter().flatten() {
        let Some(label) = s["label"].as_str() else {
            continue;
        };
        let Some(stated) = parse(label, Value::Null) else {
            continue;
        };
        let servings = amount(&stated["amount"]).unwrap_or(1.);
        let Some(per) = s["gramWeight"].as_f64().filter(|_| servings > 0.) else {
            continue;
        };
        let single = label.to_ascii_lowercase();
        let matches = if unit.is_empty() {
            stated["unit"].is_null()
                && single.split_whitespace().any(|w| {
                    matches!(
                        w,
                        "piece"
                            | "fruit"
                            | "whole"
                            | "each"
                            | "item"
                            | "small"
                            | "medium"
                            | "large"
                            | "slice"
                            | "clove"
                    )
                })
        } else {
            stated["unit"] == unit || single == unit
        };
        if matches {
            let grams = round_grams(n * per / servings);
            return Some(if range {
                (
                    grams,
                    "estimate",
                    format!("Estimated from the food's \"{label}\" serving"),
                )
            } else {
                (
                    grams,
                    "serving",
                    format!("From the food's \"{label}\" serving"),
                )
            });
        }
    }
    let factor = match unit {
        "ml" => 1.,
        "cl" => 10.,
        "dl" => 100.,
        "l" => 1000.,
        "tsp" => 5.,
        "tbsp" => 15.,
        "fl oz" => 29.5735,
        "cup" => 240.,
        "pint" => 473.176,
        "quart" => 946.353,
        "pinch" => 0.4,
        "dash" => 0.6,
        _ => return None,
    };
    let note = if matches!(unit, "dash" | "pinch") {
        format!("Estimated: a {unit} is about {factor} g")
    } else {
        "Estimated as 1 g per ml".into()
    };
    Some((round_grams(n * factor), "estimate", note))
}
pub(super) async fn suggest(
    State(reader): State<PgPool>,
    Extension(user): Extension<User>,
    Input { fields, .. }: Input<false>,
) -> Web {
    find::<false>(reader, user, fields).await
}
pub(in crate::public) async fn find<const APP: bool>(
    reader: PgPool,
    user: User,
    mut fields: Fields,
) -> Web {
    if APP {
        fields.retain(|k, v| !v.is_null() || !matches!(k.as_str(), "query" | "recipeId"));
    }
    let line = optional_text(&fields, "text", 300)
        .filter(|s| !s.is_empty())
        .ok_or_else(bad)?;
    let parsed = parse(line, Value::Null).ok_or_else(bad)?;
    let query = if fields.contains_key("query") {
        optional_text(&fields, "query", 100)
            .filter(|s| !s.is_empty())
            .ok_or_else(bad)?
            .to_owned()
    } else {
        term(
            parsed["name"].as_str().unwrap_or_default(),
            !parsed["unit"].is_null(),
        )
    };
    let recipe = fields
        .get("recipeId")
        .map(|v| v.as_str().and_then(parse_uuid).ok_or_else(bad))
        .transpose()?;
    let (mut food, sources) = if query.encode_utf16().count() >= 2 {
        providers::find(reader, user, &query).await?
    } else {
        (vec![], vec![])
    };
    food.retain(|f| {
        recipe.is_none()
            || f["source"] != "recipe"
            || f["externalId"].as_str().and_then(parse_uuid) != recipe
    });
    food.truncate(16);
    let (rank, best) = crate::recipe_preview::rank_foods(&query, &food);
    if APP {
        let item =
            |i: usize, first: bool| {
                let f = &food[i];
                let mut value = crate::public::app_nutrition::foods::food(f)?;
                if first {
                    value = json!({"food":value});
                }
                let amount = grams(&parsed, &candidate(f));
                value["grams"] = json!(amount.as_ref().map(|a| a.0));
                value["gramsSource"] = json!(amount.as_ref().map(|a| a.1));
                value["gramsNote"] =
                    json!(
                        amount.map(|a| a.2).or_else(|| (f["source"] == "recipe")
                            .then(|| "Enter the grams: a recipe is only counted by weight."
                                .to_owned()))
                    );
                Some(value)
            };
        let others = rank
            .iter()
            .copied()
            .filter(|i| Some(*i) != best)
            .take(8)
            .filter_map(|i| item(i, false))
            .collect::<Vec<_>>();
        return Ok(Json(json!({"text":parsed["text"],"best":best.and_then(|i|item(i,true)),"others":others,"sources":sources})).into_response());
    }
    let candidates = rank
        .iter()
        .take(8)
        .map(|i| candidate(&food[*i]))
        .collect::<Vec<_>>();
    let best = best.map(|i| candidate(&food[i])).unwrap_or_default();
    let mut note = if best["source"] == "recipe" {
        json!("Enter the grams: a recipe is only counted by weight.")
    } else {
        Value::Null
    };
    let mut matched = Value::Null;
    if !best.is_null()
        && let Some((n, from, message)) = grams(&parsed, &best)
    {
        note = json!(message);
        let name = best["name"].as_str().ok_or_else(failed)?;
        let full = best["brand"]
            .as_str()
            .filter(|b| !b.is_empty())
            .map_or_else(|| name.to_owned(), |brand| format!("{name} ({brand})"));
        matched = json!({"foodId":best["foodId"],"foodName":full,"foodSource":best["source"],"per100g":best["per100g"],"grams":n,"gramsSource":from});
    }
    let mut suggestion = json!({"text":parsed["text"],"amount":amount(&parsed["amount"]),"amountMax":amount(&parsed["amountMax"]),
        "unit":parsed["unit"],"name":parsed["name"],"searchTerm":query,"match":matched,"best":best,"gramsNote":note,"candidates":candidates});
    if let Some(status) = ["no_answer", "not_asked"]
        .iter()
        .find(|s| sources.iter().any(|src| src["status"] == **s))
    {
        suggestion["incomplete"] = json!(status);
    }
    Ok(Json(json!({"suggestion":suggestion})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn weights_and_recipes() {
        assert_eq!(term("fresh cilantro, finely chopped", true), "cilantro");
        assert_eq!(term("minced beef", false), "minced beef");
        let line = parse("2 cups rice", Value::Null).unwrap();
        let mut food = json!({"source":"recipe","servings":[{"label":"1 cup","gramWeight":105}]});
        assert!(grams(&line, &food).is_none());
        food["source"] = json!("custom");
        assert_eq!(grams(&line, &food).unwrap().0, 210.);
        assert_eq!(
            grams(&parse("2-4 kg rice", Value::Null).unwrap(), &food)
                .unwrap()
                .0,
            3000.
        );
    }
}
