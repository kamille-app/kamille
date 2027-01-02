//! What GitHub is asked about the work of a person, and what is kept of it.
use super::*;

const QUEUED: Job = Job::GithubQueued(r#"{"userId":"me"}"#);
const ASKED: &str =
    "INSERT INTO kamille_api_sync_jobs(account_id,generation,reason,requested_at,available_at)
    VALUES('#a2',gen_random_uuid(),'manual','@now-1m','@now-1m')";
const EXPIRED: &str =
    "UPDATE integration_credentials SET expires_at='@now+4m' WHERE account_id='#a2'";
/// A history that is complete, so that only the last quarters are read again. The last
/// pass was long enough ago to start in the quarter before this one on every day.
const KNOWN: &str = r#"UPDATE integration_sync_state SET cursor=jsonb_build_object('v',1,'accountCreatedAt','@previous+5d','viewerNodeId','node',
     'installations','7:::','nextQuarter',NULL,'backfillStartedAt','@previous+20d','backfillDoneAt','@previous+20d',
     'recent',jsonb_build_object('doneAt','@previous+20d'),'restricted',jsonb_build_object('%previous',2),
     'lists',jsonb_build_object('pullRequests',jsonb_build_object('doneAt','@previous+20d'),'issues',jsonb_build_object('doneAt','@previous+20d'),
       'comments',jsonb_build_object('doneAt','@previous+20d')),
     'privateCommits',jsonb_build_object('backfillDoneAt','@previous+20d','recentDoneAt','@previous+20d')) WHERE account_id='#a2'"#;
/// The same for a history that a job has just read, because the last quarters are read from
/// two weeks before the last time.
const LATELY: &str = "UPDATE integration_sync_state SET cursor=jsonb_set(cursor,'{recent,doneAt}','\"@previous+20d\"') WHERE account_id='#a2'";

fn graph(data: Value) -> Option<Reply> {
    Some(Data(json!({"data":data})))
}
fn page(nodes: Value, next: Option<&str>) -> Value {
    json!({"nodes":nodes,"pageInfo":{"hasNextPage":next.is_some(),"endCursor":next}})
}
fn open() -> Value {
    json!({"id":"open","nameWithOwner":"me/open","isPrivate":false})
}
fn private() -> Value {
    json!({"id":"private","nameWithOwner":"me/private","isPrivate":true})
}
/// The variable of a request that says which page it wants.
fn after<'a>(ask: &'a Ask) -> Option<&'a str> {
    ask.body["variables"]["after"].as_str()
}
fn asks_previous(ask: &Ask) -> bool {
    let from = ask.body["variables"]["from"].as_str().unwrap();
    from[..10] == ask.clock.at("previous")[..10]
}

