//! Shared decoding for Todoist Sync notes and REST comments.
use serde_json::{Value, json};
fn text(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}
fn remote_id(v: &Value) -> Option<String> {
    text(v)
        .map(str::to_owned)
        .or_else(|| v.as_u64().map(|n| n.to_string()))
}
pub fn note(v: &Value) -> Option<Value> {
    let key = remote_id(&v["id"])?;
    let task = remote_id(&v["item_id"]).or_else(|| remote_id(&v["task_id"]))?;
    let a = &v["file_attachment"];
    let attachment=(text(&a["file_url"]).is_some()||text(&a["url"]).is_some()).then(||json!({
 "resourceType":text(&a["resource_type"]).unwrap_or("file"),"fileName":text(&a["file_name"]),
 "fileType":text(&a["file_type"]),"fileUrl":text(&a["file_url"]),"url":text(&a["url"]),"title":text(&a["title"])
 }));
    Some(
        json!({"id":key,"task":task,"deleted":v["is_deleted"]==true,"content":text(&v["content"]).unwrap_or(""),
 "author":remote_id(&v["posted_uid"]),"at":text(&v["posted_at"]).and_then(|s|s.parse::<chrono::DateTime<chrono::Utc>>().ok()),"attachment":attachment}),
    )
}
