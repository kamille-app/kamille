//! The editor sends plain text and an optional nutrition match. Derive
//! portions and the written weight here, never from client-supplied columns.
use super::*;
use regex::Regex;
use std::sync::LazyLock;

fn unit(raw: &str) -> Option<&'static str> {
    if raw == "T" {
        return Some("tbsp");
    }
    Some(match raw.to_ascii_lowercase().as_str() {
        "t" => "tsp",
        "fl oz" => "fl oz",
        "g" | "gr" | "gram" | "grams" | "gramme" | "grammes" => "g",
        "kg" | "kgs" | "kilo" | "kilos" | "kilogram" | "kilograms" => "kg",
        "mg" | "milligram" | "milligrams" => "mg",
        "oz" | "ounce" | "ounces" => "oz",
        "lb" | "lbs" | "pound" | "pounds" => "lb",
        "ml" | "milliliter" | "milliliters" | "millilitre" | "millilitres" => "ml",
        "cl" => "cl",
        "dl" => "dl",
        "l" | "liter" | "liters" | "litre" | "litres" => "l",
        "tsp" | "tsps" | "teaspoon" | "teaspoons" => "tsp",
        "tbsp" | "tbsps" | "tbs" | "tbl" | "tablespoon" | "tablespoons" => "tbsp",
        "cup" | "cups" => "cup",
        "pint" | "pints" | "pt" => "pint",
        "quart" | "quarts" | "qt" => "quart",
        "pinch" | "pinches" => "pinch",
        "dash" | "dashes" => "dash",
        "clove" | "cloves" => "clove",
        "can" | "cans" => "can",
        "tin" | "tins" => "tin",
        "jar" | "jars" => "jar",
        "pack" | "packs" | "package" | "packages" | "packet" | "packets" => "pack",
        "bottle" | "bottles" => "bottle",
        "slice" | "slices" => "slice",
        "piece" | "pieces" => "piece",
        "handful" | "handfuls" => "handful",
        "bunch" | "bunches" => "bunch",
        "stick" | "sticks" => "stick",
        "sprig" | "sprigs" => "sprig",
        "stalk" | "stalks" => "stalk",
        "head" | "heads" => "head",
        "leaf" | "leaves" => "leaf",
        "fillet" | "fillets" => "fillet",
        "bag" | "bags" => "bag",
        "box" | "boxes" => "box",
        "carton" | "cartons" => "carton",
        "tub" | "tubs" => "tub",
        "sachet" | "sachets" => "sachet",
        "scoop" | "scoops" => "scoop",
        _ => return None,
    })
}
fn fraction(c: char) -> Option<f64> {
    Some(match c {
        '½' => 1. / 2.,
        '⅓' => 1. / 3.,
        '⅔' => 2. / 3.,
        '¼' => 1. / 4.,
        '¾' => 3. / 4.,
        '⅕' => 1. / 5.,
        '⅖' => 2. / 5.,
        '⅗' => 3. / 5.,
        '⅘' => 4. / 5.,
        '⅙' => 1. / 6.,
        '⅚' => 5. / 6.,
        '⅛' => 1. / 8.,
        '⅜' => 3. / 8.,
        '⅝' => 5. / 8.,
        '⅞' => 7. / 8.,
        _ => return None,
    })
}

fn weight(u: &str) -> Option<f64> {
    Some(match u {
        "g" => 1.,
        "kg" => 1000.,
        "mg" => 0.001,
        "oz" => 28.3495,
        "lb" => 453.592,
        _ => return None,
    })
}

const Q: &str = r"(?:[0-9]+(?:[.,][0-9]+)?\s*[½⅓⅔¼¾⅕⅖⅗⅘⅙⅚⅛⅜⅝⅞]|(?:[0-9]+\s+)?[0-9]+\s*/\s*[0-9]+|[0-9]+(?:[.,][0-9]+)?|[½⅓⅔¼¾⅕⅖⅗⅘⅙⅚⅛⅜⅝⅞])";
static BULLET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:[-*•·▪◦–—]\s+)?(?:\[\s*[xX ]?\s*\]\s+)?").unwrap());
static JOIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^([0-9]+)\s*(?:and|&|-)\s*([0-9]+\s*/\s*[0-9]+|[½⅓⅔¼¾⅕⅖⅗⅘⅙⅚⅛⅜⅝⅞])").unwrap()
});
static NUM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!("(?i)^({Q})(?:\\s*(?:-|–|—|to|or)\\s*({Q}))?")).unwrap());
static WORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(a couple(?: of)?|a dozen|an?|one|two|three|four|five|six|seven|eight|nine|ten|twelve|half(?: an?)?)\b").unwrap()
});
static VAGUE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:an?|some) (?:few|little|bit|splash|drizzle|knob|touch)\b").unwrap()
});
static MEASURE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(fl\.?\s*oz|[a-z]+)\.?(?:[\s(,/]|$)").unwrap());
static GROUPED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[1-9][0-9]{0,2}[.,][0-9]{3}$").unwrap());
static NOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(([^()]*)\)").unwrap());
static NOTE_WEIGHT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"(?i)({Q})(?:\s*[-–—]\s*({Q}))?\s*(kg|kgs|kilograms?|g|gr|grams?|grammes?|oz|ounces?|lb|lbs|pounds?|mg|milligrams?)\b")).unwrap()
});
static ALTERNATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"^/\s*{Q}\s*[a-zA-Z.]+\s*")).unwrap());

