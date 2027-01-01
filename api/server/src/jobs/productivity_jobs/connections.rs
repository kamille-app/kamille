//! Todoist and GitHub accounts that are connected and disconnected.
use super::*;

const TODOIST_GONE: &str = "DELETE FROM integration_accounts WHERE id='#a1'";

/// Both services let the person in. The tokens say who it is.
fn welcome(ask: &Ask) -> Option<Reply> {
    Some(Data(
        match (ask.what(), ask.place.starts_with("api.todoist.com")) {
            ("token", true) => {
                json!({"access_token":"new-access","refresh_token":"new-refresh","expires_in":3600,"scope":"data:read_write,data:delete"})
            }
            ("token", false) => {
                json!({"access_token":"new-access","refresh_token":"new-refresh","expires_in":"28800",
            "refresh_token_expires_in":15811200,"token_type":"bearer","scope":""})
            }
            ("user", _) => json!({"user":{"id":"300"}}),
            ("KamilleViewer", _) => {
                json!({"data":{"viewer":{"id":"node","databaseId":500,"login":"me","createdAt":"2020-01-01T00:00:00Z"}}})
            }
            ("api.github.com/user/installations", _) => json!({"total_count":1}),
            ("api.todoist.com/api/v1/revoke", _) => json!({}),
            _ => return Some(Status(204)),
        },
    ))
}

