//! Songs that are on most playlists, and playlists of other people.
use super::{
    Malformed,
    details::Resources,
    time::{expiry, now},
};
use kamille_shared::json::{iso_millis, rows};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Owner {
    name: String,
    image: Option<String>,
    owner_name: Option<String>,
    owner_id: Option<String>,
}
fn component(id: &str) -> String {
    let mut text = String::new();
    for byte in id.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            text.push(byte as char);
        } else {
            use std::fmt::Write;
            let _ = write!(text, "%{byte:02X}");
        }
    }
    text
}
/// The first ten that still have all their details.
pub(crate) fn most_playlists(ranked: &[Value], assets: &Resources) -> Vec<Value> {
    ranked.iter().filter_map(|row|{
        let track=assets.get("track",row["id"].as_str()?)?;
        let album=&track["album"];
        let mut until=expiry(row).min(expiry(&track));
        let mut lists=rows(&row["playlists"]).iter().filter_map(|held|{
            let list=assets.get("playlist",held.as_str()?)?;
            until=until.min(expiry(&list));
            Some(json!({"id":held,"name":list["name"]}))
        }).collect::<Vec<_>>();
        lists.sort_by_cached_key(|p|p["name"].as_str().unwrap_or_default().to_lowercase());
        if until<=now(){return None}
        Some(json!({"id":row["id"],"name":track["name"],"url":track["url"],"image":album["image"],
            "album":{"name":album["name"],"url":album["url"]},
            "artists":rows(&track["artists"]).iter().map(|a|json!({"id":a["id"],"name":a["name"],"url":a["url"]})).collect::<Vec<_>>(),
            "playlistCount":row["count"],"playlists":lists,"expiresAt":until}))
    }).take(10).collect()
}

/// Where the plays came from. `open` reads the encrypted details of an owner.
pub(crate) fn others_playlists<E: From<Malformed>>(
    sources: &Value,
    ttl: i64,
    open: impl Fn(&Value) -> Result<Owner, E>,
) -> Result<Value, E> {
    let since = rows(sources)
        .iter()
        .filter_map(|r| r["first"].as_i64())
        .min()
        .and_then(iso_millis);
    let mut spotify = 0;
    let mut unknown = 0;
    let mut others = Vec::new();
    for source in rows(sources) {
        let count = source["plays"].as_i64().ok_or(Malformed)?;
        let Some(id) = source["id"].as_str() else {
            continue;
        };
        match source["owner"].as_str() {
            Some("spotify") => spotify += count,
            None | Some("unknown") => unknown += count,
            Some("other")
                if others.len() < 10 && source["enc"].is_string() && source["iv"].is_string() =>
            {
                let detail: Owner = open(source)?;
                let oid = component(detail.owner_id.as_deref().unwrap_or_default());
                let until = expiry(source)
                    .min(source["ownerExpiresAt"].as_i64().ok_or(Malformed)?)
                    .min(source["first"].as_i64().ok_or(Malformed)? + ttl);
                if until <= now() {
                    continue;
                }
                others.push(json!({"id":id,"name":detail.name,"image":detail.image,"url":format!("https://open.spotify.com/playlist/{id}"),
                   "owner":{"name":detail.owner_name,"url":format!("https://open.spotify.com/user/{oid}")},"listed":source["listed"],
                   "plays":count,"songs":source["songs"],"lastPlayedAt":source["last"].as_i64().and_then(iso_millis),"expiresAt":until}));
            }
            _ => {}
        }
    }
    Ok(json!({"since":since,"spotifyPlays":spotify,"unknownPlays":unknown,"playlists":others}))
}