/// An account that began five days into the quarter before this one.
fn account(ask: &Ask) -> Option<Reply> {
    let at = |text: &str| ask.clock.at(text);
    let what = ask.what();
    match what {
        "KamilleViewer" => graph(
            json!({"viewer":{"id":"node","databaseId":500,"login":"me","createdAt":at("previous+5d")}}),
        ),
        "KamilleContributions" if !asks_previous(ask) => {
            graph(json!({"viewer":{"contributionsCollection":{
            "restrictedContributionsCount":0,"commitContributionsByRepository":[],"pullRequestReviewContributions":page(json!([]), None)}}}))
        }
        "KamilleContributions" => {
            let review = |id: &str, state: &str, day: &str, comments: i64| {
                json!({"occurredAt":at(day),"repository":open(),
                "pullRequestReview":{"id":id,"state":state,"submittedAt":at(day),"comments":{"totalCount":comments}}})
            };
            let (commits, reviews) = match after(ask) {
                None => (
                    json!([
                        {"repository":open(),"contributions":{"nodes":[{"occurredAt":at("previous+6d"),"commitCount":2},
                            {"occurredAt":at("previous+7d08:00"),"commitCount":1},{"occurredAt":at("previous+8d"),"commitCount":0}]}},
                        {"repository":{"id":"","nameWithOwner":"me/nameless"},"contributions":{"nodes":[{"occurredAt":at("previous+6d"),"commitCount":9}]}}]),
                    page(
                        json!([
                            review("review-1", "APPROVED", "previous+9d23:30", 3),
                            review("review-2", "PENDING", "previous+9d", 1)
                        ]),
                        Some("second"),
                    ),
                ),
                Some(_) => (
                    Value::Null,
                    page(
                        json!([review("review-3", "COMMENTED", "previous+10d", 0)]),
                        None,
                    ),
                ),
            };
            graph(
                json!({"viewer":{"contributionsCollection":{"restrictedContributionsCount":4,
                "commitContributionsByRepository":commits,"pullRequestReviewContributions":reviews}}}),
            )
        }
        "KamillePullRequests" => {
            let pull = |id: &str, number: i64, state: &str, extra: Value| {
                let mut pull = json!({"id":id,"number":number,"title":format!("Change {number}"),"state":state,"isDraft":false,
                    "createdAt":at("previous+11d"),"updatedAt":at("previous+12d"),"repository":open()});
                for (name, value) in extra.as_object().unwrap() {
                    pull[name] = value.clone();
                }
                pull
            };
            let nodes = match after(ask) {
                None => json!([
                    pull("pull-1", 1, "OPEN", json!({"isDraft":true})),
                    pull(
                        "pull-2",
                        2,
                        "MERGED",
                        json!({"mergedAt":at("previous+12d"),"closedAt":at("previous+12d")})
                    ),
                    pull(
                        "pull-3",
                        3,
                        "CLOSED",
                        json!({"closedAt":at("previous+13d"),"title":"t".repeat(301)})
                    )
                ]),
                Some(_) => json!([
                    pull("pull-4", 4, "UNKNOWN", json!({})),
                    pull(
                        "pull-5",
                        5,
                        "OPEN",
                        json!({"repository":private(),"updatedAt":at("previous+10d")})
                    )
                ]),
            };
            graph(
                json!({"viewer":{"pullRequests":page(nodes, after(ask).is_none().then_some("more"))}}),
            )
        }
        "KamilleIssues" => graph(
            json!({"viewer":{"issues":page(json!([{"id":"issue-1","createdAt":at("previous+14d"),"repository":open()},
            {"id":"issue-2","createdAt":at("previous+14d"),"repository":null}]), None)}}),
        ),
        "KamilleComments" => graph(
            json!({"viewer":{"issueComments":page(json!([{"id":"comment-1","createdAt":at("previous+15d"),
            "updatedAt":at("previous+16d"),"repository":open()}]), None)}}),
        ),
        "KamilleRepoHistory" => {
            let days = match after(ask) {
                None => vec![
                    "previous+4d23:59",
                    "previous+6d10:00",
                    "previous+6d11:00",
                    "previous+7d02:00",
                ],
                Some(_) => vec!["previous+7d23:00", "previous+20d"],
            };
            let commits: Vec<_> = days
                .into_iter()
                .map(|day| json!({"authoredDate":at(day)}))
                .collect();
            let mut repository = private();
            repository["defaultBranchRef"] = json!({"target":{"history":page(json!(commits), after(ask).is_none().then_some("older"))}});
            graph(json!({"repository":repository}))
        }
        "api.github.com/user/installations" => Some(Data(json!({"installations":[{"id":7}]}))),
        "api.github.com/user/installations/7/repositories" => {
            let repo = |id: &str, private: bool, fork: bool, pushed: &str| {
                json!({"node_id":id,"full_name":format!("me/{id}"),
                "private":private,"fork":fork,"default_branch":"main","pushed_at":at(pushed)})
            };
            let mut empty = repo("empty", true, false, "now-10m");
            empty["default_branch"] = Value::Null;
            Some(Data(
                json!({"repositories":[repo("open", false, false, "now-10m"), repo("copy", true, true, "now-10m"), empty,
                repo("quiet", true, false, "previous-20d"), repo("private", true, false, "now-10m")]}),
            ))
        }
        _ => None,
    }
}
/// The same account, and another answer where it is asked for something.
fn except(ask: &Ask, what: &str, reply: impl FnOnce() -> Reply) -> Option<Reply> {
    if ask.what() == what {
        Some(reply())
    } else {
        account(ask)
    }
}
fn errors(kinds: &[&str]) -> Reply {
    let errors: Vec<_> = kinds
        .iter()
        .map(|kind| json!({"type":kind,"message":"No"}))
        .collect();
    Data(json!({"data":null,"errors":errors}))
}

