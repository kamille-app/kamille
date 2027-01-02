//! Recipes, their photos, and the import from a link.
mod save;
use super::{change::*, *};
use crate::public::nutrition_routes::{
    photos,
    recipes::{AMOUNT, ITSELF, import, suggestion},
};

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/nutrition/recipes",
            get(list).post(write::<true, true>),
        )
        .route(
            "/api/v1/nutrition/recipes/import",
            post(write::<false, true>),
        )
        .route(
            "/api/v1/nutrition/recipes/match-ingredient",
            post(write::<false, true>),
        )
        .route(
            "/api/v1/nutrition/recipes/{id}",
            get(one)
                .put(write::<true, true>)
                .patch(write::<true, true>)
                .delete(write::<true, false>),
        )
        .route(
            "/api/v1/nutrition/recipes/{id}/copy",
            post(write::<true, true>),
        )
        .route(
            "/api/v1/nutrition/recipes/{id}/log",
            post(write::<true, true>),
        )
        .route(
            "/api/v1/nutrition/recipes/{id}/photo",
            put(write::<true, true>).delete(write::<true, false>),
        )
        .route(
            "/api/v1/nutrition/recipes/{id}/photo-uploads",
            post(write::<true, true>),
        )
}

async fn list(
    State(reader): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    Query(query): Query<Vec<(String, String)>>,
    _: AppInput<false, false>,
) -> Response {
    crate::recipe_reads::direct::app_list(&reader, &writer, &user.id, &query)
        .await
        .into_response()
}

async fn one(
    State(reader): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    Path(id): Path<String>,
    _: AppInput<false, false>,
) -> Response {
    crate::recipe_reads::direct::app_recipe(&reader, &writer, &user.id, &id)
        .await
        .into_response()
}

fn action(path: &str, method: &Method) -> Option<&'static str> {
    Some(match (path.strip_prefix("/api/v1/nutrition/")?, method) {
        ("recipes", &Method::POST) => "nutrition.postRecipe",
        ("recipes/import", &Method::POST) => "nutrition.importRecipe",
        ("recipes/match-ingredient", &Method::POST) => "nutrition.matchIngredient",
        ("recipes/{id}", &Method::PATCH) => "nutrition.patchRecipe",
        ("recipes/{id}", &Method::PUT) => "nutrition.putRecipe",
        ("recipes/{id}", &Method::DELETE) => "nutrition.removeRecipe",
        ("recipes/{id}/copy", &Method::POST) => "nutrition.postRecipeCopy",
        ("recipes/{id}/log", &Method::POST) => "nutrition.postRecipeLog",
        ("recipes/{id}/photo-uploads", &Method::POST) => "nutrition.postRecipePhotoUpload",
        ("recipes/{id}/photo", &Method::PUT) => "nutrition.putRecipePhoto",
        ("recipes/{id}/photo", &Method::DELETE) => "nutrition.deleteRecipePhoto",
        _ => return None,
    })
}

/// How much of a recipe is logged.
fn portion(unit: &Value, amount: &Value) -> Option<f64> {
    match unit.as_str()? {
        "servings" => Some((number(amount, 0.01, 50.)? * 100.).round() / 100.),
        "grams" => Some(number(amount, 1., 10_000.)?.round()),
        _ => None,
    }
}

fn command(action: &str, fields: &Fields) -> Option<Value> {
    match action {
        "nutrition.patchRecipe" => Some(
            json!({"visibility":match fields.get("visibility")?.as_str()?{
                "friends"=>"followers","private"=>"private",_=>return None
            }}),
        ),
        "nutrition.postRecipeLog" => {
            let amount = portion(fields.get("unit")?, fields.get("amount")?)?;
            let mut data = json!({"unit":fields["unit"],"amount":amount});
            timed(&mut data, fields, true)?;
            Some(data)
        }
        "nutrition.postRecipeCopy" | "nutrition.removeRecipe" => Some(json!({})),
        _ => None,
    }
}

/// Why a change that cannot be read is refused.
fn refusal(action: &str, fields: &Fields) -> Response {
    if action == "nutrition.postRecipeLog"
        && let (Some(unit @ Value::String(_)), Some(sent @ Value::Number(_))) =
            (fields.get("unit"), fields.get("amount"))
        && matches!(unit.as_str(), Some("servings" | "grams"))
        && portion(unit, sent).is_none()
    {
        return invalid(true, "amount", AMOUNT);
    }
    refused()
}

async fn write<const KEY: bool, const BODY: bool>(change: Change<KEY, BODY>) -> Response {
    answer(save(change).await)
}

