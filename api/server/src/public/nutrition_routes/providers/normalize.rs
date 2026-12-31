use super::*;
use regex::Regex;

pub(super) fn text(value: &Value) -> Option<&str> {
    value
        .as_str()
        .map(js_trim)
        .filter(|s| !s.is_empty() && !s.contains('\0'))
}
fn numeric(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| text(value)?.parse().ok())
        .filter(|n| n.is_finite())
}
fn servings(weight: Option<f64>, label: Option<&str>) -> Value {
    let Some(n) = weight.filter(|n| *n > 0. && *n <= 100_000.) else {
        return json!([{"label":"100 g","gramWeight":100,"isDefault":true}]);
    };
    let label = label
        .filter(|s| s.encode_utf16().count() <= 80)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{n} g"));
    let mut list = vec![json!({"label":label,"gramWeight":n,"isDefault":true})];
    if (n - 100.).abs() >= 0.01 {
        list.push(json!({"label":"100 g","gramWeight":100}));
    }
    json!(list)
}
fn nutrients(mut food: Value, numbers: [f64; 5]) -> Option<Value> {
    if text(&food["name"])?.encode_utf16().count() > 200 {
        return None;
    }
    if text(&food["brand"]).is_some_and(|brand| brand.encode_utf16().count() > 120) {
        food["brand"] = Value::Null;
    }
    for (key, n) in ["caloriesKcal", "proteinG", "carbsG", "fatG", "fiberG"]
        .into_iter()
        .zip(numbers)
    {
        if n > if key == "caloriesKcal" { 1000. } else { 100. } {
            return None;
        }
        food[key] = json!((n.max(0.) * 100.).round() / 100.);
    }
    Some(food)
}
pub(super) fn usda(food: &Value) -> Option<Value> {
    let external = numeric(&food["fdcId"])?;
    if external.fract() != 0. || !(1.0..1e12).contains(&external) {
        return None;
    }
    let amount = |ids: &[u64]| {
        food["foodNutrients"]
            .as_array()
            .and_then(|list| {
                list.iter().find_map(|row| {
                    let nested = &row["nutrient"];
                    let id = numeric(&row["nutrientId"])
                        .or_else(|| numeric(&nested["id"]))
                        .or_else(|| numeric(&row["nutrientNumber"]))?;
                    if !ids.contains(&(id as u64)) {
                        return None;
                    }
                    let n = numeric(&row["value"]).or_else(|| numeric(&row["amount"]))?;
                    let unit = text(&row["unitName"])
                        .or_else(|| text(&nested["unitName"]))
                        .unwrap_or_default();
                    Some(
                        if ids.len() > 1 && unit.to_ascii_uppercase().contains("KJ") {
                            n / 4.184
                        } else {
                            n
                        },
                    )
                })
            })
            .unwrap_or_default()
    };
    let label = text(&food["householdServingFullText"]);
    let unit = text(&food["servingSizeUnit"])
        .unwrap_or_default()
        .to_ascii_lowercase();
    let weight = numeric(&food["servingSize"]).filter(|n| {
        matches!(unit.as_str(), "" | "g" | "grm" | "ml" | "mlt")
            && (label.is_some() || (*n - 100.).abs() > 0.01)
    });
    let fallback = weight
        .filter(|n| n.fract() != 0.)
        .map(|n| format!("{n:.1} g"));
    nutrients(
        json!({"source":"usda","id":null,"externalId":external.to_string(),
        "name":text(&food["description"])?,"brand":text(&food["brandOwner"]).or_else(||text(&food["brandName"])),
        "barcode":text(&food["gtinUpc"]).filter(|s|barcode(s)),
        "servings":servings(weight,label.or(fallback.as_deref())),"extraNutrients":null}),
        [
            amount(&[1008, 2047, 2048]),
            amount(&[1003]),
            amount(&[1005]),
            amount(&[1004]),
            amount(&[1079]),
        ],
    )
}

fn grams(product: &Value, serving: &str) -> Option<f64> {
    static GRAMS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|[^0-9.,])([0-9]+(?:[.,][0-9]+)?)\s*g\b").unwrap());
    static TIMES: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\d\s*[x×*]\s*[\d.,]").unwrap());
    static VOLUME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:^|[^a-z])(?:[mcd]?l|fl\.?\s*oz|lit(?:er|re)s?)\b").unwrap()
    });
    static WEIGHT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|[^a-z])(?:k?g|oz|lbs?)\b").unwrap());
    let mut weights = GRAMS.captures_iter(serving);
    if let Some(c) = weights.next()
        && weights.next().is_none()
        && !TIMES.is_match(serving)
        && !c[1]
            .split_once([',', '.'])
            .is_some_and(|(before, after)| before != "0" && after.len() == 3)
        && let Ok(n) = c[1].replace(',', ".").parse::<f64>()
        && n > 0.
    {
        return Some(n);
    }
    if !VOLUME.is_match(serving)
        && text(&product["serving_quantity_unit"])
            .map_or_else(|| WEIGHT.is_match(serving), |u| u.eq_ignore_ascii_case("g"))
    {
        numeric(&product["serving_quantity"])
    } else {
        None
    }
}
pub(super) fn off(product: &Value) -> Option<Value> {
    let code = text(&product["code"]).filter(|s| barcode(s))?;
    let n = &product["nutriments"];
    let amount = |k: &str| numeric(&n[k]).unwrap_or_default();
    let energy = numeric(&n["energy-kcal_100g"]).unwrap_or_else(|| {
        numeric(&n["energy-kj_100g"])
            .filter(|n| *n != 0.)
            .unwrap_or_else(|| amount("energy_100g"))
            / 4.184
    });
    let label = text(&product["serving_size"]);
    let brand = text(&product["brands"])
        .and_then(|s| s.split(',').next())
        .map(js_trim)
        .filter(|s| !s.is_empty());
    nutrients(
        json!({"source":"open_food_facts","id":null,"externalId":code,"barcode":code,
        "name":text(&product["product_name"]).or_else(||text(&product["product_name_en"]))?,"brand":brand,
        "servings":servings(grams(product,label.unwrap_or_default()),label),"extraNutrients":null}),
        [
            energy,
            amount("proteins_100g"),
            amount("carbohydrates_100g"),
            amount("fat_100g"),
            amount("fiber_100g"),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn off_gram_weights_are_not_volumes() {
        assert_eq!(grams(&json!({}), "1 biscuit (12,5 g)"), Some(12.5));
        for sample in ["2 x 15 g", "1,500 g", "30 g (28 g drained)", "125ml"] {
            assert_eq!(grams(&json!({}), sample), None);
        }
        let f=off(&json!({"code":"12345678","product_name":"Yogurt","brands":"Dairy, Ordinary","nutriments":{"energy_100g":418.4}})).unwrap();
        assert_eq!(f["caloriesKcal"], 100.);
        assert_eq!(f["brand"], "Dairy");
    }
    #[test]
    fn usda_per_hundred_grams_and_serving() {
        let f=usda(&json!({"fdcId":123,"description":"Bar","servingSize":30,"servingSizeUnit":"GRM","foodNutrients":[{"nutrient":{"id":1008,"unitName":"kJ"},"amount":418.4},{"nutrientId":1003,"value":"5.1"}]})).unwrap();
        assert_eq!(f["caloriesKcal"], 100.);
        assert_eq!(f["proteinG"], 5.1);
        assert_eq!(f["servings"][0]["gramWeight"], 30.);
        assert_eq!(f["servings"][1]["label"], "100 g");
    }
}
