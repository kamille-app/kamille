//! Each way to renew the tokens of GitHub, when the database fails. See `kept_tokens.rs`. Only
//! the one open run of an account renews them, so no other process can have newer ones.
use super::*;
use crate::jobs::kept_tokens::{Fault, SHORT, Service, Situation, compare, key};
use Step::{Later, Short, Sync};
use kamille_platform::database::line::Cut;

#[derive(Clone, Copy, Debug)]
pub(super) enum Step {
    Sync,
    /// A sync that gets only the time of `SHORT`.
    Short,
    /// A day passes.
    Later,
}
const SITUATIONS: &[Situation<Step>] = &[
    Situation {
        name: "sync: nothing fails",
        fault: Fault::None,
        steps: &[Sync, Sync],
    },
    Situation {
        name: "sync: the connection ends before the save",
        fault: Fault::Lost(Cut::Before),
        steps: &[Sync, Sync],
    },
    Situation {
        name: "sync: only the answer of the save is lost",
        fault: Fault::Lost(Cut::After),
        steps: &[Sync, Sync],
    },
    Situation {
        name: "sync: the person connects again while GitHub answers",
        fault: Fault::Reconnected,
        steps: &[Sync, Sync],
    },
    Situation {
        name: "sync: another process has the account",
        fault: Fault::Busy,
        steps: &[Sync, Sync],
    },
    Situation {
        name: "sync: the database refuses the save at first",
        fault: Fault::Refusing,
        steps: &[Sync, Sync],
    },
    Situation {
        name: "sync: the time of the run ends before the save works",
        fault: Fault::LostAndBusy,
        steps: &[Short, Later, Sync],
    },
];
impl Service for App {
    type Step = Step;
    const SLUG: &'static str = "github";
    const SITUATIONS: &'static [Situation<Step>] = SITUATIONS;
    const STORED: &'static str = include_str!("tokens.txt");
    const TOKENS: &'static str = "/access_token";
    const DATA: &'static str = "/";
    const REFUSED: (u16, &'static str) = (200, r#"{"error":"bad_refresh_token"}"#);
    const LEFT: &'static str = "'contributions',(SELECT count(*) FROM github_activity)";

    fn at(base: String) -> Self {
        let api = url::Url::parse(&format!("{base}/")).unwrap();
        App {
            id: "test".into(),
            secret: "test".into(),
            key: key(),
            client: reqwest::Client::builder().no_proxy().build().unwrap(),
            token: api.join("access_token").unwrap(),
            api,
        }
    }
    fn setup(_: &[Step]) -> String {
        String::new()
    }
    fn words(_: Step) -> &'static [&'static str] {
        // One statement, without a transaction.
        &["renew"]
    }
    fn data(path: &str, body: &str) -> Option<Value> {
        Some(match path {
            "graphql" => rehearsal::answer(&serde_json::from_str(body).unwrap()),
            "user/installations" => json!({"installations":[]}),
            _ => return None,
        })
    }
    async fn step(&self, db: &PgPool, owner: &PgPool, step: Step) -> Value {
        let time = match step {
            Sync => sync::RUN,
            Short => SHORT,
            Later => {
                sqlx::query(
                    "UPDATE integration_sync_runs SET started_at=started_at-interval '1 day'",
                )
                .execute(owner)
                .await
                .unwrap();
                return Value::Null;
            }
        };
        match sync::once(db, Some("me"), self, time).await {
            Ok(result) => json!(result.map(|(stats, _)| stats)),
            Err(error) => json!(format!("{error:?}")),
        }
    }
}

#[tokio::test]
#[ignore = "needs the database of scripts/queue-maintenance.sh"]
async fn github_keeps_renewed_tokens() {
    compare::<App>().await;
}
