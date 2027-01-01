//! Each way to renew the tokens of WHOOP, when the database fails. See `kept_tokens.rs`.
use super::*;
use crate::jobs::kept_tokens::{Fault, SHORT, Service, Situation, compare, key};
use Step::{Due, Erase, HalfHour, Later, Left, Off, Short, Start, Sync};
use kamille_platform::database::line::Cut;

#[derive(Clone, Copy, Debug)]
pub(super) enum Step {
    Sync,
    /// A sync that gets only the time of `SHORT`.
    Short,
    /// The person has just disconnected, and the access at WHOOP has to end, too.
    Left,
    /// The next poll, or the first one of a process that does not know when they did.
    Erase,
    /// The program starts again, and no poll is due.
    Start,
    /// A poll without the settings of WHOOP.
    Off,
    /// What the process does by itself between two polls.
    Due,
    HalfHour,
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
        name: "sync: another process has newer tokens",
        fault: Fault::Renewed,
        steps: &[Sync, Sync],
    },
    Situation {
        name: "sync: another process waits for the account",
        fault: Fault::Waiting,
        steps: &[Sync],
    },
    Situation {
        name: "sync: the database refuses the save at first",
        fault: Fault::Refusing,
        steps: &[Sync],
    },
    Situation {
        name: "sync: the stored token has no iv",
        fault: Fault::Nameless,
        steps: &[Sync],
    },
    Situation {
        name: "sync: the time of the run ends before the save works",
        fault: Fault::LostAndBusy,
        steps: &[Short, Later, Sync],
    },
    Situation {
        name: "disconnect: nothing fails",
        fault: Fault::None,
        steps: &[Erase],
    },
    Situation {
        name: "disconnect: the connection ends before the save",
        fault: Fault::Lost(Cut::Before),
        steps: &[Erase],
    },
    Situation {
        name: "disconnect: only the answer of the save is lost",
        fault: Fault::Lost(Cut::After),
        steps: &[Erase],
    },
    Situation {
        name: "disconnect: the save never works",
        fault: Fault::Never,
        steps: &[Erase],
    },
    Situation {
        name: "disconnect: the tokens cannot be read at first",
        fault: Fault::Unread,
        steps: &[Left, HalfHour, Erase],
    },
    Situation {
        name: "disconnect: WHOOP gives no new tokens at first",
        fault: Fault::Down { tokens: 1, data: 0 },
        steps: &[Left, HalfHour, Erase],
    },
    Situation {
        name: "disconnect: WHOOP does not end the access at first",
        fault: Fault::Down { tokens: 0, data: 2 },
        steps: &[Left, HalfHour, Erase],
    },
    Situation {
        name: "disconnect: WHOOP does not work at all",
        fault: Fault::Down { tokens: 9, data: 9 },
        steps: &[
            Left, HalfHour, Erase, HalfHour, Erase, HalfHour, Erase, Due, HalfHour, Due,
        ],
    },
    Situation {
        name: "disconnect: WHOOP does not work, and another process polls",
        fault: Fault::Down { tokens: 9, data: 9 },
        steps: &[Erase, HalfHour, Erase],
    },
    Situation {
        name: "disconnect: the program starts again, and WHOOP works now",
        fault: Fault::Down { tokens: 1, data: 0 },
        steps: &[Left, HalfHour, Start],
    },
    Situation {
        name: "disconnect: the program starts again, and WHOOP still does not work",
        fault: Fault::Down { tokens: 9, data: 9 },
        steps: &[Left, HalfHour, HalfHour, HalfHour, Start],
    },
    Situation {
        name: "disconnect: the settings of WHOOP are gone",
        fault: Fault::None,
        steps: &[Off],
    },
    Situation {
        name: "disconnect: the tokens were encrypted with another key",
        fault: Fault::Sealed,
        steps: &[Left],
    },
    Situation {
        name: "disconnect: the person connects again meanwhile",
        fault: Fault::Reconnected,
        steps: &[Left, HalfHour, HalfHour, HalfHour, HalfHour, Due, Sync],
    },
    Situation {
        name: "disconnect: the person deletes the account meanwhile",
        fault: Fault::Deleted,
        steps: &[Left],
    },
];
impl Service for Provider {
    type Step = Step;
    const SLUG: &'static str = "whoop";
    const SITUATIONS: &'static [Situation<Step>] = SITUATIONS;
    const STORED: &'static str = include_str!("tokens.txt");
    const TOKENS: &'static str = "/oauth/oauth2/token";
    const DATA: &'static str = "/developer/v2/";
    const REFUSED: (u16, &'static str) = (400, r#"{"error":"invalid_grant"}"#);
    const LEFT: &'static str =
        "'erasure',CASE WHEN a.settings?'whoopErasurePending' THEN 'pending' END,
        'tries',a.settings->'whoopErasureFailures'";

    fn at(base: String) -> Self {
        Self {
            client: Client::builder().no_proxy().build().unwrap(),
            base,
            id: "test".into(),
            secret: "test".into(),
            key: key(),
        }
    }
    fn setup(steps: &[Step]) -> String {
        if !steps.iter().any(|step| matches!(step, Left | Erase | Off)) {
            return String::new();
        }
        "UPDATE integration_accounts SET status='revoked',settings='{\"whoopErasurePending\":\"now\"}',
           updated_at=now()-interval '1 hour'"
            .into()
    }
    fn data(path: &str) -> Option<Value> {
        Some(match path {
            "user/measurement/body" => return None,
            "user/access" => Value::Null,
            _ => json!({"records":[]}),
        })
    }
    async fn step(&self, db: &PgPool, owner: &PgPool, step: Step) -> Value {
        let time = match step {
            Short => SHORT,
            Left => {
                let sql = "SELECT id,settings->>'whoopErasurePending' FROM integration_accounts";
                let (account, mark): (Uuid, String) =
                    sqlx::query_as(sql).fetch_one(owner).await.unwrap();
                disconnect::begin(account, &mark, std::time::SystemTime::now());
                RUN
            }
            Sync | Erase => RUN,
            Off => return poll_with(db, Ok(None)).await.unwrap(),
            Start => {
                disconnect::start_again(db, self).await;
                return Value::Null;
            }
            Due => {
                disconnect::due(db).await;
                return Value::Null;
            }
            Later | HalfHour => {
                let time = if matches!(step, Later) {
                    "1 day"
                } else {
                    "30 minutes"
                };
                sqlx::query(
                    "WITH r AS (UPDATE integration_sync_runs SET started_at=started_at-$1::interval)
                     UPDATE integration_accounts SET updated_at=updated_at-$1::interval",
                )
                .bind(time)
                .execute(owner)
                .await
                .unwrap();
                if matches!(step, HalfHour) {
                    disconnect::pass(Duration::from_secs(30 * 60));
                }
                return Value::Null;
            }
        };
        let result = run(db, self, time).await;
        result.unwrap_or_else(|error| json!(format!("{error:?}")))
    }
}

#[tokio::test]
#[ignore = "needs the database of scripts/queue-maintenance.sh"]
async fn whoop_keeps_renewed_tokens() {
    compare::<Provider>().await;
}
