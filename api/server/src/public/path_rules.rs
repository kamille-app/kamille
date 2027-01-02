//! Some rules know a route only by its path: limits, the origin check, the
//! streak and handlers that serve several routes. Such a rule stops working
//! without an error when its route moves. These tests compare them with the
//! assembled router. `api/server/tests/direct/limits.rs` exceeds the limits.
use super::inventory::{ask, mounted, offline, sample};
use super::*;
use proc_macro2::{Delimiter, TokenStream, TokenTree};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

/// Paths in the source that name one value of a parameter, or a page.
const KNOWN: [(&str, &str); 7] = [
    (
        "/.well-known/oauth-authorization-server",
        "/.well-known/{*path}",
    ),
    (
        "/.well-known/oauth-protected-resource",
        "/.well-known/{*path}",
    ),
    (
        "/.well-known/oauth-protected-resource/mcp",
        "/.well-known/{*path}",
    ),
    ("/.well-known/openid-configuration", "/.well-known/{*path}"),
    // A regular expression for the links to stored files.
    (
        "/api/files/([0-9a-f-]{36})/view",
        "/api/files/{fileId}/view",
    ),
    (
        "/api/v1/fitness/connections/hevy",
        "/api/v1/fitness/connections/{service}",
    ),
    // The page that asks for consent. The browser app serves it.
    ("/oauth/consent", "/api/oauth/consent"),
];

/// The string literals that look like a path of this API, by file.
#[derive(Default)]
struct Source {
    /// Written out in full, or up to a final slash.
    paths: BTreeMap<String, BTreeSet<String>>,
    /// Inside a macro such as `format!`, where `{...}` is a value.
    formats: BTreeMap<String, BTreeSet<String>>,
}

fn text(token: &TokenTree) -> Option<String> {
    let TokenTree::Literal(literal) = token else {
        return None;
    };
    let literal = literal.to_string();
    let raw = literal.trim_start_matches('r').trim_matches('#');
    Some(raw.strip_prefix('"')?.strip_suffix('"')?.to_owned())
}

fn texts(tokens: TokenStream) -> Vec<String> {
    tokens
        .into_iter()
        .flat_map(|token| match token {
            TokenTree::Group(group) => texts(group.stream()),
            token => text(&token).into_iter().collect(),
        })
        .collect()
}

/// The literals in the patterns of the arms of a `match`.
fn patterns(arms: TokenStream) -> Vec<String> {
    let mut found = vec![];
    let mut tokens = arms.into_iter().peekable();
    while tokens.peek().is_some() {
        let pattern = tokens
            .by_ref()
            .take_while(|t| !matches!(t, TokenTree::Punct(p) if p.as_char() == '='));
        found.extend(texts(pattern.collect()));
        tokens.next();
        let block = tokens
            .next()
            .is_some_and(|t| matches!(t, TokenTree::Group(g) if g.delimiter() == Delimiter::Brace));
        let comma = |t: &TokenTree| matches!(t, TokenTree::Punct(p) if p.as_char() == ',');
        if !block {
            tokens.by_ref().find(comma);
        } else {
            tokens.next_if(comma);
        }
    }
    found
}

impl Source {
    fn add(&mut self, file: &str, path: &str, format: bool) {
        let path = path.split('?').next().unwrap();
        let ours = ["/api/", "/oauth/", "/.well-known/"];
        if ours.iter().any(|start| path.starts_with(start))
            || ["/api", "/mcp", "/readyz"].contains(&path)
        {
            let set = if format {
                &mut self.formats
            } else {
                &mut self.paths
            };
            set.entry(path.into()).or_default().insert(file.into());
        }
    }

    /// Returns the modules that exist only in tests.
    fn read(&mut self, file: &str, tokens: TokenStream, format: bool) -> Vec<String> {
        let mut skip = vec![];
        let tokens: Vec<_> = tokens.into_iter().collect();
        let is = |at: usize, name: &str| tokens.get(at).is_some_and(|t| t.to_string() == name);
        let mut at = 0;
        while at < tokens.len() {
            if is(at, "#")
                && let Some(TokenTree::Group(attribute)) = tokens.get(at + 1)
            {
                let attribute = attribute.stream().to_string();
                at += 2;
                if attribute.starts_with("cfg") && attribute.contains("test") {
                    // Leave out the item, up to its block or semicolon.
                    while at < tokens.len() {
                        if is(at, "mod") && is(at + 2, ";") {
                            skip.push(tokens[at + 1].to_string());
                        }
                        let block = matches!(&tokens[at],
                            TokenTree::Group(g) if g.delimiter() == Delimiter::Brace);
                        at += 1;
                        if block || is(at - 1, ";") {
                            break;
                        }
                    }
                }
                continue;
            }
            if is(at, "match") {
                let arms = (at..tokens.len()).find(|i| {
                    matches!(&tokens[*i], TokenTree::Group(g) if g.delimiter() == Delimiter::Brace)
                });
                // A `match` on what follows a prefix names the rest of a path.
                if let Some(end) = arms
                    && let TokenTree::Group(arms) = &tokens[end]
                {
                    let value = tokens[at..end].iter().cloned().collect();
                    for prefix in texts(value).iter().filter(|p| p.ends_with('/')) {
                        for rest in patterns(arms.stream()) {
                            self.add(file, &format!("{prefix}{rest}"), false);
                        }
                    }
                }
            }
            if let TokenTree::Group(group) = &tokens[at] {
                let format = format || at > 1 && is(at - 1, "!") && is(at - 2, "format");
                // The path in `.route(path, handler)` is not a rule.
                let mount = at > 1 && is(at - 1, "route") && is(at - 2, ".");
                let inner = group.stream().into_iter().skip(usize::from(mount));
                skip.extend(self.read(file, inner.collect(), format));
            } else if let Some(path) = text(&tokens[at]) {
                self.add(file, &path, format);
            }
            at += 1;
        }
        skip
    }

