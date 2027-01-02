//! Keep cleaned food names and the account's stored picture keys aligned with
//! src/lib/nutrition/food-picture-match.ts. This only reads existing choices.
use regex::{Captures, Regex};
use serde_json::Value;
use std::{collections::HashSet, sync::LazyLock};
use unicode_normalization::UnicodeNormalization;

pub(crate) struct Name {
    pub key: String,
    pub name: String,
    pub looking: bool,
}

macro_rules! pattern {
    ($s:expr) => {{
        static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(&$s).unwrap());
        &*RE
    }};
}
const NUM: &str = r"(?:[0-9]+(?:[.,][0-9]+)?|[0-9]+\s*[/⁄]\s*[0-9]+|[½¼¾⅓⅔])";
const ABOUT: &str =
    r"(?:[~≈]\s*|(?:about|approx\.?|approximately|around|roughly|est\.?|estimated)\s+)?";
const MEASURE: &str = r"fl\.?\s*oz|fluid\s+ounces?|ounces?|oz|millilit(?:er|re)s?|ml|centilit(?:er|re)s?|cl|dl|lit(?:er|re)s?|l|kilograms?|kg|grams?|gr|g|milligrams?|mg|pounds?|lbs?|kcal|cal(?:ories)?|мл|л|кг|гр?|ккал";
const PORTION: &str = r"cups?|tbsps?|tablespoons?|tsps?|teaspoons?|cans?|bottles?|sticks?|slices?|pieces?|pcs?|servings?|scoops?|packets?|packs?|bars?|glass(?:es)?|bowls?|handfuls?|portions?|units?|items?|x";

pub(crate) fn cut(s: &str, max: usize) -> &str {
    let mut size = 0;
    for (i, c) in s.char_indices() {
        size += c.len_utf16();
        if size > max {
            return &s[..i];
        }
    }
    s
}

fn collapse(s: &str) -> String {
    let text = s.split_whitespace().collect::<Vec<_>>().join(" ");
    pattern!(r"\s+([,.;:)])")
        .replace_all(&text, "$1")
        .trim_matches(|c: char| c.is_whitespace() || ",.;:/-–—".contains(c))
        .to_string()
}