fn amount(raw: &str, u: Option<&str>) -> Option<f64> {
    let n = raw.replace(',', ".");
    if let Some((num, den)) = n.split_once('/') {
        let num = num.trim().replace(" and ", " ").replace(" & ", " ");
        let (whole, numerator) = num.split_once(' ').unwrap_or(("0", &num));
        let d = den.trim().parse::<f64>().ok()?;
        return (d > 0.)
            .then_some(whole.parse::<f64>().ok()? + numerator.trim().parse::<f64>().ok()? / d);
    }
    if let Some(tail) = n.chars().last().and_then(fraction) {
        let head = n[..n.char_indices().next_back()?.0].trim();
        let integer = if head.is_empty() {
            0.
        } else {
            head.parse::<f64>().ok()?
        };
        return Some(integer + tail);
    }
    let number = n.parse::<f64>().ok()?;
    if GROUPED.is_match(raw) {
        let comma = raw.contains(',');
        if matches!(u, Some("g" | "ml" | "mg")) {
            let big = (number * 1000.).round();
            let possible = big * u.and_then(weight).unwrap_or(1.) <= 20000.;
            return if comma {
                possible.then_some(big)
            } else {
                (!possible).then_some(number)
            };
        }
        if comma
            && !matches!(
                u,
                Some(
                    "kg" | "oz"
                        | "lb"
                        | "cl"
                        | "dl"
                        | "l"
                        | "tsp"
                        | "tbsp"
                        | "fl oz"
                        | "cup"
                        | "pint"
                        | "quart"
                )
            )
        {
            return None;
        }
    }
    Some(number)
}

fn word(raw: &str) -> f64 {
    match raw.to_ascii_lowercase().as_str() {
        "two" | "a couple" | "a couple of" => 2.,
        "three" => 3.,
        "four" => 4.,
        "five" => 5.,
        "six" => 6.,
        "seven" => 7.,
        "eight" => 8.,
        "nine" => 9.,
        "ten" => 10.,
        "twelve" | "a dozen" => 12.,
        "half" | "half a" | "half an" => 0.5,
        _ => 1.,
    }
}

fn inline_note(s: &str) -> (Option<&str>, &str) {
    match NOTE.captures(s).filter(|c| c.get(0).unwrap().start() == 0) {
        Some(m) => (m.get(1).map(|s| s.as_str()), s[m[0].len()..].trim_start()),
        _ => (None, s),
    }
}

fn note_weight(note: &str) -> Option<f64> {
    let capture = NOTE_WEIGHT.captures(note)?;
    let u = unit(&capture[3])?;
    let n = amount(&capture[1], Some(u))?;
    let max = capture.get(2).and_then(|v| amount(v.as_str(), Some(u)));
    Some((n + max.unwrap_or(n)) * 0.5 * weight(u)?)
}

pub(super) fn round_grams(n: f64) -> f64 {
    if n >= 10. {
        n.round()
    } else {
        (n * 10.).round() / 10.
    }
}

fn decimal(n: f64) -> String {
    let thousandths = fixed(n, 3);
    format!("{}.{:03}", thousandths / 1000, thousandths % 1000)
}

