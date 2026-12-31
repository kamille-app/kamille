//! Read structured recipe metadata without executing page scripts or loading
//! linked data. Values returned to the form are plain, bounded strings.
use super::{Error, Url, fetch, html};
use crate::public::nutrition_routes::day::names::cut;
use regex::Regex;
use scraper::{ElementRef, Selector};
use serde_json::{Value, json};
use std::{
    sync::LazyLock,
    time::{Duration, Instant},
};

/// The request waits this long for a page to be read.
pub(super) const TIME: Duration = Duration::from_secs(2);
const MAX_TAGS: usize = 50_000;
const MAX_BLOCKS: usize = 40;
const MAX_BLOCK_BYTES: usize = 1_500_000;
const MAX_BLOCK_VALUES: usize = 100_000;

fn values(v: &Value) -> &[Value] {
    v.as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(v))
}
fn first(v: &Value) -> &Value {
    values(v).first().unwrap_or(&Value::Null)
}
fn plain(s: &str, max: usize, until: Instant) -> Option<String> {
    let raw = cut(s, 16_000);
    let cleaned = if raw.contains(['<', '&']) {
        html::text(raw, until)
            .ok()?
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
fn label(v: &Value, max: usize, until: Instant) -> Option<String> {
    match first(v) {
        Value::String(s) => plain(s, max, until),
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
fn duration(v: &Value, until: Instant) -> Option<u32> {
    static ISO: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^P(?:(\d+)W)?(?:(\d+)D)?(?:T(?:(\d+(?:\.\d+)?)H)?(?:(\d+(?:\.\d+)?)M)?(?:(\d+(?:\.\d+)?)S)?)?$").unwrap()
    });
    static TIME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(\d+(?:\.\d+)?)\s*(h|hrs?|hours?|m|mins?|minutes?)\b").unwrap()
    });
    let s = label(v, 500, until)?.replace(',', ".");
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
fn nutrition(v: &Value, until: Instant) -> Value {
    let n = first(v);
    let amount = |k: &str| -> Option<f64> {
        let (n, unit) = number(&label(&n[k], 500, until)?)?;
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
    json!({"caloriesKcal":c,"proteinG":p,"carbsG":b,"fatG":f,"fiberG":amount("fiberContent"),"servingSize":label(&n["servingSize"],80,until)})
}
fn lines(v: &Value, steps: bool, depth: u8, out: &mut Vec<String>, until: Instant) {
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
            lines(&item["itemListElement"], true, depth + 1, out, until);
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
            let Some(line) = plain(raw, if steps { 4000 } else { 300 }, until) else {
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
fn recipe(v: &Value, base: &Url, extra: &Fallback, format: &str, until: Instant) -> Option<Value> {
    let mut ingredients = vec![];
    let mut steps = vec![];
    lines(
        v.get("recipeIngredient").unwrap_or(&v["ingredients"]),
        false,
        0,
        &mut ingredients,
        until,
    );
    lines(&v["recipeInstructions"], true, 0, &mut steps, until);
    if ingredients.is_empty() && steps.is_empty() {
        return None;
    }
    let name = label(&v["name"], 200, until)
        .or_else(|| label(&v["headline"], 200, until))
        .or_else(|| extra.title.clone())?;
    let mut prep = duration(&v["prepTime"], until);
    let mut cook = duration(&v["cookTime"], until);
    if let Some(total) = duration(&v["totalTime"], until) {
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
        .filter_map(|v| label(v, 100, until))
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
        json!({"name":name,"description":label(&v["description"],300,until),"imageUrl":photo,
        "ingredients":ingredients,"steps":steps,"prepMinutes":prep,"cookMinutes":cook,"servings":count,
        "yieldText":rendered,"siteNutrition":nutrition(&v["nutrition"],until),"format":format}),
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
fn microdata(scope: ElementRef<'_>, until: Instant) -> Value {
    let mut out = json!({});
    for element in scope.select(&select("[itemprop]")).take(1000) {
        if Instant::now() > until {
            break;
        }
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
/// Whether a JSON text holds too many values to parse. Each list, object and
/// comma counts as one.
fn crowded(json: &str) -> bool {
    let (mut quoted, mut escaped, mut count) = (false, false, 0);
    for b in json.bytes() {
        match b {
            _ if escaped => escaped = false,
            b'\\' if quoted => escaped = true,
            b'"' => quoted = !quoted,
            b',' | b'[' | b'{' if !quoted => count += 1,
            _ => {}
        }
    }
    count > MAX_BLOCK_VALUES
}
pub(super) fn read(html: &str, base: &Url) -> Result<(Value, bool), Error> {
    read_until(html, base, Instant::now() + TIME)
}
fn read_until(html: &str, base: &Url, until: Instant) -> Result<(Value, bool), Error> {
    let found = find_recipe(html, base, until);
    // A field that ran out of time is missing, so the result is not complete.
    if Instant::now() > until {
        return Err(Error::Slow);
    }
    found
}
fn find_recipe(html: &str, base: &Url, until: Instant) -> Result<(Value, bool), Error> {
    if html.matches('<').take(MAX_TAGS + 1).count() > MAX_TAGS {
        return Err(Error::TooLarge);
    }
    let doc = html::page(html, until)?;
    let mut fallback = Fallback {
        title: None,
        picture: None,
    };
    for meta in doc.select(&select("meta[property]")).take(500) {
        let Some(val) = meta.attr("content") else {
            continue;
        };
        match meta.attr("property") {
            Some("og:title") => fallback.title = plain(val, 200, until),
            Some("og:image") => fallback.picture = image(&json!(val), base),
            _ => {}
        }
    }
    if fallback.title.is_none()
        && let Some(title) = doc.select(&select("title")).next()
    {
        fallback.title = plain(&title.text().collect::<String>(), 200, until);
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
        if seen > MAX_BLOCKS || remaining == 0 {
            cut_short = true;
            break;
        }
        let body = script.text().collect::<String>();
        if body.len() > MAX_BLOCK_BYTES || crowded(&body) {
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
            if let Some(recipe) = recipe(node, base, &fallback, "json-ld", until) {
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
    }) && let Some(recipe) = recipe(
        &microdata(scope, until),
        base,
        &fallback,
        "microdata",
        until,
    ) {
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

    fn base() -> Url {
        Url::parse("https://www.example.org/dish").unwrap()
    }
    fn block(json: &str) -> String {
        format!(r#"<script type="application/ld+json">{json}</script>"#)
    }
    const SOUP: &str = r#"{"@type":"Recipe","name":"Soup","recipeIngredient":["salt"]}"#;
    fn assert_page(html: &str, expected: Value) {
        assert_eq!(read(html, &base()).unwrap(), (expected, false));
    }
    #[test]
    fn single_object_page() {
        assert_page(
            include_str!("fixtures/object.html"),
            json!({"name":"Lentil soup","description":"A warm bowl – ready in 40 minutes .",
                "imageUrl":"https://www.example.org/pictures/soup.jpg","format":"json-ld",
                "ingredients":["200 g red lentils","1 onion","1 l stock"],
                "steps":["Chop the onion.","Simmer everything for 30 minutes."],
                "prepMinutes":10,"cookMinutes":30,"servings":4,"yieldText":"4 servings",
                "siteNutrition":{"caloriesKcal":310.0,"proteinG":18.0,"carbsG":48.0,"fatG":4.5,"fiberG":9.0,"servingSize":"1 bowl"}}),
        );
    }
    #[test]
    fn graph_page() {
        assert_page(
            include_str!("fixtures/graph.html"),
            json!({"name":"Quick flatbread","description":null,
                "imageUrl":"https://www.example.org/pictures/bread.png","format":"json-ld",
                "ingredients":["300g flour","150ml water"],
                "steps":["Mix.","Rest for 1 hour.","Fry on both sides."],
                "prepMinutes":60,"cookMinutes":15,"servings":6,"yieldText":"Serves 6","siteNutrition":null}),
        );
    }
    #[test]
    fn list_page() {
        assert_page(
            include_str!("fixtures/list.html"),
            json!({"name":"Fruit salad","description":null,"imageUrl":null,"format":"json-ld",
                "ingredients":["2 apples","1 banana","1 tbsp lemon juice"],
                "steps":["Cut the fruit.","Mix with the juice."],
                "prepMinutes":null,"cookMinutes":null,"servings":2,"yieldText":"2","siteNutrition":null}),
        );
    }
    #[test]
    fn markup_and_entities_in_text() {
        assert_page(
            include_str!("fixtures/text.html"),
            json!({"name":"Crème &amp; berries","description":null,"imageUrl":null,"format":"json-ld",
                "ingredients":["½ cup cream","200 g berries ( any kind )","salt & sugar","oven at < 100°C"],
                "steps":["Whip the cold cream.","Fold in the berries — gently.","Serve","Enjoy!"],
                "prepMinutes":null,"cookMinutes":null,"servings":null,"yieldText":null,"siteNutrition":null}),
        );
    }
    #[test]
    fn microdata_page_with_open_paragraphs_and_items() {
        assert_page(
            include_str!("fixtures/microdata.html"),
            json!({"name":"Oat biscuits","description":"Crisp & simple",
                "imageUrl":"https://www.example.org/pictures/oats.jpg","format":"microdata",
                "ingredients":["150 g oats","75 g butter","1 tbsp honey"],
                "steps":["Melt the butter. Stir in the oats and honey .","Bake for 15 minutes."],
                "prepMinutes":null,"cookMinutes":25,"servings":12,"yieldText":"12 biscuits",
                "siteNutrition":{"caloriesKcal":95.0,"proteinG":null,"carbsG":null,"fatG":5.0,"fiberG":null,"servingSize":null}}),
        );
    }
    #[test]
    fn open_graph_alone_is_not_a_recipe() {
        let page = include_str!("fixtures/open-graph.html");
        assert!(matches!(read(page, &base()), Err(Error::NoRecipe)));
        // The same tags fill in what a recipe leaves out.
        let page = page.replace(
            "</head>",
            &block(r#"{"@type":"Recipe","recipeIngredient":["salt"]}"#),
        );
        let (recipe, _) = read(&page, &base()).unwrap();
        assert_eq!(recipe["name"], "Garden notes");
        assert_eq!(
            recipe["imageUrl"],
            "https://www.example.org/pictures/garden.jpg"
        );
    }
    #[test]
    fn page_with_hundreds_of_links() {
        let links = r#"<p><a href="/a?b=1">Try <strong>this</strong></a> <em>too</em>"#.repeat(400);
        let (recipe, cut) = read(&format!("{links}{}{links}", block(SOUP)), &base()).unwrap();
        assert_eq!(recipe["ingredients"], json!(["salt"]));
        assert!(!cut);
    }
    #[test]
    fn tag_limit() {
        let page = |tags| format!("{}{}", block(SOUP), "<br>".repeat(tags - 2));
        assert!(read(&page(MAX_TAGS), &base()).is_ok());
        assert!(matches!(
            read(&page(MAX_TAGS + 1), &base()),
            Err(Error::TooLarge)
        ));
    }
    #[test]
    fn block_limits() {
        // Blocks past the limit are left out, and the answer says so.
        let small = |n| block("{}").repeat(n);
        let page = small(MAX_BLOCKS - 1) + &block(SOUP);
        assert!(!read(&page, &base()).unwrap().1);
        assert!(read(&(page + &small(1)), &base()).unwrap().1);
        let late = small(MAX_BLOCKS) + &block(SOUP);
        assert!(matches!(read(&late, &base()), Err(Error::TooLarge)));

        let sized = |n: usize| block(&format!("{SOUP}{}", " ".repeat(n - SOUP.len())));
        assert!(!read(&sized(MAX_BLOCK_BYTES), &base()).unwrap().1);
        assert!(matches!(
            read(&sized(MAX_BLOCK_BYTES + 1), &base()),
            Err(Error::TooLarge)
        ));
        let both = sized(MAX_BLOCK_BYTES + 1) + &block(SOUP);
        assert!(read(&both, &base()).unwrap().1);
    }
    #[test]
    fn value_limit() {
        // One for the list and one for each comma. Those inside text do not count.
        let list = |n: usize| format!("[{}0]", r#""a,[{\",","#.repeat(n - 1));
        assert!(!crowded(&list(MAX_BLOCK_VALUES)));
        assert!(crowded(&list(MAX_BLOCK_VALUES + 1)));
        let page = |n| block(&format!("[{SOUP},{}]", list(n)));
        // The recipe holds four more, and the list around both holds two.
        assert!(read(&page(MAX_BLOCK_VALUES - 6), &base()).is_ok());
        assert!(matches!(
            read(&page(MAX_BLOCK_VALUES - 5), &base()),
            Err(Error::TooLarge)
        ));
    }
    #[test]
    fn nesting_limit() {
        let page = |depth: usize| {
            let notes = format!("{}{}", "[".repeat(depth - 1), "]".repeat(depth - 1));
            block(&SOUP.replace('{', &format!(r#"{{"notes":{notes},"#)))
        };
        assert!(read(&page(127), &base()).is_ok());
        assert!(matches!(read(&page(128), &base()), Err(Error::NoRecipe)));
    }
    #[test]
    fn a_value_over_its_budget_is_left_out() {
        let until = Instant::now() + Duration::from_secs(60);
        let value = |n: usize| format!("salt{}", "<i></i>".repeat(n));
        assert_eq!(plain(&value(2000), 80, until).as_deref(), Some("salt"));
        let open = (0..40)
            .map(|i| format!("<b itemprop={i}>"))
            .collect::<String>();
        let long = format!("<p>{open}{}", "<p>salt".repeat(200));
        assert_eq!(plain(&long, 80, until), None);
        let recipe = json!({"@type":"Recipe","name":"Soup","description":long,"recipeIngredient":["salt",long]});
        let (recipe, _) = read(&block(&recipe.to_string()), &base()).unwrap();
        assert!(recipe["description"].is_null());
        assert_eq!(recipe["ingredients"], json!(["salt"]));
    }
    #[test]
    fn work_ends_with_the_time_for_it() {
        let past = Instant::now() - Duration::from_millis(1);
        assert!(matches!(
            read_until(&block(SOUP), &base(), past),
            Err(Error::Slow)
        ));
        // The largest page of plain text and tags stays well inside it.
        let page = format!("{}{}", block(SOUP), "<i>text</i>".repeat(24_000));
        assert!(read(&page, &base()).is_ok());
    }
}
