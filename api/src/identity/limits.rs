use super::*;
use hmac::{Hmac, Mac};
use sha2::Sha256;
type Tx<'a> = Transaction<'a, Postgres>;

fn count_key(secret: &[u8], kind: &str, parts: &[&str]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(b"password-tries");
    for part in std::iter::once(kind).chain(parts.iter().copied()) {
        mac.update(&[0]);
        mac.update(part.as_bytes())
    }
    hex::encode(mac.finalize().into_bytes())
}

// Count before checking the password and serialize concurrent tries, including
// during a rolling deploy with the old service. A blocked try rolls back.
async fn count(tx: &mut Tx<'_>, id: &str, key: &str, stranger: bool) -> Result<i64, CheckError> {
    let now = chrono::Utc::now().timestamp_millis();
    let counted:Option<i32>=sqlx::query_scalar("INSERT INTO public.verification AS v(id,identifier,value,created_at,updated_at,expires_at)
       VALUES ($1,$2,'{\"n\":1,\"until\":0}',timezone('utc',now()),timezone('utc',now()),timezone('utc',now())+interval '1 day')
       ON CONFLICT (id) DO UPDATE SET updated_at=excluded.updated_at,expires_at=excluded.expires_at,
       value=CASE WHEN v.expires_at<=excluded.updated_at THEN excluded.value ELSE
       jsonb_build_object('n',(v.value::jsonb->>'n')::int+1,'until',$3::bigint+1000*coalesce(
       (ARRAY[5,15,30,60,120,300,900,1800])[least((v.value::jsonb->>'n')::int-3,$4)],0))::text END
       WHERE v.expires_at<=excluded.updated_at OR (v.value::jsonb->>'until')::bigint<=$3 RETURNING 1")
       .bind(id).bind(key).bind(now).bind(if stranger{8i32}else{6}).fetch_optional(&mut **tx).await?;
    if counted.is_some() {
        return Ok(0);
    }
    let until: i64 = sqlx::query_scalar(
        "SELECT (value::jsonb->>'until')::bigint FROM public.verification WHERE id=$1",
    )
    .bind(id)
    .fetch_one(&mut **tx)
    .await?;
    Ok(((until - now + 999) / 1000).max(1))
}

pub(super) fn wait_response(seconds: i64) -> Response {
    let message = format!(
        "Too many wrong passwords. Try again in {seconds} seconds or reset your password now."
    );
    (
        StatusCode::TOO_MANY_REQUESTS,
        [("retry-after", seconds.to_string())],
        Json(json!({
            "code":"TOO_MANY_WRONG_PASSWORDS","message":message,"retryAfter":seconds
        })),
    )
        .into_response()
}

impl Identity {
    pub(super) fn try_key(&self, kind: &str, value: &str) -> String {
        format!("password-tries:{}", count_key(&self.secret, kind, &[value]))
    }
    fn network_key(&self, kind: &str, email: &str, ip: Option<&str>) -> String {
        format!(
            "password-{kind}:{}",
            count_key(&self.secret, kind, &[email, ip.unwrap_or_default()])
        )
    }
    pub(super) async fn password_try(
        &self,
        email: &str,
        ip: Option<&str>,
    ) -> Result<i64, CheckError> {
        let mut tx = self.pool.begin().await?;
        let known:bool=sqlx::query_scalar(r#"SELECT $1::text IS NOT NULL AND
           (EXISTS(SELECT 1 FROM public.verification WHERE id=$2 AND expires_at>timezone('utc',now()))
            OR EXISTS(SELECT 1 FROM public.session s JOIN public."user" u ON u.id=s.user_id
             WHERE u.email=$3 AND s.ip_address=$1 AND s.expires_at>timezone('utc',now())))"#)
           .bind(ip).bind(self.network_key("known",email,ip)).bind(email).fetch_one(&mut *tx).await?;
        let key = self.try_key("email", email);
        let mut wait = count(
            &mut tx,
            &self.network_key("network", email, ip),
            &key,
            !known,
        )
        .await?;
        if wait == 0 && !known {
            wait = count(&mut tx, &key, &key, false).await?;
        }
        if wait == 0 {
            tx.commit().await?;
        }
        Ok(wait)
    }
    pub(super) async fn user_try(&self, id: &str) -> Result<i64, CheckError> {
        let mut tx = self.pool.begin().await?;
        let key = self.try_key("user", id);
        let wait = count(&mut tx, &key, &key, false).await?;
        tx.commit().await?;
        Ok(wait)
    }
    pub(super) async fn remember(
        &self,
        tx: &mut Tx<'_>,
        email: &str,
        ip: Option<&str>,
    ) -> Result<(), CheckError> {
        let identifier = self.try_key("email", email);
        sqlx::query("DELETE FROM public.verification WHERE id=$1 OR id=$2")
            .bind(&identifier)
            .bind(self.network_key("network", email, ip))
            .execute(&mut **tx)
            .await?;
        if ip.is_some() {
            sqlx::query("INSERT INTO public.verification(id,identifier,value,created_at,updated_at,expires_at)
             VALUES ($1,$2,'',timezone('utc',now()),timezone('utc',now()),timezone('utc',now())+interval '30 days')
             ON CONFLICT (id) DO UPDATE SET updated_at=excluded.updated_at,expires_at=excluded.expires_at")
            .bind(self.network_key("known",email,ip)).bind(identifier).execute(&mut **tx).await?;
        }
        Ok(())
    }

    pub(super) async fn ip_limit(
        &self,
        path: &str,
        ip: &str,
    ) -> Result<Option<Response>, CheckError> {
        let (bucket, max) = match path {
            "/api/auth/sign-in/email" => (path, 3i32),
            "/api/auth/request-password-reset"
            | "/api/auth/reset-password"
            | "/api/auth/send-verification-email" => (path, 3),
            p if p.contains("/code/") || p.ends_with("/change-password") => (path, 5),
            _ => ("auth", 100),
        };
        let id = format!("auth-ip:{}", count_key(&self.secret, "ip", &[bucket, ip]));
        let ok:Option<i32>=sqlx::query_scalar("INSERT INTO public.verification AS v(id,identifier,value,created_at,updated_at,expires_at)
           VALUES($1,'auth-ip','1',timezone('utc',now()),timezone('utc',now()),timezone('utc',now())+interval '10 seconds')
           ON CONFLICT (id) DO UPDATE SET updated_at=excluded.updated_at,
           expires_at=CASE WHEN v.expires_at<=excluded.updated_at THEN excluded.expires_at ELSE v.expires_at END,
           value=CASE WHEN v.expires_at<=excluded.updated_at THEN '1' ELSE (v.value::int+1)::text END
           WHERE v.expires_at<=excluded.updated_at OR v.value::int<$2 RETURNING 1")
           .bind(id).bind(max).fetch_optional(&self.pool).await?;
        Ok(ok.is_none().then(|| {
            (
                StatusCode::TOO_MANY_REQUESTS,
                [("x-retry-after", "10")],
                Json(json!({"message":"Too many requests. Please try again in 10 seconds."})),
            )
                .into_response()
        }))
    }
}
