//! A search for films on the website, from the request to what it shows of the answer of
//! TMDB. The stand-in of `site.rs` passes the requests for TMDB on to here.
use super::site::Site;
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

/// Finds two films, a show and something that is neither, in an order that is not that of the
/// id, the title, the year or the kind, in either direction. Another search fails.
pub fn tmdb(query: &str) -> Response {
    if !query.contains("query=Quiet+Harbour&") {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    Json(json!({"results":[
        {"id":990_002,"media_type":"movie","title":"Quiet Harbour Days","release_date":"1999-02-03",
            "original_language":"en","poster_path":null,"adult":false},
        {"id":990_004,"media_type":"person","name":"Quiet Harbour"},
        {"id":990_003,"media_type":"tv","name":"Quiet Harbour Nights","first_air_date":"2004-05-06",
            "original_language":"en","poster_path":null,"adult":false},
        {"id":990_001,"media_type":"movie","title":"Quiet Harbour","original_title":"Stille havn",
            "release_date":"1985-06-07","overview":"A boat waits.","original_language":"no",
            "poster_path":"/harbour.jpg","backdrop_path":null,"adult":false},
    ]}))
    .into_response()
}

#[tokio::test]
#[ignore = "needs the database of api/parity/ci.sh"]
async fn a_search_shows_what_tmdb_finds() {
    let site = Site::start(true).await;
    sqlx::raw_sql(
        r#"DELETE FROM public.screen_titles WHERE tmdb_id IN (990001,990002,990003);
        INSERT INTO public.tmdb_configuration(id,secure_base_url,poster_sizes,backdrop_sizes,fetched_at)
        VALUES('images','https://image.tmdb.org/t/p/','["w342","w780"]','["w780"]',now() AT TIME ZONE 'UTC')
        ON CONFLICT(id) DO UPDATE SET fetched_at=excluded.fetched_at"#,
    )
    .execute(&site.owner)
    .await
    .unwrap();

    let search = async |query: &str| {
        let route = format!("GET /api/watching/search?{query}");
        let (status, _, mut body) = site.ask("web", &route).await;
        for found in body["results"].as_array_mut().into_iter().flatten() {
            let id = found.as_object_mut().unwrap().remove("id");
            assert!(id.is_some_and(|id| id.is_string()), "a stored title");
        }
        (status, body, site.outside.take())
    };
    let asked = |stream: &str, text: &str| {
        vec![format!(
            "GET api.themoviedb.org/3/search/{stream} synthetic-films?query={text}&include_adult=false&language=en-US&page=1"
        )]
    };

    let (status, body, sent) = search("q=Quiet%20Harbour").await;
    assert_eq!(sent, asked("multi", "Quiet+Harbour"));
    assert_eq!(
        (status, &body["source"]),
        (200, &json!("provider")),
        "{body}"
    );
    let [days, show, film] = body["results"].as_array().unwrap().as_slice() else {
        panic!("{body}");
    };
    let given = |found: &Value, names: &[&str]| -> Value {
        names
            .iter()
            .map(|n| ((*n).to_owned(), found[*n].clone()))
            .collect()
    };
    assert_eq!(
        given(
            film,
            &[
                "kind",
                "tmdbId",
                "title",
                "originalTitle",
                "year",
                "releaseDate",
                "overview",
                "posterPath",
                "backdropUrl"
            ]
        ),
        json!({"kind":"movie","tmdbId":990_001,"title":"Quiet Harbour","originalTitle":"Stille havn","year":1985,
            "releaseDate":"1985-06-07","overview":"A boat waits.","posterPath":"/harbour.jpg","backdropUrl":null})
    );
    let poster = film["posterUrl"].as_str().unwrap();
    assert!(poster.starts_with("https://image.tmdb.org/t/p/w") && poster.ends_with("/harbour.jpg"));
    assert_eq!(
        given(show, &["kind", "tmdbId", "title", "year", "posterUrl"]),
        json!({"kind":"tv","tmdbId":990_003,"title":"Quiet Harbour Nights","year":2004,"posterUrl":null})
    );

    assert_eq!(
        given(days, &["kind", "tmdbId", "title", "year"]),
        json!({"kind":"movie","tmdbId":990_002,"title":"Quiet Harbour Days","year":1999})
    );

    // When TMDB fails, the titles from before are still found.
    let (status, body, sent) = search("q=Quiet%20Harb&kind=movie").await;
    assert_eq!(sent, asked("movie", "Quiet+Harb"));
    assert_eq!(
        (status, &body["source"]),
        (200, &json!("fallback")),
        "{body}"
    );
    assert_eq!(body["results"], json!([film, days]));
    let (status, body, sent) = search("q=Nobody%20knows%20this").await;
    assert_eq!(sent, asked("multi", "Nobody+knows+this"));
    assert_eq!(status, 503, "{body}");
    assert_eq!(*site.lost.lock().unwrap(), 0);
}