async fn save<const KEY: bool, const BODY: bool>(change: Change<KEY, BODY>) -> Reply {
    let pool = change.pool()?;
    let action = action(change.path.as_str(), &change.input.method).ok_or_else(failed)?;
    if action == "nutrition.putRecipePhoto" {
        let id = change.params.get("id").ok_or_else(failed)?;
        let (reader, writer, user) = (&change.reader, &change.writer, &change.user);
        return save::photo(reader, writer, user, action, id, change.input).await;
    }
    if !KEY {
        let Change {
            reader,
            user,
            input,
            ..
        } = change;
        return match action {
            "nutrition.importRecipe" => import::load::<true>(reader, user, input.fields).await,
            "nutrition.matchIngredient" => {
                suggestion::find::<true>(reader, user, input.fields).await
            }
            _ => Err(failed()),
        }
        .map_err(|r| {
            if r.status() == StatusCode::BAD_REQUEST {
                invalid(true, "", "Invalid recipe request.")
            } else {
                r
            }
        });
    }
    let Change {
        reader,
        writer,
        user,
        params,
        input,
        ..
    } = &change;
    let photo = matches!(
        action,
        "nutrition.postRecipePhotoUpload" | "nutrition.deleteRecipePhoto"
    );
    let envelope = if matches!(action, "nutrition.postRecipe" | "nutrition.putRecipe") {
        Some(save::save(reader, &pool, &user.id, params, input).await?)
    } else if photo {
        if change.id().is_some_and(|v| parse_uuid(v).is_none()) {
            return Err(crate::not_found("Photo not found."));
        }
        let (key, hash) = input.receipt.as_ref().ok_or_else(failed)?;
        let data = if action == "nutrition.deleteRecipePhoto" {
            json!({"action":"delete","now":chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true)})
        } else {
            photos::app_reservation(&user.id, &input.fields, "recipe")?
        };
        Some(json!({"data":data,"key":key,"hash":hash}))
    } else {
        named(&change, action)
    };
    let body = change.body(envelope, || refusal(action, &input.fields))?;
    let (db, verified) = (State(pool.clone()), change.verified());
    let (method, uri) = (input.method.clone(), change.uri.clone());
    let reply = match action {
        "nutrition.postRecipePhotoUpload" | "nutrition.deleteRecipePhoto" => {
            crate::recipe_photos::write_app(db, verified, method, uri, body).await
        }
        "nutrition.removeRecipe" => {
            crate::recipe_delete_mutations::write(db, verified, uri, body).await
        }
        _ => crate::recipe_editor::write_app(db, verified, method, uri, body).await,
    };
    let handoff = unexecuted(&reply);
    let reply = if handoff
        && matches!(
            action,
            "nutrition.postRecipeCopy" | "nutrition.removeRecipe"
        ) {
        let source = params
            .get("id")
            .and_then(|id| parse_uuid(id))
            .ok_or_else(failed)?;
        let new_id = if action == "nutrition.postRecipeCopy" {
            Some(fresh(input.fields.get("id").ok_or_else(failed)?).ok_or_else(failed)?)
        } else {
            None
        };
        save::files(
            reader,
            &pool,
            user,
            source,
            new_id,
            input.receipt.as_ref().ok_or_else(failed)?,
        )
        .await?
    } else if handoff {
        return Err(match action {
            // The amount fits, so grams need a weight that the recipe does not have.
            "nutrition.postRecipeLog" => invalid(
                true,
                if input.fields.get("unit").is_some_and(|unit| unit == "grams") {
                    "unit"
                } else {
                    "amount"
                },
                AMOUNT,
            ),
            "nutrition.putRecipe"
                if save::in_itself(reader, &user.id, params, &input.fields).await? =>
            {
                invalid(true, "ingredients", ITSELF)
            }
            _ => photos::app::declined(reader, &user.id, &input.fields, action).await,
        });
    } else {
        reply
    };
    let saved = saved(reply, || match action {
        "nutrition.putRecipe"
        | "nutrition.postRecipePhotoUpload"
        | "nutrition.deleteRecipePhoto"
        | "nutrition.removeRecipe"
        | "nutrition.postRecipeCopy"
        | "nutrition.patchRecipe" => crate::not_found(RECIPE),
        "nutrition.postRecipeLog" => (
            StatusCode::NOT_FOUND,
            Json(json!({"error":{"code":"not_found","message":RECIPE,"missing":"recipe"}})),
        )
            .into_response(),
        _ => crate::not_found(ENTRY),
    })
    .await?;
    if let Some(done) = saved.empty() {
        return Ok(done);
    }
    let response = match action {
        "nutrition.postRecipePhotoUpload" => {
            photos::app_ticket(reader, &pool, &user.id, saved.id()?, "recipe").await?
        }
        "nutrition.postRecipeLog" => {
            diary::by_ids(reader, writer, &user.id, &[saved.id()?], false).await?
        }
        "nutrition.postRecipe"
        | "nutrition.putRecipe"
        | "nutrition.patchRecipe"
        | "nutrition.postRecipeCopy" => {
            let id = saved.id()?.to_string();
            crate::recipe_reads::direct::app_recipe(reader, writer, &user.id, &id)
                .await
                .into_response()
        }
        _ => return Err(failed()),
    };
    Ok(saved.show(response))
}

/// A copy and a logged amount get the id that the app chose.
fn named<const KEY: bool, const BODY: bool>(
    change: &Change<KEY, BODY>,
    action: &str,
) -> Option<Value> {
    let mut envelope = change.envelope(command(action, &change.input.fields))?;
    if matches!(
        action,
        "nutrition.postRecipeLog" | "nutrition.postRecipeCopy"
    ) {
        envelope["id"] = json!(fresh(change.input.fields.get("id")?)?);
    }
    Some(envelope)
}
