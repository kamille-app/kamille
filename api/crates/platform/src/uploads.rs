//! Files that an account sends. Every PUT is preceded by a durable registry entry, and a
//! picture is only used after its pixels were read and written again. Never publish the
//! address the client can still overwrite.
use crate::{
    database::{self, scalar},
    files, pictures,
    repeat::Repeat,
};
use chrono::{DateTime, SecondsFormat, Utc};
use kamille_shared::{auth::User, text::js_trim};
use serde_json::{Map, Value, json};
use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

/// Why a file that an account sent cannot be used, or not yet.
#[derive(Debug)]
pub enum Error {
    /// The account has no such upload, or the file has not arrived.
    Missing,
    /// It is not what the account said that it would send.
    Rejected,
    /// It was checked or refused before.
    NotPending,
    /// Another check took it over.
    Stale,
    /// Another check holds it, or this one could not let go of it.
    Held,
    File(files::Error),
    Picture(pictures::Error),
    Database {
        error: database::Error,
        /// Whether it was the step that claims the file.
        claim: bool,
        /// What a repeat would do, if this function knows.
        repeat: Option<Repeat>,
    },
}
impl Error {
    /// Whether the file itself is the reason, so that it is not worth another check.
    pub(crate) fn is_final(&self) -> bool {
        matches!(
            self,
            Self::Rejected
                | Self::File(files::Error::TooLarge)
                | Self::Picture(pictures::Error::Unreadable | pictures::Error::TooManyPixels)
        )
    }
    fn repeat(mut self, told: Repeat) -> Self {
        if let Self::Database { repeat, .. } = &mut self {
            *repeat = Some(told);
        }
        self
    }
    /// For a step whose failure nobody is told.
    fn log(&self) {
        if let Self::Database { error, .. } = self
            && let database::Error::Database(error) = error
        {
            database::log(error);
        }
    }
}
impl From<files::Error> for Error {
    fn from(error: files::Error) -> Self {
        Self::File(error)
    }
}
impl From<pictures::Error> for Error {
    fn from(error: pictures::Error) -> Self {
        Self::Picture(error)
    }
}

/// One step of an upload, by its name in the database.
pub async fn record(
    db: impl PgExecutor<'_>,
    user: &str,
    id: Uuid,
    action: &str,
    data: Value,
) -> Result<Value, Error> {
    scalar::<Option<Value>>("SELECT public.kamille_api_direct_upload($1,$2,$3,$4,$5)")
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(id)
        .bind(action)
        .bind(data)
        .fetch_one(db)
        .await
        .map_err(|e| failed(e, false))?
        .ok_or(Error::Missing)
}

fn failed(error: sqlx::Error, claim: bool) -> Error {
    Error::Database {
        error: error.into(),
        claim,
        repeat: None,
    }
}

pub fn camel(row: Value) -> Value {
    let mut out = json!({});
    if let Some(fields) = row.as_object() {
        for (k, v) in fields {
            let mut name = String::new();
            let mut upper = false;
            for ch in k.chars() {
                if ch == '_' {
                    upper = true;
                } else if upper {
                    name.push(ch.to_ascii_uppercase());
                    upper = false;
                } else {
                    name.push(ch);
                }
            }
            out[name] = if k.ends_with("_at") && v.is_string() {
                json!(format!("{}Z", v.as_str().unwrap()))
            } else {
                v.clone()
            };
        }
    }
    out
}

/// Checks a file that arrived, and keeps a clean copy of it.
pub async fn verify(pool: &PgPool, user: &User, id: Uuid) -> Result<Value, Error> {
    let f = record(pool, &user.id, id, "lookup", json!({}))
        .await
        .map_err(|e| e.repeat(Repeat::Safe))?;
    // Another request holds it, or one that ended could not let go of it.
    if f["status"] == "uploaded" && f["pending"] != true {
        return Err(Error::Held);
    }
    if f["pending"] != true {
        return Err(Error::NotPending);
    }
    let key = f["key"].as_str().ok_or(Error::Missing)?;
    let (size, mime) = files::head(key).await?.ok_or(Error::Missing)?;
    if size > 10485760 || f["sizeBytes"] != size || f["contentType"] != mime {
        return Err(Error::Rejected);
    }
    // A fresh token in the temporary ETag field fences off a timed-out upload.
    let lease = Uuid::new_v4();
    let claimed: Value = scalar("SELECT public.kamille_api_upload($1,$2,$3,'claim',$4)")
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .bind(id)
        .bind(json!({"etag":lease,"contentType":mime,"sizeBytes":size}))
        .fetch_one(pool)
        .await
        .map_err(|e| failed(e, true).repeat(Repeat::Safe))?;
    if claimed["claimed"] != true {
        return Err(Error::Stale);
    }
    let save = async {
        let bytes = files::download(key, size as usize).await?;
        if bytes.len() != size as usize {
            return Err(Error::Rejected);
        }
        let (clean, ext) = if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            (pictures::clean_gif(&bytes).ok_or(Error::Rejected)?, "gif")
        } else {
            (pictures::webp_with_size(bytes, 2048).await?.0, "webp")
        };
        let stage = record(
            pool,
            &user.id,
            id,
            "stage",
            json!({"key":key,"lease":lease,"extension":ext,"size":clean.len()}),
        )
        .await?;
        let next = stage["key"].as_str().ok_or(Error::Stale)?;
        files::put(next, &format!("image/{ext}"), clean.clone()).await?;
        let saved = record(
            pool,
            &user.id,
            id,
            "finish",
            json!({"key":key,"lease":lease,"stage":stage["id"]}),
        )
        .await?;
        let variants = variants(pool, &user.id, id, next, &clean)
            .await
            .into_iter()
            .map(camel)
            .collect::<Vec<_>>();
        Ok(json!({"file":camel(saved),"variants":variants}))
    }
    .await;
    let Err(e) = save else {
        return save;
    };
    let action = if e.is_final() { "reject" } else { "release" };
    let ended = record(pool, &user.id, id, action, json!({"key":key,"lease":lease}))
        .await
        .inspect_err(Error::log);
    Err(unfinished(e, ended.is_ok()))
}