pub(super) const SITUATIONS: &[Situation] = &[
    Situation {
        name: "Todoist is connected for the first time",
        setup: TODOIST_GONE,
        jobs: &[(Job::TodoistAccount, ""), (Job::TodoistAccount, "link code")],
        answer: |ask| match ask.what() {
            "token" => Some(Data(json!({"access_token":"new-access"}))),
            _ => welcome(ask),
        },
    },
    Situation {
        name: "the same Todoist account is connected again, with changes that wait and a sync that runs",
        setup: "UPDATE integration_accounts SET status='error',last_error='Reconnect Todoist' WHERE id='#a1';
            UPDATE integration_sync_state SET cursor=cursor||'{\"pendingPush\":{\"todoistId\":\"300\"}}',last_status='error',last_error='Reconnect Todoist' WHERE account_id='#a1';
            INSERT INTO integration_sync_runs(id,account_id,started_at,status,trigger,created_at,updated_at) VALUES('#31','#a1','@now-5m','running','push','@now-5m','@now-5m');
            INSERT INTO notifications(user_id,kind,data,dedupe_key,created_at) VALUES('me','reconnectNeeded','{\"provider\":\"todoist\"}','reconnect:todoist','@now-1m')",
        jobs: &[(Job::TodoistAccount, "link code")],
        answer: welcome,
    },
    Situation {
        name: "another Todoist account takes the place of the first",
        setup: "",
        jobs: &[(Job::TodoistAccount, "link code")],
        answer: |ask| match ask.what() {
            "user" => Some(Data(json!({"user":{"id":777}}))),
            _ => welcome(ask),
        },
    },
    Situation {
        name: "Todoist connections that fail",
        setup: "",
        jobs: &[
            (Job::TodoistAccount, "link code"),
            (Job::TodoistAccount, "link code"),
            (Job::TodoistAccount, "link code"),
            (Job::TodoistAccount, "link of-someone-else"),
            (Job::TodoistAccount, "link with\u{1}control"),
            (Job::TodoistAccount, "link too-old"),
        ],
        answer: |ask| match (ask.what(), ask.job) {
            ("token", 0) => Some(Refused(400, json!({"error":"bad_authorization_code"}))),
            ("user", 1) => Some(Status(403)),
            ("user", 2) => Some(Data(json!({"user":{"id":0}}))),
            _ => welcome(ask),
        },
    },
    Situation {
        name: "Todoist is disconnected, twice",
        setup: "INSERT INTO integration_sync_runs(id,account_id,started_at,status,trigger,created_at,updated_at) VALUES('#31','#a1','@now-5m','running','push','@now-5m','@now-5m');
            INSERT INTO kamille_api_sync_jobs(account_id,generation,reason) VALUES('#a1',gen_random_uuid(),'manual')",
        jobs: &[
            (Job::TodoistAccount, "unlink"),
            (Job::TodoistAccount, "unlink"),
            (Job::TodoistAccount, "unlink"),
        ],
        answer: welcome,
    },
    Situation {
        name: "Todoist is disconnected, and does not confirm it",
        setup: "",
        jobs: &[(Job::TodoistAccount, "unlink")],
        answer: |_| Some(Status(500)),
    },
    Situation {
        name: "GitHub is connected for the first time, without an installation",
        setup: "DELETE FROM integration_accounts WHERE id='#a2'",
        jobs: &[(Job::GithubAccount, ""), (Job::GithubAccount, "link code")],
        answer: |ask| match ask.what() {
            "api.github.com/user/installations" => Some(Data(json!({"total_count":0}))),
            _ => welcome(ask),
        },
    },
    Situation {
        name: "the same GitHub account is connected again, and keeps its history and choices",
        setup: "UPDATE integration_accounts SET status='error',settings='{\"shareTotals\":false,\"login\":\"old\",\"connectedAt\":\"2020-01-01T00:00:00.000Z\"}' WHERE id='#a2';
            UPDATE integration_sync_state SET cursor='{\"v\":1}' WHERE account_id='#a2';
            INSERT INTO github_activity(user_id,kind,external_id,repo_id,day,occurred_at,created_at,updated_at) VALUES('me','comment','kept','open','2020-01-01','2020-01-01','@now-2d','@now-2d');
            INSERT INTO notifications(user_id,kind,data,dedupe_key,created_at) VALUES('me','reconnectNeeded','{\"provider\":\"github\"}','reconnect:github','@now-1m'),
             ('me','syncFailures','{\"provider\":\"github\"}','sync:github','@now-1m')",
        jobs: &[(Job::GithubAccount, "link code")],
        answer: |ask| match ask.what() {
            "api.github.com/user/installations" => Some(Status(500)),
            _ => welcome(ask),
        },
    },
    Situation {
        name: "another GitHub account takes the place of the first, whose history goes",
        setup: "UPDATE integration_accounts SET settings='{\"shareTotals\":true}' WHERE id='#a2';
            INSERT INTO github_repositories(user_id,repo_id,name_with_owner,created_at,updated_at) VALUES('me','open','me/open','@now-2d','@now-2d');
            INSERT INTO github_activity(user_id,kind,external_id,repo_id,day,occurred_at,created_at,updated_at) VALUES('me','comment','gone','open','2020-01-01','2020-01-01','@now-2d','@now-2d');
            INSERT INTO github_pull_requests(user_id,pr_id,repo_id,number,state,opened_at,remote_updated_at,created_at,updated_at) VALUES('me','gone','open',1,'open','2020-01-01','2020-01-01','@now-2d','@now-2d')",
        jobs: &[(Job::GithubAccount, "link code")],
        answer: |ask| match ask.what() {
            "KamilleViewer" => Some(Data(json!({"data":{"viewer":{"id":"other","databaseId":501,"login":"me-too","createdAt":"2020-01-01T00:00:00Z"}}}))),
            _ => welcome(ask),
        },
    },
    Situation {
        name: "GitHub connections that fail",
        setup: "",
        jobs: &[
            (Job::GithubAccount, "link code"),
            (Job::GithubAccount, "link code"),
            (Job::GithubAccount, "link code"),
            (Job::GithubAccount, "link code"),
            (Job::GithubAccount, "link of-someone-else"),
            (Job::GithubAccount, "link too-old"),
        ],
        answer: |ask| match (ask.what(), ask.job) {
            ("token", 0) => Some(Data(json!({"error":"bad_verification_code"}))),
            ("token", 1) => Some(Status(500)),
            ("KamilleViewer", 2) => Some(Data(json!({"errors":[{"type":"OTHER"}]}))),
            ("KamilleViewer", 3) => Some(Data(json!({"data":{"viewer":{"id":"node","databaseId":0,"login":"me","createdAt":"2020-01-01T00:00:00Z"}}}))),
            _ => welcome(ask),
        },
    },
    Situation {
        name: "GitHub is disconnected, twice, and its history goes",
        setup: "INSERT INTO github_activity(user_id,kind,external_id,repo_id,day,occurred_at,created_at,updated_at) VALUES('me','comment','gone','open','2020-01-01','2020-01-01','@now-2d','@now-2d');
            UPDATE integration_accounts SET settings='{\"shareTotals\":false,\"login\":\"me\"}' WHERE id='#a2'",
        jobs: &[
            (Job::GithubAccount, "unlink"),
            (Job::GithubAccount, "unlink"),
        ],
        answer: welcome,
    },
    Situation {
        name: "GitHub is disconnected, and does not confirm it",
        setup: "",
        jobs: &[(Job::GithubAccount, "unlink")],
        answer: |_| Some(Status(500)),
    },
];
