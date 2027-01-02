//! The last films and the shows of now, on the website's dashboard and the home of the app.
use chrono::NaiveDate;
use kamille_shared::text::picture_id;
use serde_json::{Value, json};
use uuid::Uuid;

/// A film in the diary, as a dashboard shows it.
pub(crate) struct Film {
    pub id: Uuid,
    pub entry_id: Uuid,
    pub title_id: Uuid,
    pub title: String,
    pub year: Option<i32>,
    pub credits: Option<Value>,
    pub poster_path: Option<String>,
    pub watched_on: Option<NaiveDate>,
    pub rewatch: bool,
    pub liked: bool,
    pub rating: Option<i16>,
}

impl Film {
    pub(crate) fn present(&self, poster: Option<String>, mobile: bool) -> Value {
        let director = names(
            self.credits
                .as_ref()
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|credit| credit.get("name")?.as_str()),
        );
        let mut film = json!({
            "id": self.id, "title": self.title, "year": self.year,
            "director": (!director.is_empty()).then_some(director),
            "posterUrl": poster, "watchedOn": self.watched_on,
            "rating": self.rating.map(|rating| f64::from(rating) / 2.0),
        });
        if mobile {
            film["titleId"] = json!(self.title_id);
            film["posterId"] = json!(poster.as_deref().map(picture_id));
            film["isFavorite"] = json!(self.liked);
            film["isRewatch"] = json!(self.rewatch);
        } else {
            film["entryId"] = json!(self.entry_id);
            film["liked"] = json!(self.liked);
            film["rewatch"] = json!(self.rewatch);
        }
        film
    }
}

/// A show that somebody watches now, and how far they are in the season to go on with.
pub(crate) struct Show {
    pub id: Uuid,
    pub title_id: Uuid,
    pub title: String,
    pub poster_path: Option<String>,
    pub season_number: Option<i32>,
    pub watched: Option<i64>,
    pub aired: Option<i64>,
}

impl Show {
    pub(crate) fn present(&self, poster: Option<String>, mobile: bool) -> Value {
        let (caption, percent) = match (self.season_number, self.watched, self.aired) {
            (Some(season), Some(watched), Some(aired)) if aired > 0 => (
                Some(format!("Season {season} · Ep {watched} of {aired}")),
                (watched as f64 / aired as f64 * 100.0).round() as i32,
            ),
            _ => (None, 0),
        };
        if mobile {
            json!({"titleId": self.title_id, "title": self.title, "posterUrl": poster,
                   "posterId": poster.as_deref().map(picture_id), "caption": caption,
                   "progressPercent": percent})
        } else {
            json!({"id": self.id, "title": self.title, "posterUrl": poster,
                   "caption": caption, "percent": percent})
        }
    }
}

fn names<'a>(names: impl Iterator<Item = &'a str>) -> String {
    names
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}
