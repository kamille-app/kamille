//! Each way to renew the tokens of GitHub, when the database fails. See `kept_tokens.rs`. Only
//! the one open run of an account renews them, so no other process can have newer ones.
use super::*;
use crate::jobs::{
    kept_tokens::{Fault, SHORT, Service, Situation, compare, key},
    productivity_queue::github_round,
};
use Step::{Later, Poll, Short, Sync};
use bullmq::options::RedisConnectionOptions;
use kamille_platform::database::line::Cut;

#[derive(Clone, Copy, Debug)]
pub(super) enum Step {
    Sync,
    /// A sync that gets only the time of `SHORT`.
    Short,
    /// A day passes.
    Later,
    /// A poll without the settings of GitHub. The person has disconnected, and the program has
    /// stopped before it could delete the keys.
    Poll,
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
    Situation {
        name: "sync: the save works late, and then the end of the run",
        fault: Fault::RefusingTheEnd,
        steps: &[Sync, Sync],
    },
    Situation {
        name: "sync: the save never works",
        fault: Fault::Never,
        steps: &[Sync, Later, Sync],
    },
    // The save needs more than one try, so the run may not renew again.
    Situation {
        name: "sync: the save works late, and GitHub does not take the new token",
        fault: Fault::Rejected,
        steps: &[Sync, Later, Sync],
    },
    Situation {
        name: "disconnect: interrupted, and the settings of GitHub are gone",
        fault: Fault::None,
        steps: &[Poll],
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
    fn setup(steps: &[Step]) -> String {
        if !steps.iter().any(|step| matches!(step, Poll)) {
            return String::new();
        }
        "UPDATE integration_accounts SET status='revoked',updated_at=now()-interval '1 hour';
         INSERT INTO github_activity(user_id,kind,external_id,repo_id,day,occurred_at,created_at,updated_at)
           VALUES('me','commit','one','one','2026-11-01','2026-11-01 11:45',now(),now())"
            .into()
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
            Poll => {
                // This never reaches a queue.
                let counts = github_round(db, &RedisConnectionOptions::default()).await;
                return json!(counts.map_err(|()| "failed"));
            }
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
