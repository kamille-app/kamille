//! Each way to renew the tokens of Hardcover, when the database fails. See `kept_tokens.rs`.
use super::{interactive, library, renewal};
use crate::jobs::kept_tokens::{Fault, Service, Situation, compare};
use Step::{Disconnect, Search, Sync, Wait};
use kamille_platform::{database::line::Cut, outside};
use serde_json::{Value, json};
use sqlx::PgPool;

#[derive(Clone, Copy, Debug)]
pub(super) enum Step {
    /// A person searches for a book, and waits.
    Search,
    /// The sync of their library.
    Sync,
    /// The person disconnects Hardcover.
    Disconnect,
    /// As long as a save is open.
    Wait,
}
const SITUATIONS: &[Situation<Step>] = &[
    Situation {
        name: "search: nothing fails",
        fault: Fault::None,
        steps: &[Search, Search],
    },
    Situation {
        name: "search: the connection ends before the save",
        fault: Fault::Lost(Cut::Before),
        steps: &[Search, Search],
    },
    Situation {
        name: "search: only the answer of the save is lost",
        fault: Fault::Lost(Cut::After),
        steps: &[Search, Search],
    },
    Situation {
        name: "search: another process has newer tokens",
        fault: Fault::Renewed,
        steps: &[Search, Search],
    },
    Situation {
        name: "search: another process waits for the account",
        fault: Fault::Waiting,
        steps: &[Search],
    },
    Situation {
        name: "search: another process has the account before the save works",
        fault: Fault::LostAndBusy,
        steps: &[Search, Search, Wait, Search],
    },
    Situation {
        name: "search: the stored token has no iv",
        fault: Fault::Nameless,
        steps: &[Search],
    },
    Situation {
        name: "search: the person closes the page before the save",
        fault: Fault::Closed,
        steps: &[Search, Wait, Search],
    },
    Situation {
        name: "search: another one between two tries of the save",
        fault: Fault::Overtaken,
        steps: &[Search, Wait, Search],
    },
    Situation {
        name: "search: more of them while the database refuses the save",
        fault: Fault::RefusingLonger,
        steps: &[Search, Search, Sync, Wait, Search],
    },
    Situation {
        name: "search: the save never works",
        fault: Fault::Never,
        steps: &[Search, Search, Wait, Search, Search],
    },
    Situation {
        name: "search: the person connects again while the save is open",
        fault: Fault::ReconnectedAfter,
        steps: &[Search, Search, Wait, Search],
    },
    Situation {
        name: "search: the person disconnects while the save is open",
        fault: Fault::RefusingLonger,
        steps: &[Search, Disconnect, Search, Wait, Search],
    },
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
        name: "sync: another process has newer tokens",
        fault: Fault::Renewed,
        steps: &[Sync, Sync],
    },
    Situation {
        name: "sync: the database refuses the save for longer than a request waits",
        fault: Fault::RefusingLonger,
        steps: &[Sync, Sync],
    },
];

struct Hardcover;
impl Service for Hardcover {
    type Step = Step;
    const SLUG: &'static str = "hardcover";
    const SITUATIONS: &'static [Situation<Step>] = SITUATIONS;
    const STORED: &'static str = include_str!("tokens.txt");
    const TOKENS: &'static str = "/api.hardcover.app/oauth2/token";
    const DATA: &'static str = "/api.hardcover.app/v1/";
    const REFUSED: (u16, &'static str) = (400, r#"{"error":"invalid_grant"}"#);
    const LEFT: &'static str =
        "'told',(SELECT count(*) FROM notifications WHERE user_id=a.user_id)";
    const BESIDE: Option<Step> = Some(Search);

    fn at(base: String) -> Self {
        outside::stand_in_at(base.trim_start_matches("http://").parse().unwrap());
        Self
    }
    fn setup(_: &[Step]) -> String {
        String::new()
    }
    /// An answer for each query: one book, and a library without any.
    fn data(path: &str, _: &str) -> Option<Value> {
        let found = json!([{"document":{"id":"987","title":"A title","author_names":["Writer"]}}]);
        (path == "graphql")
            .then(|| json!({"data":{"search":{"results":{"hits":found}},"user_books":[]}}))
    }
    async fn step(&self, db: &PgPool, owner: &PgPool, step: Step) -> Value {
        match step {
            Search => match interactive::search(db, "me", "A title", "a title", false).await {
                Ok(books) => json!(books.len()),
                Err(error) => json!(format!("{error:?}")),
            },
            Sync => library::rehearsal::once(db, "me").await,
            Disconnect => {
                for sql in [
                    "DELETE FROM integration_credentials",
                    "UPDATE integration_accounts SET status='revoked'",
                ] {
                    sqlx::query(sql).execute(owner).await.unwrap();
                }
                Value::Null
            }
            Wait => {
                renewal::none_open().await;
                Value::Null
            }
        }
    }
}

#[tokio::test]
#[ignore = "needs the database of scripts/queue-maintenance.sh"]
async fn hardcover_keeps_renewed_tokens() {
    compare::<Hardcover>().await;
}
