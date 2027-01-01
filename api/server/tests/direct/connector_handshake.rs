use super::{
    URL,
    direct_sharing::{Person, Way, body},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::Method;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use url::Url;

/// Newest first. A client that asks for another version is offered the first.
const VERSIONS: [&str; 5] = [
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
    "2024-10-07",
];

/// How a connector starts, for a grant to read and one to read and log.
pub async fn run(owner: &Person<'_>, other: &Person<'_>) {
    // The second account has every tool, the first not the hidden ones.
    for (person, every) in [(owner, false), (other, true)] {
        for scope in ["read", "read write"] {
            let bearer = grant(person, scope).await;
            let connector = Connector { person, bearer };
            connector.start(scope == "read write", every).await;
        }
    }
}

/// Approve a public client for a scope and exchange its code.
pub async fn grant(person: &Person<'_>, scope: &str) -> String {
    let verifier = "v".repeat(64);
    let back = "http://127.0.0.1/return";
    let approved = json!({
        "client_id": "direct-fixture", "redirect_uri": back, "response_type": "code",
        "scope": "read write", "state": "handshake", "code_challenge_method": "S256",
        "code_challenge": URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())),
        "approve": true, "grantedScope": scope,
    });
    let consent = person.send(Way::Web, Method::POST, "oauth/consent", approved);
    let answer = body(consent, 200).await;
    let url = Url::parse(answer["redirectTo"].as_str().unwrap()).unwrap();
    let code = url.query_pairs().find(|(k, _)| k == "code").unwrap().1;
    let issued = person
        .client
        .post(format!("{URL}/oauth/token"))
        .json(
            &json!({"grant_type":"authorization_code","client_id":"direct-fixture","code":code,
            "code_verifier":verifier,"redirect_uri":back}),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(issued.status(), 200);
    let issued: Value = issued.json().await.unwrap();
    assert_eq!(issued["scope"], scope);
    issued["access_token"].as_str().unwrap().to_owned()
}

struct Connector<'a> {
    person: &'a Person<'a>,
    bearer: String,
}

impl Connector<'_> {
    async fn send(&self, version: Option<&str>, message: Value) -> (u16, Value) {
        let mut request = self
            .person
            .client
            .post(format!("{URL}/mcp"))
            .header("accept", "application/json, text/event-stream")
            .bearer_auth(&self.bearer)
            .json(&message);
        if let Some(version) = version {
            request = request.header("mcp-protocol-version", version);
        }
        let response = request.send().await.unwrap();
        assert!(!response.headers().contains_key("mcp-session-id"));
        let status = response.status().as_u16();
        let text = response.text().await.unwrap();
        let answer = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap()
        };
        (status, answer)
    }

    async fn start(&self, writes: bool, every: bool) {
        let catalog: Value =
            serde_json::from_str(include_str!("../../src/public/mcp/catalog.json")).unwrap();
        let hidden = catalog["hidden"].as_array().unwrap();
        let tools: Vec<_> = catalog["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|t| writes || t["annotations"]["readOnlyHint"] == true)
            .filter(|t| every || !hidden.contains(&t["name"]))
            .collect();
        // Named here too, so that a change of the catalog's marks is noticed.
        for (name, there) in [
            ("whoami", true),
            ("list_tasks", true),
            ("add_task", writes),
            ("delete_food_entry", writes),
            ("list_bowel_movements", every),
            ("log_bowel_movement", every && writes),
        ] {
            assert_eq!(tools.iter().any(|t| t["name"] == name), there, "{name}");
        }
        let list = json!({"jsonrpc":"2.0","id":"list","method":"tools/list"});
        let listed = (
            200,
            json!({"jsonrpc":"2.0","id":"list","result":{"tools":tools}}),
        );

        // The server keeps no session, so a request before the handshake gets
        // the same answer as one after it.
        assert_eq!(self.send(None, list.clone()).await, listed);
        let ping = json!({"jsonrpc":"2.0","id":7,"method":"ping"});
        let pong = json!({"jsonrpc":"2.0","id":7,"result":{}});
        assert_eq!(self.send(None, ping).await, (200, pong));

        let hello = |version: Value| {
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":version,
                "capabilities":{"roots":{"listChanged":true}},"clientInfo":{"name":"Test","version":"1"}}})
        };
        let instructions = &catalog[if every { "instructions" } else { "standard" }];
        let asked = VERSIONS
            .map(|v| (v, v))
            .into_iter()
            .chain(["2099-01-01", "2024-10-08", "1.0", ""].map(|v| (v, VERSIONS[0])));
        for (asked, agreed) in asked {
            let welcome = json!({"jsonrpc":"2.0","id":1,"result":{
                "protocolVersion": agreed,
                "capabilities": {"tools":{"listChanged":true}},
                "serverInfo": {"name":"kamille","version":"1.0.0"},
                "instructions": instructions,
            }});
            assert_eq!(
                self.send(None, hello(json!(asked))).await,
                (200, welcome),
                "{asked}"
            );
        }

        // An incomplete introduction is refused, and so is one in a batch.
        let mut unnamed = hello(json!(VERSIONS[0]));
        unnamed["params"]["clientInfo"] = json!({"version":"1"});
        let mut incapable = hello(json!(VERSIONS[0]));
        incapable["params"]["capabilities"] = json!([]);
        for wrong in [
            hello(Value::Null),
            hello(json!(20251125)),
            unnamed,
            incapable,
        ] {
            let (status, answer) = self.send(None, wrong).await;
            assert_eq!((status, &answer["error"]["code"]), (200, &json!(-32602)));
            assert!(answer.get("result").is_none());
        }
        let both = json!([hello(json!(VERSIONS[0])), list]);
        let (status, answer) = self.send(None, both).await;
        assert_eq!((status, &answer["error"]["code"]), (400, &json!(-32600)));

        // After the handshake the client names the version that was agreed.
        let ready = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
        for version in VERSIONS {
            let sent = self.send(Some(version), ready.clone()).await;
            assert_eq!(sent, (202, Value::Null));
            assert_eq!(self.send(Some(version), list.clone()).await, listed);
        }
        let (status, answer) = self.send(Some("2099-01-01"), list).await;
        assert_eq!((status, &answer["error"]["code"]), (400, &json!(-32000)));
        // A new handshake is the way out of a version the server does not have.
        let restart = self
            .send(Some("2099-01-01"), hello(json!(VERSIONS[1])))
            .await;
        assert_eq!(restart.1["result"]["protocolVersion"], VERSIONS[1]);
    }
}
