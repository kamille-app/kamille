use super::*;
use axum::http::header::{SET_COOKIE, USER_AGENT};
use percent_encoding::{CONTROLS, utf8_percent_encode};
type Tx<'a> = Transaction<'a, Postgres>;

pub(super) struct Issued {
    pub(super) user: Value,
    pub(super) token: String,
    pub(super) headers: HeaderMap,
    pub(super) new_device: bool,
}
impl Issued {
    pub(super) fn respond(self, body: Value) -> Response {
        let mut response = Json(body).into_response();
        response.headers_mut().extend(self.headers);
        response
    }
}

pub(super) async fn ensure_profile(tx: &mut Tx<'_>, id: &str) -> Result<(), CheckError> {
    // A restored or adopted database may lack the defaults of both timestamps.
    sqlx::query(
        "INSERT INTO public.user_social_settings(user_id,profile_visibility,created_at,updated_at)
            VALUES ($1,'private',now(),now()) ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn user_json(tx: &mut Tx<'_>, id: &str) -> Result<Value, CheckError> {
    Ok(sqlx::query_scalar(r#"SELECT jsonb_build_object('id',id,'name',name,'email',email,
       'emailVerified',email_verified,'username',username,'firstName',first_name,'lastName',last_name,
       'accountType',account_type,'image',image,
       'createdAt',created_at AT TIME ZONE 'UTC','updatedAt',updated_at AT TIME ZONE 'UTC')
       FROM public."user" WHERE id=$1"#).bind(id).fetch_one(&mut **tx).await?)
}

impl Identity {
    pub(super) fn set_cookie(
        &self,
        headers: &mut HeaderMap,
        token: &str,
        age: Option<u32>,
    ) -> Result<(), CheckError> {
        let secure = if self.origin.starts_with("https:") {
            "; Secure"
        } else {
            ""
        };
        let age = age.map(|s| format!("; Max-Age={s}")).unwrap_or_default();
        const ENCODE: &percent_encoding::AsciiSet = &CONTROLS.add(b'+').add(b'/').add(b'=');
        let encoded = utf8_percent_encode(token, ENCODE);
        let cookie = format!(
            "{}={encoded}; Path=/; HttpOnly; SameSite=Lax{secure}{age}",
            self.verifier.cookie
        );
        headers.append(
            SET_COOKIE,
            cookie.parse().map_err(|_| CheckError::Unavailable)?,
        );
        Ok(())
    }
    pub(super) async fn issue(
        &self,
        tx: &mut Tx<'_>,
        id: &str,
        headers: &HeaderMap,
        app: bool,
        remember: bool,
    ) -> Result<Issued, CheckError> {
        let token = if app {
            format!("app_{}", random_token())
        } else {
            random_token()
        };
        let ip = client_ip(headers);
        let agent = headers
            .get(USER_AGENT)
            .and_then(|v| v.to_str().ok())
            .filter(|s| s.len() <= 1024);
        sqlx::query(r#"UPDATE public."user" SET last_active_at=timezone('utc',now()) WHERE id=$1"#)
            .bind(id)
            .execute(&mut **tx)
            .await?;
        sqlx::query("INSERT INTO public.session(id,user_id,token,created_at,updated_at,expires_at,ip_address,user_agent)
          VALUES(gen_random_uuid()::text,$1,$2,timezone('utc',now()),timezone('utc',now()),
          timezone('utc',now())+CASE WHEN $3 THEN interval '7 days' ELSE interval '1 day' END,$4,$5)")
            .bind(id).bind(&token).bind(remember).bind(ip.as_deref()).bind(agent).execute(&mut **tx).await?;
        let user = user_json(tx, id).await?;
        let mut out = HeaderMap::new();
        let new_device = self
            .recognize_device(tx, id, headers, app, &mut out)
            .await?;
        let signed = self.verifier.sign(&token);
        if app {
            out.insert(
                "set-auth-token",
                signed.parse().map_err(|_| CheckError::Unavailable)?,
            );
        } else {
            self.set_cookie(&mut out, &signed, remember.then_some(604800))?;
        }
        Ok(Issued {
            token,
            user,
            headers: out,
            new_device,
        })
    }

    pub(super) async fn revoke_access(
        &self,
        tx: &mut Tx<'_>,
        id: &str,
        email: &str,
    ) -> Result<(), CheckError> {
        self.revoke_others(tx, id, email, "").await
    }
    pub(super) async fn revoke_others(
        &self,
        tx: &mut Tx<'_>,
        id: &str,
        email: &str,
        except: &str,
    ) -> Result<(), CheckError> {
        for query in [
            "UPDATE public.oauth_authorization_codes SET used_at=now() WHERE user_id=$1 AND used_at IS NULL",
            "UPDATE public.oauth_grants SET revoked_at=now() WHERE user_id=$1 AND revoked_at IS NULL",
            "UPDATE public.muse_connector_tokens SET revoked_at=now() WHERE user_id=$1 AND revoked_at IS NULL",
        ] {
            sqlx::query(query).bind(id).execute(&mut **tx).await?;
        }
        sqlx::query("DELETE FROM public.session WHERE user_id=$1 AND ($2='' OR id<>$2)")
            .bind(id)
            .bind(except)
            .execute(&mut **tx)
            .await?;
        let email = email.to_lowercase();
        let keys = [
            self.try_key("email", &email),
            self.try_key("user", id),
            email::code_identifier(&self.secret, "change-email", id),
            email::code_identifier(&self.secret, "sign-up", &email),
        ];
        sqlx::query(
            "DELETE FROM public.verification WHERE identifier=ANY($1)
              OR (identifier LIKE 'reset-password:%' AND value=$2)
              OR (identifier LIKE 'sign-up-proof:%' AND value=$3)",
        )
        .bind(&keys[..])
        .bind(id)
        .bind(json!({"email":email}).to_string())
        .execute(&mut **tx)
        .await?;
        email::forget_reset_links(&email);
        Ok(())
    }
}
