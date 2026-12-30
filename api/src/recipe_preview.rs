//! These signed POSTs are read-only. No operation claims, writes or network
//! requests. Bun owns provider access, page parsing, image handling and grams.
use regex::Regex;
use serde::Deserialize;
use serde_json::Value;
use std::{collections::HashSet, sync::LazyLock};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ingredients {
    term: String,
    foods: Vec<Food>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Food {
    name: String,
    source: String,
    branded: bool,
}

// The gateway lowercases with the same Unicode rules as the web form.
fn words(value: &str) -> Vec<&str> {
    value
        .split(|c: char| {
            !(c.is_ascii_lowercase() || c.is_ascii_digit() || ('À'..='ɏ').contains(&c))
        })
        .filter(|word| word.chars().count() >= 2)
        .map(|word| {
            if word.chars().count() > 3 && word.ends_with('s') && !word.ends_with("ss") {
                &word[..word.len() - 1]
            } else {
                word
            }
        })
        .collect()
}

fn plain(word: &str) -> bool {
    matches!(
        word,
        "raw" | "whole" | "fresh" | "plain" | "uncooked" | "unprepared" | "regular"
    )
}

fn meaningful<'a>(words: &[&'a str]) -> HashSet<&'a str> {
    words
        .iter()
        .copied()
        .filter(|word| {
            !plain(word) && !matches!(*word, "small" | "medium" | "large" | "extra" | "big")
        })
        .collect()
}

fn score(wanted: &[&str], have: &[&str], food: &Food) -> f64 {
    let shared = wanted
        .iter()
        .filter(|word| have.iter().any(|name| name.starts_with(**word)))
        .count();
    if shared == 0 {
        return 0.;
    }
    let extra = have
        .iter()
        .filter(|name| !plain(name) && !wanted.iter().any(|word| name.starts_with(word)))
        .count();
    let mut score = shared as f64 / wanted.len() as f64 * 10. - extra as f64 * 0.4;
    if wanted.contains(&have[0]) {
        score += 1.;
    }
    score += match food.source.as_str() {
        "custom" => 2.,
        "usda" => 1.,
        _ => 0.,
    };
    if food.branded {
        score -= 0.5;
    }
    score
}

pub(crate) fn rank_foods(term: &str, foods: &[Value]) -> (Vec<usize>, Option<usize>) {
    ordered(Ingredients {
        term: term.to_lowercase(),
        foods: foods
            .iter()
            .map(|row| Food {
                name: row["name"].as_str().unwrap_or_default().to_lowercase(),
                source: row["source"].as_str().unwrap_or_default().to_owned(),
                branded: row["brand"].as_str().is_some_and(|s| !s.is_empty()),
            })
            .collect(),
    })
}

fn ordered(input: Ingredients) -> (Vec<usize>, Option<usize>) {
    let wanted = words(&input.term);
    let required = meaningful(&wanted);
    let mut ranked = input
        .foods
        .iter()
        .enumerate()
        .map(|(index, food)| {
            let have = words(&food.name);
            let recipe = food.source == "recipe";
            let eligible = !recipe || (!required.is_empty() && required == meaningful(&have));
            (index, score(&wanted, &have, food), recipe, eligible)
        })
        .collect::<Vec<_>>();
    // Keep search order for equal scores within each group.
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.2.cmp(&b.2)));
    let best = ranked
        .iter()
        .find(|entry| entry.1 > 0. && entry.3)
        .map(|entry| entry.0);
    let order = ranked.iter().map(|entry| entry.0).collect::<Vec<_>>();
    (order, best)
}

pub(crate) fn tracking(name: &str) -> bool {
    static TRACKING: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"^(?:(?:utm|mtm|hsa|at|gad|mc|vero|oly)_[a-z0-9_]*|pk_campaign|pk_kwd|pk_source|pk_medium|pk_content|cmpid|s_cid|_ga|_gl|gclid|gclsrc|dclid|gbraid|wbraid|srsltid|fbclid|msclkid|igshid|igsh|twclid|ttclid|yclid|epik|_hsenc|_hsmi|mkt_tok|_ke|_kx|ref|ref_src|ref_url|share|smid)$"
    ).unwrap()
    });
    TRACKING.is_match(&name.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rank_preserves_ties_and_only_leads_with_a_same_name_recipe() {
        let food = |name: &str, source: &str| Food {
            name: name.to_owned(),
            source: source.to_owned(),
            branded: false,
        };
        let input = Ingredients {
            term: "eggs".into(),
            foods: vec![
                food("eggplant", "recipe"),
                food("ham", "custom"),
                food("eggplant", "open_food_facts"),
                food("eggplant", "open_food_facts"),
            ],
        };
        assert_eq!(ordered(input), (vec![2, 3, 0, 1], Some(2)));
        let input = Ingredients {
            term: "eggs".into(),
            foods: vec![
                food("eggplant", "recipe"),
                food("fresh small egg", "recipe"),
            ],
        };
        assert_eq!(ordered(input), (vec![0, 1], Some(1)));
        let input = Ingredients {
            term: "egg".into(),
            foods: vec![food("eggplant", "recipe"), food("ham", "custom")],
        };
        assert_eq!(ordered(input), (vec![0, 1], None));
        assert_eq!(
            words("tortillas tomatoes glass cafés"),
            vec!["tortilla", "tomatoe", "glass", "café"]
        );
    }
}
