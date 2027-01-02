//! How often an account may ask for what costs something. Everybody is counted here once.
use super::*;
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::Instant,
};

static LIMITS: LazyLock<Mutex<HashMap<String, (usize, Instant)>>> = LazyLock::new(Default::default);

pub(in crate::public) fn limit(
    tag: &str,
    user: &str,
    max: usize,
    period: u64,
) -> Result<(), Response> {
    let mut window = LIMITS.lock().map_err(|_| unavailable())?;
    let now = Instant::now();
    if window.len() > 8192 {
        window.retain(|_, (_, end)| *end > now);
    }
    if window.len() > 8192 {
        return Err(unavailable());
    }
    let end = now + std::time::Duration::from_secs(period);
    let row = window.entry(format!("{tag}:{user}")).or_insert((0, end));
    if row.1 <= now {
        *row = (0, end)
    }
    if row.0 >= max {
        let wait = (row.1 - now).as_secs() + 1;
        return Err((StatusCode::TOO_MANY_REQUESTS,[("retry-after",wait.to_string())],Json(json!({"error":format!("Too many requests. Try again in {wait} seconds."),"code":"rate_limited"}))).into_response());
    }
    row.0 += 1;
    Ok(())
}