pub(super) const SITUATIONS: &[Situation] = &[
    Situation {
        name: "a first sync that the person asked for, which ends at its number of requests, and the rest",
        setup: ASKED,
        jobs: &[
            (Job::GithubManual, ""),
            (Job::GithubManual, ""),
            (QUEUED, LATELY),
        ],
        answer: account,
    },
    Situation {
        name: "a sync with a known history, in the zone of the person, and one without news",
        setup: concat!(r#"INSERT INTO user_preferences(user_id,preferences,created_at,updated_at) VALUES('me','{"timezone":"America/New_York"}','@now-1d','@now-1d');"#,
            "INSERT INTO github_repositories(user_id,repo_id,name_with_owner,is_private,created_at,updated_at) VALUES('me','private','me/old-name',true,'@now-20d','@now-2d');
             INSERT INTO github_activity(user_id,kind,external_id,repo_id,day,occurred_at,count,window_key,created_at,updated_at) VALUES
              ('me','commit','private:%previous:private:'||'@previous+6d'::date,'private','@previous+6d','@previous+6d10:00',5,'private:%previous','@now-20d','@now-2d'),
              ('me','commit','private:%previous:private:'||'@previous+30d'::date,'private','@previous+30d','@previous+30d10:00',5,'private:%previous','@now-20d','@now-2d'),
              ('me','commit','%previous:open:'||'@previous+30d'::date,'open','@previous+30d','@previous+30d',1,'%previous','@now-20d','@now-2d'),
              ('me','pr_merged','pull-1','open','@previous+12d','@previous+12d',1,NULL,'@now-20d','@now-2d')"),
        jobs: &[(QUEUED, KNOWN), (QUEUED, KNOWN)],
        answer: account,
    },
    Situation {
        name: "lists that end at what is known",
        setup: "",
        // Ten minutes before the last time are read again.
        jobs: &[(QUEUED, KNOWN), (QUEUED, KNOWN)],
        answer: |ask| match ask.what() {
            "KamillePullRequests" if after(ask).is_none() => graph(json!({"viewer":{"pullRequests":page(json!([{"id":"pull-9","number":9,"title":"Old","state":"OPEN",
                "createdAt":ask.clock.at("previous+6d"),"updatedAt":ask.clock.at(["previous+19d23:49", "previous+19d23:51"][ask.job]),"repository":open()}]), Some("more"))}})),
            _ => account(ask),
        },
    },
    Situation {
        name: "a last sync shortly after a quarter began, so the one before it is read again",
        setup: KNOWN,
        jobs: &[(QUEUED, "UPDATE integration_sync_state SET cursor=cursor||jsonb_build_object('accountCreatedAt','@earlier+20d',
            'recent',jsonb_build_object('doneAt','@previous+10d'),
            'privateCommits',jsonb_build_object('backfillDoneAt','@previous+10d','recentDoneAt','@previous+10d')) WHERE account_id='#a2'")],
        answer: account,
    },
    Situation {
        name: "a private repository that GitHub counts with the public ones too",
        setup: "",
        jobs: &[(QUEUED, KNOWN)],
        answer: |ask| match ask.what() {
            "KamilleContributions" if asks_previous(ask) => graph(json!({"viewer":{"contributionsCollection":{"restrictedContributionsCount":0,
                "commitContributionsByRepository":[{"repository":private(),"contributions":{"nodes":[{"occurredAt":ask.clock.at("previous+6d"),"commitCount":2}]}}],
                "pullRequestReviewContributions":page(json!([]), None)}}})),
            _ => account(ask),
        },
    },
    Situation {
        name: "a history with more pages than one sync may ask for, and the last page",
        setup: ASKED,
        jobs: &[(Job::GithubManual, KNOWN), (QUEUED, LATELY)],
        answer: |ask| except(ask, "KamilleRepoHistory", || {
            let (hour, next) = match after(ask) {
                None => ("10:00", Some("second")),
                Some("second") => ("11:00", Some("third")),
                Some("third") => ("12:00", Some("fourth")),
                _ => ("13:00", None),
            };
            let mut days = vec![format!("previous+6d{hour}")];
            if next.is_none() {
                // A commit says itself when it was made, which may be outside of what was asked.
                days.extend(["previous-2d".into(), "now+1d".into()]);
            }
            let commits: Vec<_> = days.iter().map(|day| json!({"authoredDate":ask.clock.at(day)})).collect();
            let mut repository = private();
            repository["defaultBranchRef"] = json!({"target":{"history":page(json!(commits), next)}});
            Data(json!({"data":{"repository":repository}}))
        }),
    },
    Situation {
        name: "more than twenty pull requests, of which the last twenty keep their titles",
        setup: "INSERT INTO github_repositories(user_id,repo_id,name_with_owner,is_private,created_at,updated_at) VALUES('me','open','me/open',false,'@now-20d','@now-2d');
            INSERT INTO github_pull_requests(id,user_id,pr_id,repo_id,number,title,state,is_draft,opened_at,remote_updated_at,created_at,updated_at)
             SELECT ('00000000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,'me','old-'||n,'open',100+n,'Old '||n,'open',false,'@previous','@previous','@now-20d','@now-2d'
             FROM generate_series(1,21) n",
        jobs: &[(QUEUED, KNOWN)],
        answer: account,
    },
    Situation {
        name: "another installation, so everything is read again",
        setup: "",
        jobs: &[(QUEUED, "UPDATE integration_sync_state SET cursor=jsonb_build_object('v',1,'accountCreatedAt','@previous+5d','viewerNodeId','node',
            'installations','6:::','nextQuarter',NULL,'lists','{}'::jsonb,'recent','{}'::jsonb,'restricted','{}'::jsonb,'privateCommits','{}'::jsonb) WHERE account_id='#a2'")],
        answer: account,
    },
    Situation {
        name: "a restart that was asked for and was not done yet",
        setup: "",
        jobs: &[
            (Job::GithubManual, "INSERT INTO kamille_api_sync_jobs(account_id,generation,reason) VALUES('#a2',gen_random_uuid(),'manual');
             UPDATE integration_sync_state SET cursor=jsonb_build_object('v',1,'accountCreatedAt','@previous+5d','viewerNodeId','node','installations','7:::',
              'restartRequestedAt','@now-3m','nextQuarter',NULL,'lists','{}'::jsonb,'recent','{}'::jsonb,'privateCommits','{}'::jsonb) WHERE account_id='#a2'"),
        ],
        answer: account,
    },
    Situation {
        name: "GitHub fails once, and again, and then works, for a person whose address is confirmed",
        setup: "UPDATE public.\"user\" SET email_verified=true WHERE id='me'",
        jobs: &[(QUEUED, ""), (QUEUED, ""), (Job::GithubManual, ASKED), (QUEUED, "")],
        answer: |ask| if ask.job < 3 { Some(Status(500)) } else { account(ask) },
    },
    Situation {
        name: "a failure that the person wants no notice of",
        setup: r#"INSERT INTO user_preferences(user_id,preferences,created_at,updated_at)
            VALUES('me','{"notifications":{"inApp":{"syncFailures":false}}}','@now-1d','@now-1d')"#,
        jobs: &[(QUEUED, "")],
        answer: |ask| except(ask, "KamilleIssues", || Broken),
    },
    Situation {
        name: "too many requests, in each way that GitHub says it",
        setup: "",
        jobs: &[(QUEUED, ""), (QUEUED, ""), (QUEUED, ""), (QUEUED, ""), (QUEUED, ""), (QUEUED, "")],
        answer: |ask| {
            let reset = |text: &str| {
                let at: DateTime<Utc> = ask.clock.at(text).parse().unwrap();
                at.timestamp().to_string()
            };
            Some(match ask.job {
                0 => Wait(429, vec![("retry-after", "300".into())]),
                1 => Wait(403, vec![("x-ratelimit-remaining", "0".into()), ("x-ratelimit-reset", reset("now+10m"))]),
                2 => Wait(403, vec![("x-ratelimit-remaining", "0".into()), ("x-ratelimit-reset", reset("now+600m"))]),
                3 => Refused(403, json!({"message":"You have exceeded a secondary Rate Limit"})),
                4 => errors(&["RATE_LIMITED"]),
                _ => Wait(429, vec![("retry-after", "86400".into())]),
            })
        },
    },
    Situation {
        name: "few requests left, so the next one waits",
        setup: "",
        jobs: &[(QUEUED, "")],
        answer: |ask| match ask.what() {
            "KamilleViewer" => graph(json!({"viewer":{"id":"node","createdAt":ask.clock.at("previous+5d")},
                "rateLimit":{"remaining":249,"resetAt":ask.clock.at("now+10m")}})),
            _ => account(ask),
        },
    },
    Situation {
        name: "no permission for a repository, and then for the reviews",
        setup: "",
        jobs: &[(QUEUED, KNOWN), (QUEUED, KNOWN), (QUEUED, KNOWN)],
        answer: |ask| match ask.job {
            0 => except(ask, "KamilleRepoHistory", || errors(&["FORBIDDEN", "NOT_FOUND"])),
            1 => except(ask, "KamilleRepoHistory", || errors(&["FORBIDDEN", "OTHER"])),
            _ => except(ask, "KamilleContributions", || Status(404)),
        },
    },
    Situation {
        name: "a repository that is no longer private, and a page that leads to itself",
        setup: "",
        jobs: &[(QUEUED, KNOWN), (QUEUED, KNOWN)],
        answer: |ask| {
            let history = |private: bool, next: Option<&str>| json!({"data":{"repository":{"id":"private","nameWithOwner":"me/private","isPrivate":private,
                "defaultBranchRef":{"target":{"history":page(json!([{"authoredDate":ask.clock.at("previous+21d")}]), next)}}}}});
            except(ask, "KamilleRepoHistory", || Data(if ask.job == 0 { history(false, None) } else { history(true, Some("same")) }))
        },
    },
    Situation {
        name: "an answer that comes too late, and one that sends the job somewhere else",
        setup: "",
        jobs: &[(QUEUED, ""), (QUEUED, "")],
        answer: |ask| Some(if ask.job == 0 { Slow } else { Moved("/api.github.com/elsewhere") }),
    },
    Situation {
        name: "access that ends soon, and access that GitHub no longer takes",
        setup: EXPIRED,
        jobs: &[(QUEUED, ""), (QUEUED, KNOWN)],
        answer: |ask| match (ask.what(), ask.job) {
            ("token", 0) => Some(Data(json!({"access_token":"second-access","refresh_token":"second-refresh","expires_in":"28800","refresh_token_expires_in":15811200}))),
            ("token", _) => Some(Data(json!({"access_token":"third-access","token_type":"Bearer"}))),
            ("KamilleIssues", 1) if ask.before == 0 => Some(Status(401)),
            _ => account(ask),
        },
    },
    Situation {
        name: "access that is renewed twice in one sync",
        setup: EXPIRED,
        jobs: &[(QUEUED, "")],
        answer: |ask| match ask.what() {
            "token" if ask.before == 0 => Some(Data(json!({"access_token":"second-access","refresh_token":"second-refresh","expires_in":28800}))),
            "token" => Some(Data(json!({"access_token":"third-access","refresh_token":"third-refresh","expires_in":28800}))),
            "KamilleIssues" if ask.before == 0 => Some(Status(401)),
            _ => account(ask),
        },
    },
    Situation {
        name: "a refresh that fails, and one that is refused for good",
        setup: EXPIRED,
        jobs: &[(QUEUED, ""), (QUEUED, ""), (QUEUED, ""), (QUEUED, "")],
        answer: |ask| match (ask.what(), ask.job) {
            ("token", 0) => Some(Status(500)),
            ("token", 1) => Some(Data(json!({"error":"incorrect_client_credentials"}))),
            ("token", _) => Some(Data(json!({"error":"bad_refresh_token"}))),
            _ => account(ask),
        },
    },
    Situation {
        name: "new access that GitHub does not take either",
        setup: "",
        jobs: &[(QUEUED, "")],
        answer: |ask| match ask.what() {
            "token" => Some(Data(json!({"access_token":"second-access","refresh_token":"second-refresh"}))),
            _ => Some(Status(401)),
        },
    },
    Situation {
        name: "a busy database, which ends the sync",
        setup: "",
        jobs: &[(QUEUED, ""), (QUEUED, "")],
        answer: |ask| match account(ask) {
            // Each step waits two seconds: the page is not saved, and then the end is.
            Some(reply) if ask.what() == "KamilleIssues" && ask.job == 0 => Some(Beside("#a2", Until::Failed(1), "", Box::new(reply))),
            reply => reply,
        },
    },
    Situation {
        name: "a database that is still busy when the sync records its end",
        setup: "",
        jobs: &[(QUEUED, ""), (QUEUED, "")],
        answer: |ask| match account(ask) {
            Some(reply) if ask.what() == "KamilleIssues" && ask.job == 0 => Some(Beside("#a2", Until::Failed(2), "", Box::new(reply))),
            reply => reply,
        },
    },
    Situation {
        // The end is there, and the sync never hears that. It still asks for the next one.
        name: "too many requests, and an end that is recorded without an answer",
        setup: "",
        jobs: &[(QUEUED, ""), (QUEUED, "")],
        answer: |ask| if ask.job == 0 {
            let recorded = "UPDATE integration_sync_runs SET status='ok',finished_at=now(),updated_at=now() WHERE account_id='#a2' AND status='running'";
            Some(Beside("#a2", Until::Failed(1), recorded, Box::new(Wait(429, vec![("retry-after", "300".into())]))))
        } else {
            account(ask)
        },
    },
    Situation {
        name: "an account that is disconnected in the middle of a sync",
        setup: "",
        jobs: &[(QUEUED, ""), (QUEUED, "")],
        answer: |ask| match account(ask) {
            Some(Data(data)) if ask.what() == "KamilleContributions" => Some(Meanwhile(
                "UPDATE integration_accounts SET status='revoked' WHERE id='#a2'".into(),
                data,
            )),
            reply => reply,
        },
    },
    Situation {
        // Nothing is saved between this answer and the end.
        name: "a sync by hand that finds only at its end that the account is connected anew",
        setup: ASKED,
        jobs: &[(Job::GithubManual, "")],
        answer: |ask| if ask.what() == "KamilleIssues" {
            let anew = "UPDATE integration_credentials SET id=gen_random_uuid() WHERE account_id='#a2'";
            Some(Beside("#a2", Until::Seconds(0), anew, Box::new(Wait(429, vec![("retry-after", "300".into())]))))
        } else {
            account(ask)
        },
    },
    Situation {
        name: "an account that is connected anew in the middle of a sync",
        setup: "",
        jobs: &[(QUEUED, "")],
        answer: |ask| match account(ask) {
            Some(Data(data)) if ask.what() == "KamilleIssues" => Some(Meanwhile(
                "UPDATE integration_credentials SET id=gen_random_uuid() WHERE account_id='#a2'".into(),
                data,
            )),
            reply => reply,
        },
    },
    Situation {
        name: "the hourly round: an account to sync twice, one that is busy and one to clean up",
        setup: "UPDATE integration_accounts SET status='connected' WHERE id='#a102'",
        jobs: &[
            (Job::GithubPoll, ""),
            (Job::GithubPoll, "INSERT INTO integration_sync_runs(account_id,started_at,status,trigger,created_at,updated_at)
                VALUES('#a2','@now-5m','running','manual','@now-5m','@now-5m')"),
            (Job::GithubPoll, "UPDATE integration_sync_runs SET started_at='@now-20m'; UPDATE integration_accounts SET status='revoked',updated_at='@now-6m' WHERE id='#a102'"),
            (Job::GithubPoll, "UPDATE integration_accounts SET status='revoked',updated_at='@now-4m' WHERE id='#a2'"),
            (Job::GithubPoll, "UPDATE integration_accounts SET updated_at='@now-6m' WHERE id='#a2'"),
        ],
        answer: |ask| Some(Status(if ask.job == 2 { 204 } else { 500 })),
    },
    Situation {
        name: "accounts that no job may use, and a sync that already runs",
        setup: "UPDATE integration_accounts SET status='error' WHERE id='#a2'",
        jobs: &[
            (QUEUED, ""),
            (Job::GithubManual, ASKED),
            (QUEUED, "UPDATE integration_accounts SET status='connected' WHERE id='#a2';
                INSERT INTO integration_sync_runs(account_id,started_at,status,trigger,created_at,updated_at) VALUES('#a2','@now-5m','running','manual','@now-5m','@now-5m')"),
            (Job::GithubManual, ""),
            (Job::GithubManual, "DELETE FROM integration_sync_runs WHERE account_id='#a2'; UPDATE kamille_api_sync_jobs SET requested_at='@now-16m'"),
            (Job::GithubQueued("{}"), ""),
        ],
        answer: |_| None,
    },
    Situation {
        name: "the first sync of a new connection goes to the queue",
        setup: "INSERT INTO kamille_api_sync_jobs(account_id,generation,reason,requested_at,available_at) VALUES('#a2',gen_random_uuid(),'setup','@now-1m','@now-1m')",
        jobs: &[(Job::Dispatch, "")],
        answer: |_| None,
    },
    Situation {
        name: "the queue takes no job after a sync or in the hourly round, and then Redis is full",
        setup: "UPDATE integration_accounts SET status='connected' WHERE id='#a102'",
        jobs: &[
            (Job::Queue("takes no job"), ""),
            (QUEUED, ""),
            (Job::GithubManual, ASKED),
            (Job::GithubPoll, ""),
            (Job::GithubPoll, "INSERT INTO integration_sync_runs(account_id,started_at,status,trigger,created_at,updated_at)
                VALUES('#a2','@now-5m','running','manual','@now-5m','@now-5m')"),
            (Job::Queue("takes no job for me"), "UPDATE integration_sync_runs SET started_at='@now-20m' WHERE status='running'"),
            (Job::GithubPoll, ""),
            (Job::Queue("takes no job for other"), ""),
            (Job::GithubPoll, ""),
            (Job::Queue("is full"), ""),
            (Job::GithubPoll, "UPDATE integration_accounts SET status='revoked',updated_at='@now-6m' WHERE id='#a102'"),
            (Job::Queue("works"), ""),
            (Job::GithubPoll, ""),
        ],
        answer: |ask| Some(if ask.place.ends_with("/grant") {
            Status(204)
        } else {
            Wait(429, vec![("retry-after", "300".into())])
        }),
    },
];