pub(crate) fn normalize(s: &str) -> String {
    let s = pattern!(r"(\p{Latin})\p{M}+")
        .replace_all(&s.nfkd().collect::<String>(), "$1")
        .nfc()
        .collect::<String>()
        .to_lowercase()
        .replace('ς', "σ")
        .replace('&', " and ");
    let s = pattern!(r"([0-9]),([0-9])").replace_all(&s, "$1.$2");
    let s = pattern!(r"[^\p{L}\p{M}\p{N}%.\s]+").replace_all(&s, " ");
    let s = s
        .char_indices()
        .map(|(i, c)| {
            if c == '.'
                && !(i > 0
                    && s.as_bytes()[i - 1].is_ascii_digit()
                    && s.as_bytes().get(i + 1).is_some_and(u8::is_ascii_digit))
            {
                ' '
            } else {
                c
            }
        })
        .collect::<String>();
    pattern!(r"([0-9]+(?:\.[0-9]+)?)\s*(fl\s*oz|floz|oz|ml|cl|dl|l|gr|g|kg|mg|lbs|lb|kcal)(\s|$)")
        .replace_all(&s, |caps: &Captures| {
            let unit = caps[2].split_whitespace().collect::<String>();
            format!(
                "{}{}{}",
                &caps[1],
                match unit.as_str() {
                    "gr" => "g",
                    "lbs" => "lb",
                    v => v,
                },
                &caps[3]
            )
        })
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn kept(s: &str) -> String {
    let measured = pattern!(format!(
        r"(?i)(?:^|\s){ABOUT}{NUM}\s*(?:{MEASURE}|{PORTION})\b\.?"
    ))
    .replace_all(s, " ");
    let bare = pattern!(format!(r"(?i)(?:^|\s){ABOUT}{NUM}\b")).replace_all(&measured, " ");
    let portion = pattern!(format!(r"(?i)\b(?:{PORTION})\b")).replace_all(&bare, " ");
    let words = if portion != s {
        pattern!(r"(?i)\b(?:a|an|half|halves|quarter|third|whole|full|entire|level|heaping|heaped|rounded|scant|generous|small|medium|large|big|raw|dry|uncooked|cooked|drained|prepared|edible|net|weight|wt|total|each|of|per|about|approx|approximately|around|roughly|est|estimated|package|packages|container|containers|tub|jar|box|bag|carton|weighed)\b\.?").replace_all(&portion," ")
    } else {
        portion
    };
    let cleaned = collapse(&words.replace([',', ';', '/'], " "));
    if !cleaned.chars().any(char::is_alphabetic)||pattern!(r"(?i)^(?:in|with|on|for|at|from|about|approx|approximately|around|added|plus|homemade|before|after|during)\b").is_match(&cleaned){String::new()}else{cleaned}
}

fn product(key: &str) -> bool {
    key.split_whitespace().any(|s| {
        !pattern!(r"^(?:[0-9.%]+|[0-9]+(?:\.[0-9]+)?(?:floz|oz|ml|cl|dl|l|g|kg|mg|lb|kcal))$")
            .is_match(s)
            && looking(s)
    })
}

fn several(s: &str, inside: bool) -> bool {
    let parts: Vec<_> = s
        .split([',', ';'])
        .filter(|s| !kept(s).is_empty())
        .collect();
    let counted = pattern!(format!(
        r"(?i)^\s*{ABOUT}{NUM}(?:\s*x)?\s*(?:(?:{MEASURE}|{PORTION})\.?)?\s+\p{{L}}"
    ));
    parts.iter().filter(|p| counted.is_match(p)).count() >= 2
        || (parts.len() >= 3 && (inside || !product(&normalize(&clean(parts[0]).0))))
}

fn clean(raw: &str) -> (String, bool) {
    if raw.bytes().all(|b| b.is_ascii_alphabetic() || b == b' ') {
        return (cut(&collapse(raw), 120).to_owned(), false);
    }
    let text = raw
        .nfkc()
        .filter(|c| !matches!(c, '\u{200b}'..='\u{200d}' | '\u{feff}'))
        .collect::<String>();
    let brackets = pattern!(r"[(\[{]([^()\[\]{}]*)[)\]}]");
    let punctuation = pattern!(r"[()\[\]{}]");
    let outside = brackets.replace_all(&text, " ");
    let outside = punctuation.replace_all(&outside, " ");
    let mut many = pattern!(r"(?:^|\s)\+(?:\s|$)").is_match(&text) || several(&outside, false);
    let head: HashSet<_> = normalize(outside.split([',', ';']).next().unwrap_or(""))
        .split_whitespace()
        .map(singular)
        .collect();
    let repeats = |s: &str| {
        normalize(s)
            .split_whitespace()
            .all(|w| head.contains(&singular(w)))
    };
    let s = brackets.replace_all(&text, |c: &Captures| {
        many |= several(&c[1], true);
        let t = kept(&c[1]);
        if repeats(&t) {
            " ".to_owned()
        } else {
            format!(" {t} ")
        }
    });
    let s = punctuation.replace_all(&s, " ");
    let mut pieces = s.split([',', ';']);
    let mut main = collapse(pieces.next().unwrap_or(""));
    for _ in 0..4 {
        let s = pattern!(format!(
            r"(?i)^{ABOUT}{NUM}\s*(?:{MEASURE}|{PORTION})\.?\s+(?:of\s+)?"
        ))
        .replace(&main, "");
        let s = pattern!(format!(r"(?i)^{ABOUT}{NUM}(?:\s*x)?\s+([^0-9%\s])")).replace(&s, "$1");
        let s = pattern!(format!(
            r"(?i)\s+{ABOUT}{NUM}\s*(?:{MEASURE}|{PORTION})\.?\s*$"
        ))
        .replace(&s, "");
        let next = collapse(&s);
        if next == main {
            break;
        }
        main = next;
    }
    for part in pieces.map(kept).filter(|s| !s.is_empty() && !repeats(s)) {
        main.push(' ');
        main.push_str(&part);
    }
    (cut(&collapse(&main), 120).to_owned(), many)
}

pub(crate) fn singular(word: &str) -> String {
    if word.len() <= 3
        || ["ss", "us", "is", "ous"]
            .iter()
            .any(|end| word.ends_with(end))
    {
        return word.into();
    }
    if word.len() > 4
        && let Some(stem) = word.strip_suffix("ies")
    {
        return format!("{stem}y");
    }
    if ["ches", "shes", "xes", "oes"]
        .iter()
        .any(|end| word.ends_with(end))
    {
        return word[..word.len() - 2].into();
    }
    word.strip_suffix('s').unwrap_or(word).into()
}

// For a new entry without a worker row the clients ask whether a lookup
// is expected. Keep these words in sync with looksLikeProduct.
pub(crate) fn looking(key: &str) -> bool {
    static PLAIN: LazyLock<HashSet<String>> = LazyLock::new(|| {
        let mut words: HashSet<_> = "a an and by de del des di du et for from in la le of on the to with w beverage bottle can
            carbonated drink edition energy fitness flavor flavored flavour flavoured fl
            juice multipack natural naturally oz pack pop protein shake soda sparkling
            style water".split_ascii_whitespace().map(str::to_string).collect();
        words.extend(
            "almond americano apple avocado bacon bagel baked banana bar bean beef berry black
            blueberry boiled bowl bread breast broccoli brown burger burrito butter cake
            cappuccino carrot cashew celery cereal cheddar cheese chia chicken chip
            chocolate coffee cold cooked cottage cream croissant cucumber cup dark decaf
            diet dressing dried egg espresso extra fat feta fillet fish flat free french
            fresh fried fries frozen fruit garlic grape greek green grilled ground half
            ham hard honey hot hummus ice iced jam kale ketchup kiwi large latte lean
            lemon lentil lettuce light lime low macchiato mango mashed mayo meat medium
            milk mixed mocha mozzarella muffin mushroom mustard noodle nonfat nut oat
            oatmeal oil olive omelet omelette onion orange pancake parmesan pasta peach
            peanut pear pea pepper piece pineapple pizza plain plate poached pork potato
            quinoa raspberry raw red reduced regular rice roast roasted salad salmon
            salt sandwich sauce sausage scrambled seed shrimp skim skinny slice small
            smoothie soup soy spinach steak steamed stick strawberry string sugar sushi
            sweet syrup taco tea thigh toast tofu tomato tuna turkey vanilla vegetable
            waffle walnut watermelon white whole wrap yogurt yoghurt zucchini quick add
            snack meal breakfast lunch dinner leftover homemade apricot arugula
            asparagus basil beet biscuit blackberry boneless brie brownie bun cabbage
            casserole cauliflower cherry chili cilantro clementine cod cookie corn
            couscous crab cracker cranberry crispy croissant crouton cupcake curry
            cutlet diced donut doughnut drumstick duck dumpling edamame eggplant enchilada
            fig frittata fry gouda granola gravy grapefruit guacamole herb jerky kefir
            lamb lasagna lemonade lobster mandarin meatball melon mini mint mix nacho
            naan nectarine organic parsley patty pesto pie pita plum popcorn pretzel
            provolone pudding pulp pumpkin quesadilla radish ricotta risotto roll salsa
            scallop scramble seltzer skinless sliced sour spicy squash stew stir swiss
            tangerine tart thick thin tilapia tortilla unsalted unsweetened veal veggie
            wing"
                .split_ascii_whitespace()
                .map(singular),
        );
        words
    });
    key.split_ascii_whitespace()
        .any(|word| word.len() > 1 && !PLAIN.contains(&singular(word)))
}

pub(crate) fn view(entry: &Value) -> Name {
    let (mut name, many) = clean(entry["foodName"].as_str().unwrap_or(""));
    let (brand, _) = clean(entry["brand"].as_str().unwrap_or(""));
    let mut key = normalize(&name);
    let b = normalize(&brand);
    if !b.is_empty() && !format!(" {key} ").contains(&format!(" {b} ")) {
        name = cut(&collapse(&format!("{brand} {name}")), 120).to_owned();
        key = normalize(&name);
    }
    Name {
        looking: !many && product(&key),
        key: cut(&key, 160).trim().to_owned(),
        name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portions_and_brand_names_match_the_worker() {
        for (name, want) in [
            ("3 hard-boiled eggs", "hard boiled eggs"),
            ("2% milk (1/2 cup, in coffee)", "2% milk"),
            ("Cherry tomatoes (10, ~170 g)", "cherry tomatoes"),
            ("Грузинский лимонад (0,5 л)", "грузинский лимонад"),
            ("Café & milk", "cafe and milk"),
            (
                "Fairlife Core Power Elite 42 g Strawberry",
                "fairlife core power elite 42g strawberry",
            ),
            (
                "IZZE sparkling juice, 8.4 fl oz (cherry lime)",
                "izze sparkling juice cherry lime",
            ),
            ("2x Celsius lemon lime", "celsius lemon lime"),
        ] {
            assert_eq!(view(&serde_json::json!({"foodName":name})).key, want);
        }
    }

    #[test]
    fn generic_names_and_plurals_skip_the_initial_product_lookup() {
        for key in [
            "boiled eggs",
            "berries and peaches",
            "coffee with milk",
            "quick add",
            "water",
        ] {
            assert!(!looking(key), "{key}");
        }
        assert!(looking("example tea"));
        assert!(looking("celsius lemon lime"));
    }
}
