//! What a visitor of the demo may ask for. Everything else is refused before a
//! handler, a provider or the writer sees it, including any route that is
//! added later. See `kamille_api::identity` for how a visit is recognized.
use axum::{
    Json,
    http::{Method, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::json;

/// Marks a request of a demo visit for the rate limits.
#[derive(Clone)]
pub(super) struct Visit;

/// Reads that show the account's own data. Left out on purpose:
/// - searches for food, books, films and places, which ask a paid or limited
///   provider and could be used to reach it for free
/// - the search for people, friend requests, notifications (only their count is
///   allowed) and blocks, which can show real people of this installation
/// - settings, sign-in methods, connections, keys, imports and the app API
/// - the credits and details of films, which ask the film provider
const READS: &[&str] = &[
    "/api/activities/{id}/comments",
    "/api/analytics/areas",
    "/api/analytics/fitness/overview",
    "/api/analytics/fitness/timeseries",
    "/api/analytics/fitness/tops",
    "/api/auth/demo",
    "/api/auth/get-session",
    "/api/calendar/events",
    "/api/dashboard/bootstrap",
    "/api/dashboard/media",
    "/api/feed",
    "/api/feed/updates/{key}/comments",
    "/api/fitness/exercises",
    "/api/fitness/exercises/{name}",
    "/api/fitness/exercises/search",
    "/api/fitness/live",
    "/api/fitness/page-data/exercise",
    "/api/fitness/page-data/routine",
    "/api/fitness/preferences",
    "/api/fitness/progress",
    "/api/fitness/routines",
    "/api/fitness/summary",
    "/api/fitness/workouts/{id}",
    "/api/health/whoop",
    "/api/integrations/accounts",
    "/api/integrations/spotify/data",
    "/api/integrations/spotify/insights",
    "/api/integrations/spotify/playlist-search",
    "/api/integrations/spotify/playlists/{id}",
    "/api/integrations/strava/stored",
    "/api/notifications/unread-count",
    "/api/nutrition/day",
    "/api/nutrition/entries",
    "/api/nutrition/entries/{id}",
    "/api/nutrition/foods/custom",
    "/api/nutrition/foods/recents",
    "/api/nutrition/foods/recipes",
    "/api/nutrition/foods/usual",
    "/api/nutrition/profile",
    "/api/nutrition/strategy",
    "/api/nutrition/water",
    "/api/nutrition/week",
    "/api/profile/get-picture",
    "/api/reading/entries",
    "/api/reading/entries/{id}",
    "/api/recipes",
    "/api/recipes/{id}",
    "/api/social/friends",
    "/api/social/friends/{username}",
    "/api/streak",
    "/api/tasks",
    "/api/tasks/{id}",
    "/api/tasks/{id}/comments",
    "/api/tasks/changes",
    "/api/tasks/completions",
    "/api/tasks/filters",
    "/api/tasks/filters/{id}/tasks",
    "/api/tasks/history",
    "/api/tasks/karma",
    "/api/tasks/labels",
    "/api/tasks/projects",
    "/api/tasks/search",
    "/api/tasks/sections",
    "/api/tasks/view-options",
    "/api/training-week",
    "/api/watching/diary",
    "/api/watching/entries",
    "/api/watching/entries/{id}",
    "/api/watching/entries/{id}/episodes",
    "/api/watching/stats",
    "/api/weekly-goals",
];

/// `route` is the pattern that the router matched, not the address.
pub(super) fn allows(method: &Method, route: Option<&str>) -> bool {
    let Some(route) = route else { return false };
    match *method {
        Method::GET => READS.contains(&route),
        // Leaving, and starting over after the visit has ended.
        Method::POST => matches!(
            route,
            "/api/auth/sign-out" | "/api/auth/demo" | "/api/auth/sign-in/email"
        ),
        _ => false,
    }
}

pub(super) fn refused() -> Response {
    let message = "This is a demo. Nothing you change here is saved.";
    (
        StatusCode::FORBIDDEN,
        // The two shapes that the website's handlers and sign-in pages read.
        Json(json!({"error":message,"code":"DEMO","message":message})),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_listed_reads_and_leaving_are_allowed() {
        for route in READS {
            assert!(allows(&Method::GET, Some(route)));
            for method in [Method::PUT, Method::PATCH, Method::DELETE, Method::HEAD] {
                assert!(!allows(&method, Some(route)), "{method} {route}");
            }
        }
        for (method, route) in [
            (Method::POST, "/api/tasks"),
            (Method::GET, "/api/social/search"),
            (Method::GET, "/api/nutrition/foods/search"),
            (Method::GET, "/api/integrations/spotify/connect"),
            (Method::GET, "/api/muse/token"),
            (Method::GET, "/api/oauth/consent"),
            (Method::POST, "/api/auth/change-password"),
            (Method::GET, "/api/v1/home"),
            (Method::GET, "/oauth/authorize"),
        ] {
            assert!(!allows(&method, Some(route)), "{method} {route}");
        }
        assert!(allows(&Method::POST, Some("/api/auth/sign-out")));
        assert!(!allows(&Method::GET, None));
    }

    /// A pattern with a typo would quietly refuse a page.
    #[test]
    fn every_listed_read_is_a_route() {
        let routes: serde_json::Value =
            serde_json::from_str(include_str!("../../../routes.json")).unwrap();
        let known = routes["web"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|r| r.as_str())
            .collect::<Vec<_>>();
        let name = regex::Regex::new(r"\{(\w+)\}").unwrap();
        for read in READS.iter().filter(|r| !r.starts_with("/api/auth/")) {
            let listed = format!("GET {}", name.replace_all(read, ":$1"));
            assert!(known.contains(&listed.as_str()), "{listed}");
        }
    }
}
