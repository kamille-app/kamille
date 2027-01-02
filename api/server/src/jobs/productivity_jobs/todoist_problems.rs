//! Todoist refuses, answers late or wrongly, its tokens end, and another sync runs.
use super::todoist::{news, quiet};
use super::*;

const PUSH: Job = Job::TodoistQueued(r#"{"userId":"me"}"#);
const OPEN: &str = r#"{"userId":"me","trigger":"open"}"#;
const EXPIRED: &str =
    "UPDATE integration_credentials SET expires_at='@now+4m' WHERE account_id='#a1'";
const NO_REFRESH: &str = "UPDATE integration_credentials SET refresh_token_enc=NULL,refresh_token_iv=NULL,expires_at='@now+4m' WHERE account_id='#a1'";
const BUSY: &str = "INSERT INTO integration_sync_runs(id,account_id,started_at,status,trigger,created_at,updated_at)
    VALUES('#31','#a1','@now-5m','running','manual','@now-5m','@now-5m')";
const ASKED: &str =
    "INSERT INTO kamille_api_sync_jobs(account_id,generation,reason,requested_at,available_at)
    VALUES('#a1',gen_random_uuid(),'manual','@now-1m','@now-1m')";
const BOTH: &str =
    "UPDATE integration_accounts SET status='connected',last_synced_at='@now-2d' WHERE id='#a101'";

fn read_gives(ask: &Ask, reply: Reply) -> Option<Reply> {
    if ask.what() == "read" {
        Some(reply)
    } else {
        quiet(ask)
    }
}
fn token(value: Value) -> Option<Reply> {
    Some(Data(value))
}

pub(super) const SITUATIONS: &[Situation] = &[
    Situation {
        name: "Todoist fails, and works again",
        setup: "",
        jobs: &[(Job::TodoistPoll, ""), (Job::TodoistPoll, "")],
        answer: |ask| if ask.job == 0 { read_gives(ask, Status(500)) } else { quiet(ask) },
    },
    Situation {
        name: "too many requests, no permission, a broken answer, another place, and one that comes too late",
        setup: "",
        jobs: &[
            (Job::TodoistQueued(r#"{"userId":"me","trigger":"scheduled"}"#), ""),
            (PUSH, ""),
            (PUSH, ""),
            (PUSH, ""),
            (PUSH, ""),
        ],
        answer: |ask| {
            read_gives(ask, match ask.job {
                0 => Wait(429, vec![("retry-after", "120".into())]),
                1 => Status(403),
                2 => Broken,
                3 => Moved("/api.todoist.com/api/v1/elsewhere"),
                _ => Slow,
            })
        },
    },
    Situation {
        name: "an answer that is not this account's, or not whole",
        setup: "",
        jobs: &[
            (PUSH, ""),
            (PUSH, ""),
            (PUSH, ""),
            (PUSH, "UPDATE integration_sync_state SET cursor=NULL WHERE account_id='#a1'"),
            (PUSH, ""),
        ],
        answer: |ask| {
            let whole = json!({"sync_token":"whole","full_sync":true,"user":{"id":300},"projects":[],"sections":[],"labels":[],"items":[]});
            read_gives(ask, Data(match ask.job {
                0 => json!({"sync_token":"next","full_sync":false,"user":{"id":301}}),
                1 => json!({"full_sync":false}),
                2 => json!({"sync_token":"next","items":[{"id":"bad","content":"No project"}]}),
                3 => {
                    let mut half = whole;
                    half["sections"] = Value::Null;
                    half
                }
                _ => {
                    let mut stranger = whole;
                    stranger["user"] = json!({"id":"301"});
                    stranger
                }
            }))
        },
    },
    Situation {
        name: "tasks there that are below each other",
        setup: "",
        jobs: &[(PUSH, "")],
        answer: |ask| match ask.what() {
            "read" => news(ask, json!({"full_sync":ask.before > 0,"user":{"id":300},"projects":[],"sections":[],"labels":[],"items":[
                {"id":"x","content":"X","project_id":"inbox","parent_id":"y"},{"id":"y","content":"Y","project_id":"inbox","parent_id":"x"}]})),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "statistics that fail do not end a sync",
        setup: "DELETE FROM todoist_productivity WHERE user_id='me'",
        jobs: &[(Job::TodoistPoll, ""), (Job::TodoistPoll, "")],
        answer: |ask| match ask.what() {
            "stats" if ask.job == 0 => Some(Status(500)),
            "stats" => Some(Data(json!({"karma":null}))),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "access that ends soon",
        setup: EXPIRED,
        jobs: &[(PUSH, "")],
        answer: |ask| match ask.what() {
            "token" => token(json!({"access_token":"second-access","refresh_token":"second-refresh","expires_in":3600,"scope":"data:read_write"})),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "access that Todoist no longer takes",
        setup: "",
        jobs: &[(PUSH, "")],
        answer: |ask| match ask.what() {
            "read" if ask.before == 0 => Some(Status(401)),
            "token" => token(json!({"access_token":"second-access","refresh_token":"second-refresh","token_type":"Other"})),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "new access that Todoist does not take either",
        setup: "",
        jobs: &[(PUSH, ""), (PUSH, "")],
        answer: |ask| match ask.what() {
            "token" => token(json!({"access_token":"second-access","refresh_token":"second-refresh","expires_in":3600})),
            _ => read_gives(ask, Status(401)),
        },
    },
    Situation {
        name: "a refresh that Todoist refuses for good, for a person who wants no notice",
        setup: concat!("INSERT INTO user_preferences(user_id,preferences,created_at,updated_at)
             VALUES('me','{\"notifications\":{\"inApp\":{\"reconnectNeeded\":false}}}','@now-1d','@now-1d');",
            "UPDATE integration_credentials SET expires_at='@now+4m' WHERE account_id='#a1'"),
        jobs: &[(Job::TodoistPoll, "")],
        answer: |ask| match ask.what() {
            "token" => Some(Refused(400, json!({"error":"invalid_grant"}))),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "a refresh that fails for now, and one that is refused for good",
        setup: EXPIRED,
        jobs: &[(PUSH, ""), (PUSH, ""), (PUSH, ""), (PUSH, "")],
        answer: |ask| match ask.what() {
            "token" => Some(match ask.job {
                0 => Status(503),
                1 => Refused(400, json!({"error":"invalid_client"})),
                2 => Broken,
                _ => Refused(400, json!({"error":"invalid_grant"})),
            }),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "a refresh without a new refresh token",
        setup: EXPIRED,
        jobs: &[(PUSH, "")],
        answer: |ask| match ask.what() {
            "token" => token(json!({"access_token":"second-access","expires_in":3600})),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "a refresh that another process saves first",
        setup: EXPIRED,
        jobs: &[(PUSH, "")],
        answer: |ask| match ask.what() {
            // What the other one saves is the second person's pair, which decrypts here too.
            "token" => Some(Meanwhile(
                "UPDATE integration_credentials c SET access_token_enc=o.access_token_enc,access_token_iv=o.access_token_iv,
                   refresh_token_enc=o.refresh_token_enc,refresh_token_iv=o.refresh_token_iv,expires_at='@now+60m'
                 FROM integration_credentials o WHERE c.account_id='#a1' AND o.account_id='#a101'".into(),
                json!({"access_token":"second-access","refresh_token":"second-refresh","expires_in":3600}),
            )),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "old access without a refresh token",
        setup: NO_REFRESH,
        jobs: &[(PUSH, ""), (PUSH, "")],
        answer: quiet,
    },
    Situation {
        name: "two accounts, of which the first fails",
        setup: BOTH,
        jobs: &[(Job::TodoistPoll, "")],
        answer: |ask| match ask.what() {
            "read" if ask.before == 0 => Some(Status(500)),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "another sync is running",
        setup: BUSY,
        jobs: &[
            (Job::TodoistPoll, ""),
            (PUSH, ""),
            (Job::TodoistQueued(r#"{"userId":"me","trigger":"scheduled","attempt":9}"#), ""),
            (Job::TodoistQueued(r#"{"userId":"me","trigger":"push","attempt":10}"#), ""),
            (Job::TodoistQueued(OPEN), ""),
            (Job::TodoistManual, ASKED),
        ],
        answer: quiet,
    },
    Situation {
        name: "a sync that stopped half an hour ago",
        setup: "INSERT INTO integration_sync_runs(id,account_id,started_at,status,trigger,created_at,updated_at)
            VALUES('#31','#a1','@now-30m','running','manual','@now-30m','@now-30m')",
        jobs: &[(PUSH, "")],
        answer: quiet,
    },
    Situation {
        name: "a page that was opened, with and without news, and one that waited too long",
        setup: "",
        jobs: &[
            (Job::TodoistQueued(OPEN), ""),
            (Job::TodoistQueued(OPEN), ""),
            (Job::TodoistLate(OPEN), ""),
            (Job::TodoistLate(r#"{"userId":"me"}"#), ""),
        ],
        answer: |ask| match (ask.what(), ask.job) {
            ("read", 1) => news(ask, json!({"items":[{"id":"plumber","content":"From there","project_id":"inbox","child_order":5}]})),
            _ => quiet(ask),
        },
    },
    Situation {
        name: "syncs that the person asked for",
        setup: ASKED,
        jobs: &[
            (Job::TodoistManual, ""),
            (Job::TodoistManual, ""),
            (Job::TodoistManual, "INSERT INTO kamille_api_sync_jobs(account_id,generation,reason,requested_at,available_at)
                VALUES('#a1',gen_random_uuid(),'manual','@now-16m','@now-16m')"),
            (Job::TodoistManual, "UPDATE kamille_api_sync_jobs SET requested_at='@now-1m',available_at='@now+5m'"),
            (Job::TodoistManual, "UPDATE kamille_api_sync_jobs SET available_at='@now-1m'"),
        ],
        answer: |ask| if ask.job == 4 { read_gives(ask, Status(500)) } else { quiet(ask) },
    },
    Situation {
        name: "accounts that no job may use",
        setup: "UPDATE integration_accounts SET status='revoked' WHERE id='#a1'",
        jobs: &[
            (Job::TodoistPoll, ""),
            (PUSH, ""),
            (PUSH, "UPDATE integration_accounts SET status='connected',deleted_at='@now-1m' WHERE id='#a1'"),
            (Job::TodoistPoll, "UPDATE integration_accounts SET deleted_at=NULL WHERE id='#a1'; DELETE FROM integration_credentials WHERE account_id='#a1'"),
            (Job::TodoistQueued(r#"{}"#), ""),
            (Job::TodoistQueued(r#"{"userId":"nobody"}"#), ""),
        ],
        answer: quiet,
    },
    Situation {
        name: "noted changes that go to the queue",
        setup: "UPDATE integration_accounts SET status='connected' WHERE id='#a101';
            INSERT INTO kamille_api_effects(user_id,action,generation,available_at) VALUES
             ('me','todoist-push',gen_random_uuid(),'@now-1m'),('me','todoist-hook',gen_random_uuid(),'@now-1m'),('me','todoist-open',gen_random_uuid(),'@now-1m'),
             ('other','todoist-push',gen_random_uuid(),'@now-1m')",
        jobs: &[
            (Job::Dispatch, ""),
            // A page that was opened asks again only some time after a failure.
            (Job::Dispatch, "INSERT INTO kamille_api_effects(user_id,action,generation) VALUES('me','todoist-open',gen_random_uuid());
                INSERT INTO integration_sync_runs(account_id,started_at,finished_at,status,trigger,created_at,updated_at)
                 VALUES('#a1','@now-4m','@now-4m','error','open','@now-4m','@now-4m')"),
            (Job::Dispatch, "INSERT INTO kamille_api_effects(user_id,action,generation) VALUES('other','todoist-push',gen_random_uuid());
                UPDATE integration_accounts SET status='error' WHERE id='#a101'"),
        ],
        answer: quiet,
    },
    Situation {
        name: "another sync is running, and the queue takes no job",
        setup: BUSY,
        jobs: &[
            (Job::Queue("takes no job"), ""),
            (PUSH, ""),
            (Job::TodoistQueued(OPEN), ""),
            (Job::Queue("works"), ""),
            (PUSH, ""),
        ],
        answer: quiet,
    },
];
