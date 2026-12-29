//! These signed POSTs are read-only. No operation claims, writes or network
//! requests. Bun owns provider access, page parsing, image handling and grams.
use crate::{ApiError, database::PREPARE, nutrition::js_trim, write_auth::VerifiedWrite};
use axum::{
    Extension, Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use regex::Regex;
use reqwest::Url;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::{collections::HashSet, sync::LazyLock};
use uuid::Uuid;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/recipes/match", post(rank))
        .route("/api/recipes/import", post(duplicates))
        .route("/api/v1/nutrition/recipes/match-ingredient", post(rank))
        .route("/api/v1/nutrition/recipes/import", post(duplicates))
}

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

async fn rank(Json(input): Json<Ingredients>) -> Result<Json<Value>, StatusCode> {
    if input.foods.len() > 16 || input.term.encode_utf16().count() > 600 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let (order, best) = ordered(input);
    Ok(Json(json!({"order":order,"best":best})))
}

#[cfg(feature = "native-auth")]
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Links {
    hosts: Vec<String>,
    fingerprints: Vec<String>,
}

pub(crate) fn tracking(name: &str) -> bool {
    static TRACKING: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"^(?:(?:utm|mtm|hsa|at|gad|mc|vero|oly)_[a-z0-9_]*|pk_campaign|pk_kwd|pk_source|pk_medium|pk_content|cmpid|s_cid|_ga|_gl|gclid|gclsrc|dclid|gbraid|wbraid|srsltid|fbclid|msclkid|igshid|igsh|twclid|ttclid|yclid|epik|_hsenc|_hsmi|mkt_tok|_ke|_kx|ref|ref_src|ref_url|share|smid)$"
    ).unwrap()
    });
    TRACKING.is_match(&name.to_ascii_lowercase())
}

// Match recipeLinkKey. Only use this fast path for ordinary ASCII addresses.
// Hand unusual stored spellings and locale-dependent parameter ordering back
// to the existing WHATWG/Intl implementation without repeating any fetch.
fn fingerprint(raw: &str) -> Option<String> {
    let raw = js_trim(raw);
    if !raw.is_ascii() || raw.contains(['\\', '\n', '\t', '\r']) {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?;
    let mut key = host.strip_prefix("www.").unwrap_or(host).to_owned();
    if let Some(port) = url.port() {
        key.push_str(&format!(":{port}"));
    }
    let path = url.path().trim_end_matches('/');
    key.push_str(if path.is_empty() { "/" } else { path });
    let mut previous = None;
    for (name, value) in url.query_pairs() {
        if tracking(&name) {
            continue;
        }
        if previous.as_ref().is_some_and(|prior| prior != &name) {
            return None;
        }
        key.push(if previous.is_some() { '&' } else { '?' });
        key.push_str(&name);
        key.push('=');
        key.push_str(&value);
        previous = Some(name);
    }
    Some(format!("{:x}", Sha256::digest(key)))
}

async fn duplicates(
    State(pool): State<PgPool>,
    Extension(actor): Extension<VerifiedWrite>,
    Json(links): Json<Links>,
) -> Result<Response, ApiError> {
    if !(1..=2).contains(&links.hosts.len())
        || !(1..=2).contains(&links.fingerprints.len())
        || links.hosts.iter().any(|host| {
            host.is_empty()
                || host.len() > 253
                || !host.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-')
                })
        })
        || links
            .fingerprints
            .iter()
            .any(|key| key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Ok(StatusCode::BAD_REQUEST.into_response());
    }
    let patterns = links
        .hosts
        .iter()
        .map(|host| format!("%{host}%"))
        .collect::<Vec<_>>();
    let rows = sqlx::query_as::<_, (Uuid, String, String)>(
        "SELECT id,name,source_url FROM public.recipes
          WHERE user_id=$1 AND source_url ILIKE ANY($2::text[])
          ORDER BY updated_at DESC,id LIMIT 200",
    )
    .bind(actor.user_id)
    .bind(patterns)
    .persistent(*PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to compare recipe links"))?;
    let mut matches = Vec::new();
    for (id, name, link) in rows {
        let Some(key) = fingerprint(&link) else {
            return Ok(
                (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response(),
            );
        };
        if links.fingerprints.contains(&key) {
            matches.push(json!({"id":id,"name":name}));
            if matches.len() == 5 {
                break;
            }
        }
    }
    Ok(Json(json!({"duplicates":matches})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_drop_tracking_but_preserve_path_case_port_and_values() {
        let key =
            fingerprint("http://WWW.example.test:8080/Pie///?utm_campaign=join&x=1+2&x=3#top");
        assert!(key.is_some());
        assert_eq!(
            key,
            fingerprint("https://example.test:8080/Pie?x=1%202&FBCLID=abc&x=3")
        );
        for link in [
            "https://example.test:8080/pie?x=1+2&x=3",
            "https://example.test/Pie?x=1+2&x=3",
            "https://example.test:8080/Pie?x=3&x=1+2",
        ] {
            assert_ne!(key, fingerprint(link));
        }
        assert_eq!(fingerprint("https://example.test/?a=1&b=2"), None);
        assert_eq!(fingerprint("https://example.test/pâté"), None);
    }

    #[tokio::test]
    async fn rank_preserves_ties_and_only_leads_with_a_same_name_recipe() {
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
        assert_eq!(
            rank(Json(input)).await.unwrap().0,
            json!({"order":[2,3,0,1],"best":2})
        );
        let input = Ingredients {
            term: "eggs".into(),
            foods: vec![
                food("eggplant", "recipe"),
                food("fresh small egg", "recipe"),
            ],
        };
        assert_eq!(
            rank(Json(input)).await.unwrap().0,
            json!({"order":[0,1],"best":1})
        );
        let input = Ingredients {
            term: "egg".into(),
            foods: vec![food("eggplant", "recipe"), food("ham", "custom")],
        };
        assert_eq!(
            rank(Json(input)).await.unwrap().0,
            json!({"order":[0,1],"best":null})
        );
        assert_eq!(
            words("tortillas tomatoes glass cafés"),
            vec!["tortilla", "tomatoe", "glass", "café"]
        );
    }
}