    fn load() -> Self {
        fn files(folder: &Path, found: &mut Vec<PathBuf>) {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    files(&path, found);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    found.push(path);
                }
            }
        }
        let api = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut found = vec![];
        files(&api.join("server/src"), &mut found);
        for entry in fs::read_dir(api.join("crates")).unwrap() {
            files(&entry.unwrap().path().join("src"), &mut found);
        }
        let mut sources = BTreeMap::new();
        let mut skipped = vec![];
        for path in found {
            let mut source = Self::default();
            let name = path.strip_prefix(api).unwrap().to_str().unwrap();
            let tokens = fs::read_to_string(&path).unwrap().parse().unwrap();
            // `a/mod.rs` and `a.rs` both keep their modules in `a`.
            let folder = if ["mod.rs", "lib.rs", "main.rs"]
                .iter()
                .any(|n| path.ends_with(n))
            {
                path.parent().unwrap().to_owned()
            } else {
                path.with_extension("")
            };
            for module in source.read(name, tokens, false) {
                skipped.push(folder.join(module));
            }
            sources.insert(path, source);
        }
        let mut all = Self::default();
        for (path, source) in sources {
            if skipped
                .iter()
                .any(|s| path.with_extension("").starts_with(s))
            {
                continue;
            }
            for (from, to) in [
                (source.paths, &mut all.paths),
                (source.formats, &mut all.formats),
            ] {
                for (literal, files) in from {
                    to.entry(literal).or_default().extend(files);
                }
            }
        }
        all
    }
}

/// Whether a path with values in some places can be one of the route.
fn fits(format: &str, route: &str) -> bool {
    let (format, route): (Vec<_>, Vec<_>) =
        (format.split('/').collect(), route.split('/').collect());
    let long = format
        .last()
        .is_some_and(|s| s.is_empty() || s.ends_with('}'));
    (format.len() == route.len() || long && format.len() < route.len())
        && format.iter().zip(route).all(|(f, r)| {
            *f == r
                || f.is_empty()
                || r.starts_with('{')
                || f.split_once('{').is_some_and(|(f, _)| r.starts_with(f))
        })
}

#[tokio::test]
async fn every_path_in_a_rule_is_a_mounted_route() {
    let routes = mounted(&offline().await);
    let routes: BTreeSet<_> = routes
        .iter()
        .map(|r| r.split_once(' ').unwrap().1)
        .collect();
    let mut source = Source::load();
    let rules = source.paths.clone();
    for (path, route) in KNOWN {
        assert!(
            source.paths.remove(path).is_some() || source.formats.remove(path).is_some(),
            "No rule names {path}"
        );
        assert!(routes.contains(route), "{route} is not mounted");
    }
    // A path that only a parameter would match is not a route of its own.
    source.paths.retain(|path, _| {
        !routes.contains(path.as_str())
            && !(path.ends_with('/') && routes.iter().any(|r| r.starts_with(path.as_str())))
    });
    source
        .formats
        .retain(|path, _| !routes.iter().any(|r| fits(path, r)));
    assert!(
        source.paths.is_empty() && source.formats.is_empty(),
        "These paths are not mounted routes: {:#?}",
        source
            .paths
            .into_iter()
            .chain(source.formats)
            .collect::<Vec<_>>()
    );
    // The scan finds a rule of each kind.
    for path in [
        "/api/weather/places",
        "/api/recipes/{id}/photo",
        "/api/v1/settings/account-deletion",
        "/api/v1/nutrition/photo-uploads/{id}/attach",
        "/api/v1/nutrition/recipes/{id}/log",
        "/api/v1/nutrition/water/{id}/restore",
    ] {
        assert!(rules.contains_key(path), "{path} was not found");
    }
}

#[tokio::test]
async fn only_these_routes_accept_another_origin() {
    let app = offline().await;
    let mut accepted = BTreeSet::new();
    for route in mounted(&app) {
        let (method, path) = route.split_once(' ').unwrap();
        // The phone app sends a token of its own instead of a cookie.
        if matches!(method, "GET" | "OPTIONS" | "ANY") || path.starts_with("/api/v1/") {
            continue;
        }
        for origin in [Some("https://other.example"), None] {
            // Without an origin, sign-in answers the phone app.
            if origin.is_none() && path.starts_with("/api/auth/") {
                continue;
            }
            let response = ask(&app, method, &sample(path), origin).await;
            let status = response.status();
            let body = to_bytes(response.into_body(), 4096).await.unwrap();
            if status != StatusCode::FORBIDDEN
                || !String::from_utf8_lossy(&body).contains("Invalid origin.")
            {
                accepted.insert(route.clone());
            }
        }
    }
    let expected = [
        // These read no cookie. A client sends its own token or secret.
        "DELETE /mcp",
        "POST /mcp",
        "POST /oauth/register",
        "POST /oauth/revoke",
        "POST /oauth/token",
        // Each checks a secret or a signature of the service that calls it.
        "POST /api/integrations/strava/webhook/callback",
        "POST /api/integrations/todoist/webhook",
        "POST /api/internal/summary-emails",
    ];
    assert_eq!(accepted, expected.map(String::from).into());
}
