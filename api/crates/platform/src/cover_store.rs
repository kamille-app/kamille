//! The part of the storage that a feature gets from the server. `files.rs` has the real one.
//! Nothing here sends a request, because jobs and handlers name this trait.
use serde_json::Value;

/// What the jobs of a feature do with the storage: add a picture from an outside address. A
/// test has its own.
pub trait Covers: Send + Sync + 'static {
    fn cover(&self, url: &str) -> impl Future<Output = Option<(Value, Vec<u8>)>> + Send;
    fn upload_cover(
        &self,
        key: &str,
        mime: &str,
        bytes: Vec<u8>,
    ) -> impl Future<Output = Option<Value>> + Send;
}
