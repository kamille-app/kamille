//! What the server asks of this crate besides its routes.
use crate::core::history::{describe, name};
use serde_json::Value;

/// The name of a service, whether it is connected or not.
pub fn service_name(slug: &str) -> Option<&'static str> {
    name(slug)
}

/// What a sync could not do, in words. `summary` is what the worker wrote about it.
pub fn sync_problems(summary: &Value, slug: &str) -> Option<String> {
    let summary: Vec<_> = serde_json::from_value(summary.clone()).ok()?;
    describe(&summary, name(slug).unwrap_or_default())?.1
}
