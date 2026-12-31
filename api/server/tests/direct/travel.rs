use super::{
    check,
    direct_sharing::{Person, Way, befriend, body},
};
use reqwest::Method;
use serde_json::{Value, json};

const VILLAGE: &str = "e0000000-0000-4000-8000-000000000001";

/// `friend` becomes a friend of `owner`. `other` stays someone else.
pub async fn run(owner: &Person<'_>, friend: &Person<'_>, other: &Person<'_>) {
    let change = async |person: &Person<'_>, method: Method, path: &str, sent: Value, status| {
        check(
            person.send(Way::Web, method, &format!("travel{path}"), sent),
            status,
        )
        .await;
    };
    let mine = async |person: &Person<'_>| body(person.get(Way::Web, "travel"), 200).await;
    let empty = json!({"visibility":"private","marks":[],"places":[]});
    assert_eq!(mine(owner).await, empty);

    // A pin, saved twice as after a lost answer, and then changed.
    let path = format!("/places/{VILLAGE}");
    let village = json!({"name":" Test Village ","country":"US","region":"US-VT",
        "latitude":44.26,"longitude":-72.58,"year":2021,"month":9});
    for _ in 0..2 {
        change(owner, Method::PUT, &path, village.clone(), 204).await;
    }
    let saved = json!({"id":VILLAGE,"name":"Test Village","country":"US","region":"US-VT",
        "latitude":44.3,"longitude":-72.6,"year":2021,"month":9});
    assert_eq!(mine(owner).await["places"], json!([saved]));
    let hill = json!({"name":"Test Hill","latitude":0,"longitude":-180});
    change(owner, Method::PUT, &path, hill, 204).await;
    let bare = json!({"id":VILLAGE,"name":"Test Hill","country":null,"region":null,
        "latitude":0,"longitude":-180,"year":null,"month":null});
    let places = mine(owner).await["places"].take();
    assert_eq!(places[0]["latitude"].as_f64(), Some(0.0));
    assert_eq!(places[0]["longitude"].as_f64(), Some(-180.0));
    for key in ["id", "name", "country", "region", "year", "month"] {
        assert_eq!(places[0][key], bare[key], "{key}");
    }
    change(owner, Method::PUT, &path, village.clone(), 204).await;

    // Nobody else can change it, and they do not learn that it exists.
    change(other, Method::PUT, &path, village.clone(), 404).await;
    change(other, Method::DELETE, &path, Value::Null, 204).await;
    assert_eq!(mine(owner).await["places"], json!([saved]));
    assert_eq!(mine(other).await, empty);

    for code in ["PT", "US-VT", "PT"] {
        change(
            owner,
            Method::PUT,
            &format!("/marks/{code}"),
            Value::Null,
            204,
        )
        .await;
    }
    assert_eq!(mine(owner).await["marks"], json!(["PT", "US-VT"]));
    change(owner, Method::DELETE, "/marks/PT", Value::Null, 204).await;
    assert_eq!(mine(owner).await["marks"], json!(["US-VT"]));

    let mut wrong = village.clone();
    wrong["region"] = json!("CA-ON");
    for (path, sent) in [
        (path.as_str(), wrong),
        ("/places/not-an-id", village.clone()),
        ("/marks/Portugal", Value::Null),
        ("/marks/us", Value::Null),
        ("/sharing", json!({"visibility":"public"})),
    ] {
        change(owner, Method::PUT, path, sent, 400).await;
    }

    // Only friends, only once it is shared, and without the dates.
    // `owner` asks, because they declined `friend` before.
    befriend(Way::Web, owner, "ask", friend.id, Ok("request_sent")).await;
    befriend(Way::Web, friend, "accept", owner.id, Ok("friends")).await;
    let seen = async |viewer: &Person<'_>, status: u16| {
        let path = format!("travel/people/{}", owner.id);
        body(viewer.get(Way::Web, &path), status).await
    };
    let card = async |viewer: &Person<'_>| {
        let path = format!("social/profile/{}", owner.id);
        body(viewer.get(Way::Web, &path), 200).await["travel"].take()
    };
    for viewer in [owner, friend, other] {
        seen(viewer, 404).await;
        assert_eq!(card(viewer).await, Value::Null);
    }
    let share = |visibility: &str| json!({"visibility":visibility});
    change(owner, Method::PUT, "/sharing", share("followers"), 204).await;
    let shared = json!({"marks":["US-VT"],"places":[{"id":VILLAGE,"name":"Test Village",
        "country":"US","region":"US-VT","latitude":44.3,"longitude":-72.6}]});
    for viewer in [owner, friend] {
        assert_eq!(seen(viewer, 200).await, shared);
        assert_eq!(card(viewer).await, true);
    }
    seen(other, 404).await;
    assert_eq!(card(other).await, Value::Null);
    let signed_out = owner
        .client
        .get(format!("{}/api/social/profile/{}", super::URL, owner.id));
    assert!(body(signed_out, 200).await.get("travel").is_none());

    change(owner, Method::PUT, "/sharing", share("private"), 204).await;
    seen(friend, 404).await;
    change(owner, Method::DELETE, &path, Value::Null, 204).await;
    change(owner, Method::DELETE, "/marks/US-VT", Value::Null, 204).await;
    assert_eq!(mine(owner).await, empty);
}
