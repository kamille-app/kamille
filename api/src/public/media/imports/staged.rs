use super::*;
use tokio::sync::Semaphore;

static SLOT: Semaphore = Semaphore::const_new(1);
const REFUSED: &str = "That file didn't upload correctly. Choose it again.";

struct Upload {
    pool: PgPool,
    user: String,
    kind: &'static str,
    id: Uuid,
    mobile: Option<(Uuid, String)>,
}

pub(in crate::public) async fn start(
    pool: PgPool,
    user: String,
    kind: &'static str,
    id: Uuid,
    mobile: Option<(Uuid, String)>,
    name: Option<String>,
) -> Result<Value, Response> {
    // Bound decompressed data per process. Finish a claim even when the
    // browser leaves while the download is in flight.
    let permit = SLOT.try_acquire().map_err(|_| unavailable())?;
    tokio::spawn(async move {
        let _permit = permit;
        Upload {
            pool,
            user,
            kind,
            id,
            mobile,
        }
        .run(name)
        .await
    })
    .await
    .map_err(|_| unavailable())?
}

fn error(status: StatusCode, code: &str, text: &str) -> Response {
    (status, Json(json!({"error":text,"code":code}))).into_response()
}

impl Upload {
    async fn step(&self, step: &str, data: Value) -> Result<Value, Response> {
        if step == "save"
            && let Some((key, hash)) = &self.mobile
        {
            return crate::public::app_imports::Request {
                pool: &self.pool,
                actor: &self.user,
                kind: self.kind,
                id: self.id,
                key: *key,
                hash,
            }
            .submit("save", data)
            .await;
        }
        let v = sqlx::query_scalar::<_, Value>(
            "SELECT public.kamille_api_import_upload($1,$2,$3,$4,$5,$6)",
        )
        .bind(&self.user)
        .bind(Uuid::new_v4())
        .bind(self.kind)
        .bind(self.id)
        .bind(step)
        .bind(data)
        .persistent(*PREPARE)
        .fetch_one(&self.pool)
        .await
        .map_err(database)?;
        let Some(code) = v["code"].as_str() else {
            return Ok(v);
        };
        if self.mobile.is_some() {
            return Err(crate::public::app_imports::error(code));
        }
        Err(match code {
            "not_found" | "upload_not_found" => error(
                StatusCode::NOT_FOUND,
                "upload_not_found",
                "Upload not found. Choose the file again.",
            ),
            "expired" => error(
                StatusCode::GONE,
                code,
                "The upload took too long. Choose the file again.",
            ),
            "used" => error(
                StatusCode::CONFLICT,
                code,
                "This upload was already used. Choose the file again.",
            ),
            "in_progress" => error(
                StatusCode::CONFLICT,
                code,
                "This upload is already being saved. Wait a moment.",
            ),
            "rejected" => error(StatusCode::UNPROCESSABLE_ENTITY, code, REFUSED),
            "import_running" => error(StatusCode::CONFLICT, code, "An import is already running."),
            _ => unavailable(),
        })
    }
    async fn run(&self, name: Option<String>) -> Result<Value, Response> {
        let location = files::location().map_err(IntoResponse::into_response)?;
        let file = self
            .step("claim", json!({"bucket":location["bucket"]}))
            .await?;
        let key = file["key"].as_str().ok_or_else(unavailable)?;
        let size = file["size"].as_u64().ok_or_else(unavailable)? as usize;
        let name = name
            .or_else(|| file["filename"].as_str().map(String::from))
            .unwrap_or_default();
        let books = self.kind == "goodreads";
        let parsed = match files::download(key, size).await {
            Ok(bytes) if bytes.len() == size => tokio::task::spawn_blocking(move || {
                if books {
                    csv::parse(&bytes)
                } else {
                    letterboxd::parse(&bytes, &name)
                }
            })
            .await
            .ok(),
            Err(ApiError::Web(StatusCode::NOT_FOUND, _)) if self.mobile.is_some() => {
                self.step("release", json!({"lease":file["lease"]})).await?;
                return Err(crate::public::app_imports::error("not_uploaded"));
            }
            Ok(_) | Err(ApiError::Web(StatusCode::BAD_REQUEST | StatusCode::NOT_FOUND, _)) => {
                Some(Err(REFUSED.into()))
            }
            Err(_) => None,
        };
        let mut claim = json!({"lease":file["lease"]});
        let result = match parsed {
            None => {
                self.step("release", claim).await?;
                return Err(unavailable());
            }
            Some(Err(reason)) => {
                self.step("reject", claim).await?;
                if self.mobile.is_some() {
                    Err(crate::public::input::invalid(true, "uploadId", &reason))
                } else if reason == REFUSED {
                    Err(error(StatusCode::UNPROCESSABLE_ENTITY, "rejected", REFUSED))
                } else {
                    Err((StatusCode::BAD_REQUEST, Json(json!({"error":reason}))).into_response())
                }
            }
            Some(Ok(data)) => {
                let mut preview = if books {
                    Value::Null
                } else {
                    json!({"status":"matching","progress":{"phase":"match","total":data["films"].as_array().map(Vec::len),"done":0,"cursor":0},
                        "counts":data["counts"],"summary":null,"films":null,"fileName":data["fileName"],"fileBytes":size,"needsMatch":0,"matched":0})
                };
                claim["parsed"] = data;
                let saved = match self.step("save", claim).await {
                    Ok(saved) => saved,
                    Err(e) => {
                        // A lost commit response cannot reopen a processed file.
                        let _ = self.step("release", json!({"lease":file["lease"]})).await;
                        return Err(e);
                    }
                };
                if books || self.mobile.is_some() {
                    Ok(saved)
                } else {
                    preview["id"] = saved["id"].clone();
                    Ok(preview)
                }
            }
        };
        let _ = files::remove(key).await;
        result
    }
}