pub(in crate::public) fn parse(line: &str, matched: Value) -> Option<Value> {
    let text = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let bare = BULLET.replace(&text, "");
    let mut rest = bare.trim();
    let mut amount_value = None;
    let mut upper = None;
    let mut lower = None;
    let mut high = None;
    if let Some(c) = JOIN.captures(rest) {
        amount_value = amount(&c[1], None)
            .zip(amount(&c[2], None))
            .map(|(a, b)| a + b);
        rest = rest[c[0].len()..].trim_start();
    } else if let Some(c) = NUM.captures(rest) {
        lower = c.get(1).map(|m| m.as_str());
        high = c.get(2).map(|m| m.as_str());
        rest = rest[c[0].len()..].trim_start();
    } else if let Some(c) = WORD.captures(rest).filter(|_| !VAGUE.is_match(rest)) {
        amount_value = Some(word(&c[1]));
        rest = rest[c[0].len()..].trim_start();
    }
    let mut u = None;
    let mut grams = None;
    if lower.is_some() || amount_value.is_some() {
        let times = rest
            .strip_prefix(['x', 'X', '×'])
            .and_then(|tail| NOTE_WEIGHT.captures(tail.trim_start()))
            .filter(|c| c.get(0).unwrap().start() == 0);
        let mut per_unit = None;
        if let Some(c) = times {
            per_unit = note_weight(&c[0]);
            rest = rest
                .chars()
                .next()
                .map(|c| &rest[c.len_utf8()..])?
                .trim_start()[c[0].len()..]
                .trim_start();
        }
        let (before, after_before) = inline_note(rest);
        rest = after_before;
        if let Some(c) = MEASURE.captures(rest) {
            let mark = &c[1];
            u = if mark.to_ascii_lowercase().starts_with("fl")
                && mark.to_ascii_lowercase().ends_with("oz")
            {
                Some("fl oz")
            } else {
                unit(mark)
            };
            if u.is_some() {
                rest = rest[mark.len()..].trim_start_matches('.').trim_start()
            }
        }
        if let Some(raw) = lower {
            amount_value = amount(raw, u)
        }
        if let Some(raw) = high {
            upper = amount(raw, u)
        }
        if amount_value.is_none() || (high.is_some() && upper.is_none()) {
            u = None;
            amount_value = None;
            upper = None;
            rest = bare.trim();
        } else if let Some(n) = amount_value {
            upper = upper.filter(|m| *m > n);
            if n > 1e11 || upper.is_some_and(|m| m > 1e11) {
                return None;
            }
            let working = (n + upper.unwrap_or(n)) / 2.;
            rest = &rest[ALTERNATE.find(rest).map_or(0, |m| m.end())..];
            let (after, tail) = inline_note(rest);
            rest = tail;
            if rest.get(..3).is_some_and(|s| s.eq_ignore_ascii_case("of ")) {
                rest = rest[3..].trim_start()
            }
            let note = after
                .filter(|m| note_weight(m).is_some())
                .or(before)
                .or_else(|| NOTE.captures(rest)?.get(1).map(|s| s.as_str()));
            let written = if let Some(factor) = u.and_then(weight) {
                Some(working * factor)
            } else if let Some(g) = per_unit {
                Some(g * working)
            } else if let Some(note) = note {
                let phrase = note.to_lowercase();
                let each = phrase.contains("each")
                    || phrase.contains("per ")
                    || Some(note) == before
                    || matches!(
                        u,
                        Some(
                            "can"
                                | "tin"
                                | "jar"
                                | "pack"
                                | "bottle"
                                | "bag"
                                | "box"
                                | "carton"
                                | "tub"
                                | "sachet"
                        )
                    );
                note_weight(note).map(|g| {
                    if each && !phrase.contains("total") {
                        g * working
                    } else {
                        g
                    }
                })
            } else {
                None
            };
            grams = written
                .filter(|_| matched.is_null() && working > 0.)
                .map(round_grams);
        }
    }
    let name = if rest.is_empty() { text.as_str() } else { rest };
    Some(
        json!({"text":text,"name":super::super::day::names::cut(name,300),"amount":amount_value.map(decimal),"amountMax":upper.map(decimal),
        "unit":u,"writtenGrams":grams,"match":matched}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ingredient_parsing() {
        for (text, n, u, name, grams) in [
            (
                "- 2½ cups (300g) flour",
                json!("2.500"),
                json!("cup"),
                "flour",
                json!(300.),
            ),
            (
                "1/2 kg tomatoes",
                json!("0.500"),
                json!("kg"),
                "tomatoes",
                json!(500.),
            ),
            (
                "2 x 400 g cans tomatoes",
                json!("2.000"),
                json!("can"),
                "tomatoes",
                json!(800.),
            ),
            (
                "3-4 oz of cheese",
                json!("3.000"),
                json!("oz"),
                "cheese",
                json!(99.),
            ),
            (
                "2 (400g) tins beans",
                json!("2.000"),
                json!("tin"),
                "beans",
                json!(800.),
            ),
            (
                "1,500 g sugar",
                json!("1500.000"),
                json!("g"),
                "sugar",
                json!(1500.),
            ),
            ("salt", Value::Null, Value::Null, "salt", Value::Null),
        ] {
            let v = parse(text, Value::Null).unwrap();
            assert_eq!(v["amount"], n, "{text}");
            assert_eq!(v["unit"], u, "{text}");
            assert_eq!(v["name"], name, "{text}");
            assert_eq!(v["writtenGrams"], grams, "{text}");
        }
    }
}