/// The photo was claimed before the database was busy. Once it is `released`,
/// it is as it was. Otherwise a repeat is refused for two minutes.
fn unfinished(e: Error, released: bool) -> Error {
    e.repeat(if released {
        Repeat::Safe
    } else {
        Repeat::CheckFirst
    })
}

/// The two smaller ones of a picture, each with an entry of its own.
pub async fn variants(
    writer: &PgPool,
    user: &str,
    id: Uuid,
    key: &str,
    clean: &[u8],
) -> Vec<Value> {
    let mut out = Vec::new();
    for (name, side) in [("small", 64), ("medium", 256)] {
        let Ok((bytes, _, _)) = pictures::webp_with_size(clean.to_vec(), side).await else {
            continue;
        };
        let mut data = json!({"size":bytes.len(),"variant":name,"key":key});
        let row = record(writer, user, id, "variant", data.clone()).await;
        let Ok(row) = row.inspect_err(Error::log) else {
            continue;
        };
        let Some(variant) = row["key"].as_str() else {
            continue;
        };
        if files::put(variant, "image/webp", bytes).await.is_err() {
            let _ = files::remove(variant).await;
            continue;
        }
        data["id"] = row["id"].clone();
        let row = record(writer, user, id, "promote", data).await;
        if let Ok(row) = row.inspect_err(Error::log) {
            out.push(row);
        }
    }
    out
}

/// What is wrong with a picture that the app wants to send.
#[derive(Debug, PartialEq)]
pub enum Unfit {
    Type,
    Size,
    /// This server has no storage.
    NoStorage,
}

/// What the app asks for before it sends a picture, checked and ready for the database.
pub fn request(fields: &Map<String, Value>, category: &str, name: &str) -> Result<Value, Unfit> {
    let Some(mime) = fields
        .get("contentType")
        .and_then(Value::as_str)
        .map(|s| js_trim(s).to_ascii_lowercase())
        .filter(|s| {
            matches!(
                s.as_str(),
                "image/png" | "image/jpeg" | "image/gif" | "image/webp"
            )
        })
    else {
        return Err(Unfit::Type);
    };
    let max = std::env::var("MAX_UPLOAD_MB")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(10)
        .min(10);
    let Some(size) = fields
        .get("sizeBytes")
        .and_then(Value::as_u64)
        .filter(|n| (1..=max * 1048576).contains(n))
    else {
        return Err(Unfit::Size);
    };
    let Ok(mut data) = files::location() else {
        return Err(Unfit::NoStorage);
    };
    data["category"] = json!(category);
    data["filename"] = json!(name);
    data["slug"] = json!(name);
    data["contentType"] = json!(mime);
    data["sizeBytes"] = json!(size);
    Ok(data)
}

/// Where the app sends that picture, and until when. No `Debug`, as for `files::Link`.
pub struct SignedPut {
    pub id: String,
    pub url: String,
    pub mime: String,
    pub put_until: Option<String>,
    pub use_until: Option<String>,
    /// The same request came before.
    pub replayed: bool,
}

/// Signs the address, from what the SQL function of the feature has saved about the picture:
/// it checks the account and chooses the key. Nothing if that is not complete.
pub fn signed_put(receipt: &Value, mime: &str, size: u64) -> Option<SignedPut> {
    let at = receipt["created"].as_i64()?;
    let key = receipt["key"].as_str()?;
    let id = receipt["result"]["id"].as_str()?;
    let time = |ms| {
        DateTime::<Utc>::from_timestamp_millis(at + ms)
            .map(|d| d.to_rfc3339_opts(SecondsFormat::Millis, true))
    };
    Some(SignedPut {
        id: id.into(),
        url: files::presign_put_at(key, mime, size, (at / 1000) as u64, 600).ok()?,
        mime: mime.into(),
        put_until: time(600000),
        use_until: time(3600000),
        replayed: receipt["replayed"] == true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_released_photo_can_be_sent_again_at_once() {
        for (released, told) in [(true, Repeat::Safe), (false, Repeat::CheckFirst)] {
            let busy = unfinished(failed(sqlx::Error::PoolTimedOut, false), released);
            assert!(matches!(busy, Error::Database { repeat: Some(r), .. } if r == told));
            let other = unfinished(files::Error::Unavailable.into(), released);
            assert!(matches!(other, Error::File(files::Error::Unavailable)));
        }
    }
}
