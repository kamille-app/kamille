//! Read structured recipe metadata without executing page scripts or loading
//! linked data. Values returned to the form are plain, bounded strings.
use super::{Error, Url, fetch};
use crate::public::nutrition_routes::day::names::cut;
use regex::Regex;
use scraper::{ElementRef, Html, Selector};
use serde_json::{Value, json};
use std::sync::LazyLock;

fn values(v: &Value) -> &[Value] {
    v.as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(v))
}
fn first(v: &Value) -> &Value {
    values(v).first().unwrap_or(&Value::Null)
}
fn plain(s: &str, max: usize) -> Option<String> {
    let raw = cut(s, 16_000);
    let cleaned = if raw.contains(['<', '&']) {
        Html::parse_fragment(raw)
            .root_element()
            .text()
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        raw.to_owned()
    };
    let clean = cleaned
        .replace('\0', "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (!clean.is_empty()).then(|| cut(&clean, max).to_owned())
}
fn label(v: &Value, max: usize) -> Option<String> {
    match first(v) {
        Value::String(s) => plain(s, max),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
fn image(v: &Value, base: &Url) -> Option<String> {
    values(v).iter().take(10).find_map(|x| {
        let path = x
            .as_str()
            .or_else(|| x["url"].as_str())
            .or_else(|| x["contentUrl"].as_str())?;
        let url = base.join(path.trim()).ok()?;
        fetch::host(&url).ok()?;
        (url.as_str().len() <= 2000).then(|| url.to_string())
    })
}
fn duration(v: &Value) -> Option<u32> {
    static ISO: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^P(?:(\d+)W)?(?:(\d+)D)?(?:T(?:(\d+(?:\.\d+)?)H)?(?:(\d+(?:\.\d+)?)M)?(?:(\d+(?:\.\d+)?)S)?)?$").unwrap()
    });
    static TIME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(\d+(?:\.\d+)?)\s*(h|hrs?|hours?|m|mins?|minutes?)\b").unwrap()
    });
    let s = label(v, 500)?.replace(',', ".");
    let n = if let Some(c) = ISO.captures(&s) {
        (1..=5)
            .zip([10_080., 1440., 60., 1., 1. / 60.])
            .map(|(i, n)| {
                c.get(i)
                    .map_or(0., |m| m.as_str().parse::<f64>().unwrap_or_default() * n)
            })
            .sum::<f64>()
    } else if let Ok(n) = s.parse::<f64>() {
        n
    } else {
        let mut time = TIME.captures_iter(&s).peekable();
        time.peek()?;
        time.map(|c| {
            c[1].parse::<f64>().unwrap_or_default()
                * if c[2].starts_with(['h', 'H']) {
                    60.
                } else {
                    1.
                }
        })
        .sum()
    };
    (0.0..=10080.).contains(&n).then(|| n.round() as u32)
}
fn number(s: &str) -> Option<(f64, String)> {
    static NUM: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"([0-9]+(?:[,.][0-9]+)?)\s*([A-Za-z]*)").unwrap());
    let c = NUM.captures(s)?;
    Some((
        c[1].replace(',', ".").parse().ok()?,
        c[2].to_ascii_lowercase(),
    ))
}
fn nutrition(v: &Value) -> Value {
    let n = first(v);
    let amount = |k: &str| -> Option<f64> {
        let (n, unit) = number(&label(&n[k], 500)?)?;
        if k == "calories" {
            let val = if unit.starts_with("kj") { n / 4.184 } else { n };
            (val > 0. && val <= 5000.).then(|| val.round())
        } else {
            let val = if unit == "mg" { n / 1000. } else { n };
            (val <= 1000.).then(|| (val * 10.).round() / 10.)
        }
    };
    let c = amount("calories");
    let p = amount("proteinContent");
    let f = amount("fatContent");
    let b = amount("carbohydrateContent");
    if [c, p, f, b].iter().all(Option::is_none) {
        return Value::Null;
    }
    json!({"caloriesKcal":c,"proteinG":p,"carbsG":b,"fatG":f,"fiberG":amount("fiberContent"),"servingSize":label(&n["servingSize"],80)})
}
fn lines(v: &Value, steps: bool, depth: u8, out: &mut Vec<String>) {
    static SPLIT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\r?\n|<br\s*/?>|</(?:p|li)>").unwrap());
    static PREFIX: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^\s*(?:step\s+)?\d+[:.)]\s+").unwrap());
    if depth > 8 {
        return;
    }
    for item in values(v).iter().take(500) {
        if out.len() >= 100 {
            break;
        }
        if steps && !item["itemListElement"].is_null() {
            lines(&item["itemListElement"], true, depth + 1, out);
            continue;
        }
        let Some(s) = item
            .as_str()
            .or_else(|| item["text"].as_str())
            .or_else(|| item["name"].as_str())
            .or_else(|| item["value"].as_str())
        else {
            continue;
        };
        for raw in SPLIT.split(s).take(500) {
            let Some(line) = plain(raw, if steps { 4000 } else { 300 }) else {
                continue;
            };
            let text = if steps {
                PREFIX.replace(&line, "").into_owned()
            } else {
                line.trim_start_matches(['•', '‣', '▪']).trim().to_string()
            };
            if !text.is_empty() && (!steps || out.last() != Some(&text)) {
                out.push(text);
            }
            if out.len() >= 100 {
                break;
            }
        }
    }
}
struct Fallback {
    title: Option<String>,
    picture: Option<String>,
}
fn recipe(v: &Value, base: &Url, extra: &Fallback, format: &str) -> Option<Value> {
    let mut ingredients = vec![];
    let mut steps = vec![];
    lines(
        v.get("recipeIngredient").unwrap_or(&v["ingredients"]),
        false,
        0,
        &mut ingredients,
    );
    lines(&v["recipeInstructions"], true, 0, &mut steps);
    if ingredients.is_empty() && steps.is_empty() {
        return None;
    }
    let name = label(&v["name"], 200)
        .or_else(|| label(&v["headline"], 200))
        .or_else(|| extra.title.clone())?;
    let mut prep = duration(&v["prepTime"]);
    let mut cook = duration(&v["cookTime"]);
    if let Some(total) = duration(&v["totalTime"]) {
        match (prep, cook) {
            (None, None) => cook = Some(total),
            (Some(p), None) if p < total => cook = Some(total - p),
            (None, Some(c)) if c < total => prep = Some(total - c),
            _ => {}
        }
    }
    let yields = values(v.get("recipeYield").unwrap_or(&v["yield"]))
        .iter()
        .take(10)
        .filter_map(|v| label(v, 100))
        .collect::<Vec<_>>();
    let rendered = yields
        .iter()
        .find(|s| s.to_lowercase().contains("serv"))
        .or_else(|| yields.first());
    let count = rendered
        .and_then(|s| number(s))
        .map(|(n, _)| n.round() as u32)
        .filter(|n| (1..=100).contains(n));
    let photo = image(&v["image"], base)
        .or_else(|| image(&v["thumbnailUrl"], base))
        .or_else(|| extra.picture.clone());
    Some(
        json!({"name":name,"description":label(&v["description"],300),"imageUrl":photo,
        "ingredients":ingredients,"steps":steps,"prepMinutes":prep,"cookMinutes":cook,"servings":count,
        "yieldText":rendered,"siteNutrition":nutrition(&v["nutrition"]),"format":format}),
    )
}
fn is_recipe(s: &str) -> bool {
    s.rsplit(['/', ':', '#'])
        .next()
        .is_some_and(|v| v.eq_ignore_ascii_case("recipe"))
}
fn find<'a>(v: &'a Value, depth: usize, remaining: &mut usize, nodes: &mut Vec<&'a Value>) {
    if depth > 10 || *remaining == 0 || nodes.len() >= 20 {
        return;
    }
    *remaining -= 1;
    if values(&v["@type"])
        .iter()
        .any(|t| t.as_str().is_some_and(is_recipe))
    {
        nodes.push(v);
    }
    if let Some(obj) = v.as_object() {
        for child in obj.values() {
            find(child, depth + 1, remaining, nodes);
        }
    } else if let Some(a) = v.as_array() {
        for child in a {
            find(child, depth + 1, remaining, nodes);
        }
    }
}
fn select(css: &str) -> Selector {
    Selector::parse(css).expect("static recipe selector")
}
fn microdata(scope: ElementRef<'_>) -> Value {
    let mut out = json!({});
    for element in scope.select(&select("[itemprop]")).take(1000) {
        let Some(keys) = element.attr("itemprop") else {
            continue;
        };
        for key in keys.split_ascii_whitespace().take(5) {
            if !matches!(
                key,
                "name"
                    | "description"
                    | "image"
                    | "recipeIngredient"
                    | "ingredients"
                    | "recipeInstructions"
                    | "prepTime"
                    | "cookTime"
                    | "totalTime"
                    | "recipeYield"
                    | "calories"
                    | "proteinContent"
                    | "fatContent"
                    | "fiberContent"
                    | "carbohydrateContent"
                    | "servingSize"
            ) {
                continue;
            }
            let content = ["content", "datetime", "src", "href", "value"]
                .iter()
                .find_map(|k| element.attr(k))
                .map(|s| cut(s, 4000).to_string())
                .unwrap_or_else(|| {
                    element
                        .text()
                        .take(100)
                        .map(|s| cut(s, 4000))
                        .collect::<Vec<_>>()
                        .join(" ")
                });
            let content = cut(&content, 4000);
            if matches!(
                key,
                "recipeIngredient" | "ingredients" | "recipeInstructions"
            ) {
                if !out[key].is_array() {
                    out[key] = json!([]);
                }
                let list = out[key].as_array_mut().unwrap();
                if list.len() < 100 {
                    list.push(json!(content));
                }
            } else if matches!(
                key,
                "calories"
                    | "proteinContent"
                    | "fatContent"
                    | "fiberContent"
                    | "carbohydrateContent"
                    | "servingSize"
            ) {
                out["nutrition"][key] = json!(content);
            } else if out[key].is_null() {
                out[key] = json!(content);
            }
        }
    }
    out
}
pub(super) fn read(html: &str, base: &Url) -> Result<(Value, bool), Error> {
    if html.matches('<').take(50_001).count() > 50_000 {
        return Err(Error::TooLarge);
    }
    let doc = Html::parse_document(html);
    let mut fallback = Fallback {
        title: None,
        picture: None,
    };
    for meta in doc.select(&select("meta[property]")).take(500) {
        let Some(val) = meta.attr("content") else {
            continue;
        };
        match meta.attr("property") {
            Some("og:title") => fallback.title = plain(val, 200),
            Some("og:image") => fallback.picture = image(&json!(val), base),
            _ => {}
        }
    }
    if fallback.title.is_none()
        && let Some(title) = doc.select(&select("title")).next()
    {
        fallback.title = plain(&title.text().collect::<String>(), 200);
    }
    let mut cut_short = false;
    let mut remaining = 5000;
    let mut best = None;
    let mut most = 0;
    let mut seen = 0;
    for script in doc.select(&select("script[type]")) {
        if !script.attr("type").is_some_and(|s| {
            s.trim()
                .to_ascii_lowercase()
                .starts_with("application/ld+json")
        }) {
            continue;
        }
        seen += 1;
        if seen > 40 || remaining == 0 {
            cut_short = true;
            break;
        }
        let body = script.text().collect::<String>();
        if body.len() > 1_500_000 {
            cut_short = true;
            continue;
        }
        let raw = body
            .trim()
            .trim_start_matches("<!--")
            .trim_end_matches("-->")
            .trim()
            .trim_end_matches(';');
        let Ok(data) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        let mut nodes = vec![];
        find(&data, 0, &mut remaining, &mut nodes);
        for node in nodes {
            if let Some(recipe) = recipe(node, base, &fallback, "json-ld") {
                let count = recipe["ingredients"].as_array().map_or(0, Vec::len)
                    + recipe["steps"].as_array().map_or(0, Vec::len);
                if count > most {
                    best = Some(recipe);
                    most = count;
                }
            }
        }
    }
    if let Some(recipe) = best {
        return Ok((recipe, cut_short || remaining == 0));
    }
    if let Some(scope) = doc.select(&select("[itemscope][itemtype]")).find(|e| {
        e.attr("itemtype")
            .is_some_and(|s| s.split_whitespace().any(is_recipe))
    }) && let Some(recipe) = recipe(&microdata(scope), base, &fallback, "microdata")
    {
        return Ok((recipe, cut_short));
    }
    if cut_short || remaining == 0 {
        return Err(Error::TooLarge);
    }
    if [
        "cf-chl-",
        "captcha",
        "Verify you are human",
        "Just a moment...",
    ]
    .iter()
    .any(|s| html.contains(s))
    {
        return Err(Error::Refused);
    }
    Err(Error::NoRecipe)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn structured_recipe() {
        let base = Url::parse("https://www.example.org/dish").unwrap();
        let page = r#"<script type="application/ld+json">{"@graph":[{"@type":"Recipe","name":"Beans &amp; rice","recipeIngredient":["100g rice","1 can beans"],"recipeInstructions":[{"@type":"HowToStep","text":"1. Wash."}],"recipeYield":"4 servings","nutrition":{"calories":"418.4 kJ"},"image":{"url":"/dish.png"},"prepTime":"PT20M","totalTime":"PT1H"}]}</script>"#;
        let (v, cut) = read(page, &base).unwrap();
        assert!(!cut);
        assert_eq!(v["name"], "Beans & rice");
        assert_eq!(v["siteNutrition"]["caloriesKcal"], 100.);
        assert_eq!(v["servings"], 4);
        assert_eq!(v["steps"][0], "Wash.");
        assert_eq!(v["imageUrl"], "https://www.example.org/dish.png");
        assert_eq!(v["cookMinutes"], 40);
    }
    #[test]
    fn microdata_and_private_image() {
        let base = Url::parse("https://www.example.org/dish").unwrap();
        let page = r#"<article itemscope itemtype="https://schema.org/Recipe"><h1 itemprop="name">Bread</h1><img itemprop="image" src="http://127.0.0.1/pic"><span itemprop="recipeIngredient">100g flour</span></article>"#;
        let (v, _) = read(page, &base).unwrap();
        assert_eq!(v["format"], "microdata");
        assert_eq!(v["name"], "Bread");
        assert!(v["imageUrl"].is_null());
    }
}
