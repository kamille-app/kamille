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

fn too_many() -> Response {
    (
        StatusCode::TOO_MANY_REQUESTS,
        [("x-retry-after", "10")],
        Json(json!({"message":"Too many requests. Please try again in 10 seconds."})),
    )
        .into_response()
}

// One IPv6 site usually has a whole /48, and client_ip only joins a /64.
fn site(ip: &str) -> Option<String> {
    let ip: std::net::Ipv6Addr = ip.parse().ok()?;
    let site = std::net::Ipv6Addr::from(u128::from(ip) & (u128::MAX << 80));
    Some(format!("{site}/48"))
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
    async fn known_network(
        &self,
        db: impl sqlx::PgExecutor<'_>,
        email: &str,
        ip: Option<&str>,
    ) -> Result<bool, CheckError> {
        Ok(sqlx::query_scalar(r#"SELECT $1::text IS NOT NULL AND
           (EXISTS(SELECT 1 FROM public.verification WHERE id=$2 AND expires_at>timezone('utc',now()))
            OR EXISTS(SELECT 1 FROM public.session s JOIN public."user" u ON u.id=s.user_id
             WHERE u.email=$3 AND s.ip_address=$1 AND s.expires_at>timezone('utc',now())))"#)
           .bind(ip).bind(self.network_key("known",email,ip)).bind(email).fetch_one(db).await?)
    }
    // Which slots a sign-in may use, and a wait that is already running.
    pub(super) async fn sign_in_standing(
        &self,
        email: &str,
        ip: Option<&str>,
    ) -> Result<(Caller, i64), CheckError> {
        let known = self.known_network(&self.pool, email, ip).await?;
        // Like password_try, name the wait of this network before the account's.
        let mut keys = vec![self.network_key("network", email, ip)];
        if !known {
            keys.push(self.try_key("email", email));
        }
        let wait = self.running_wait(&keys).await?;
        let caller = if known && (wait > 0 || self.known_sign_in(email, ip).await?) {
            Caller::Known
        } else {
            Caller::Stranger
        };
        Ok((caller, wait))
    }
    // The kept slot is for everybody, so one address takes only a part of it,
    // from however many networks, and so does one IPv6 site. Past that a
    // sign-in is treated like one from a new network.
    async fn known_sign_in(&self, email: &str, ip: Option<&str>) -> Result<bool, CheckError> {
        if !self.window("known-sign-in", email, 10, 10).await? {
            return Ok(false);
        }
        match ip.and_then(site) {
            Some(site) => self.window("known-sign-in", &site, 30, 10).await,
            None => Ok(true),
        }
    }
    // The first of these waits that is still running. This needs no hash slot
    // and changes nothing: only password_try and user_try count.
    async fn running_wait(&self, keys: &[String]) -> Result<i64, CheckError> {
        let counts: Vec<(String, String)> = sqlx::query_as(
            "SELECT id,value FROM public.verification
             WHERE id=ANY($1) AND expires_at>timezone('utc',now())",
        )
        .bind(keys)
        .fetch_all(&self.pool)
        .await?;
        let now = chrono::Utc::now().timestamp_millis();
        Ok(keys
            .iter()
            .filter_map(|key| counts.iter().find(|(id, _)| id == key))
            .filter_map(|(_, value)| serde_json::from_str::<Value>(value).ok()?["until"].as_i64())
            .find(|until| *until > now)
            .map_or(0, |until| (until - now + 999) / 1000))
    }
    pub(super) async fn password_try(
        &self,
        email: &str,
        ip: Option<&str>,
    ) -> Result<i64, CheckError> {
        let mut tx = self.pool.begin().await?;
        let known = self.known_network(&mut *tx, email, ip).await?;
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
    pub(super) async fn user_wait(&self, id: &str) -> Result<i64, CheckError> {
        self.running_wait(&[self.try_key("user", id)]).await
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
            // A visitor needs one. More would only fill up the visits.
            "/api/auth/demo" => {
                if !self.window(path, ip, 6, 3600).await? {
                    return Ok(Some(too_many()));
                }
                return self.site_limit(path, ip).await;
            }
            "/api/auth/sign-in/email" => (path, 3i32),
            "/api/auth/request-password-reset"
            | "/api/auth/reset-password"
            | "/api/auth/send-verification-email" => (path, 3),
            p if p.contains("/code/") || p.ends_with("/change-password") => (path, 5),
            _ => ("auth", 100),
        };
        if !self.window(bucket, ip, max, 10).await? {
            return Ok(Some(too_many()));
        }
        // Sign-in counts its site once it knows whether the network is known.
        if matches!(
            path,
            "/api/auth/reset-password" | "/api/auth/sign-up/code/finish"
        ) {
            return self.site_limit(path, ip).await;
        }
        Ok(None)
    }

    // A second window for all networks of one IPv6 site together.
    pub(super) async fn site_limit(
        &self,
        path: &str,
        ip: &str,
    ) -> Result<Option<Response>, CheckError> {
        let Some(site) = site(ip) else {
            return Ok(None);
        };
        Ok((!self.window(path, &site, 30, 10).await?).then(too_many))
    }

    // One reset link or sign-up proof allows a few passwords. Past that it is
    // spent, and its owner asks for a new one.
    pub(super) async fn proof_try(&self, identifier: &str) -> Result<bool, CheckError> {
        // No link or proof lives longer than an hour.
        if self.window("proof", identifier, 5, 3600).await? {
            return Ok(true);
        }
        sqlx::query("DELETE FROM public.verification WHERE identifier=$1")
            .bind(identifier)
            .execute(&self.pool)
            .await?;
        Ok(false)
    }

    // Counts one request in a fixed window, up to a maximum.
    async fn window(
        &self,
        bucket: &str,
        network: &str,
        max: i32,
        seconds: i32,
    ) -> Result<bool, CheckError> {
        let id = format!(
            "auth-ip:{}",
            count_key(&self.secret, "ip", &[bucket, network])
        );
        let ok:Option<i32>=sqlx::query_scalar("INSERT INTO public.verification AS v(id,identifier,value,created_at,updated_at,expires_at)
           VALUES($1,'auth-ip','1',timezone('utc',now()),timezone('utc',now()),timezone('utc',now())+$3::integer*interval '1 second')
           ON CONFLICT (id) DO UPDATE SET updated_at=excluded.updated_at,
           expires_at=CASE WHEN v.expires_at<=excluded.updated_at THEN excluded.expires_at ELSE v.expires_at END,
           value=CASE WHEN v.expires_at<=excluded.updated_at THEN '1' ELSE (v.value::int+1)::text END
           WHERE v.expires_at<=excluded.updated_at OR v.value::int<$2 RETURNING 1")
           .bind(id).bind(max).bind(seconds).fetch_optional(&self.pool).await?;
        Ok(ok.is_some())
    }
}
