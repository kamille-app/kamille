//! WHOOP: the poll, a sync by hand, and connecting.
use super::*;
use Job::{WhoopDrain as Drain, WhoopLink as Link, WhoopPoll as Poll};

const TABLES: &[&str] = &[
    "integration_accounts",
    "integration_credentials",
    "integration_sync_state",
    "integration_sync_runs",
    "kamille_api_sync_jobs",
    "whoop_cycles",
    "fitness_progress_entries",
    "fitness_progress_measurements",
    "notifications",
    "app_problems",
];
pub(super) const GROUP: Group = Group {
    name: "whoop",
    stored: include_str!("whoop.txt"),
    service: Some("whoop"),
    tables: TABLES,
    scenarios: SCENARIOS,
};
pub(super) const NOT_SET_UP: Group = Group {
    name: "whoop-not-set-up",
    stored: include_str!("whoop-not-set-up.txt"),
    service: Some("whoop"),
    tables: TABLES,
    scenarios: &[
        // The first sync by hand in each group is the start of the process.
        Scenario {
            name: "somebody who left, when the program starts without credentials",
            setup: LEFT,
            jobs: &[(Drain, "")],
            answer: |_| None,
        },
        Scenario {
            name: "no credentials of the service",
            setup: "",
            jobs: &[
                (Poll, ""),
                (Drain, ASKED),
                (Drain, ""),
                (Link, "code"),
                (Link, "unlink"),
            ],
            answer: |_| None,
        },
        Scenario {
            name: "somebody who left while there were credentials",
            setup: LEFT,
            jobs: &[(Poll, "")],
            answer: |_| None,
        },
    ],
};

fn page(records: Vec<Value>) -> Option<Reply> {
    Some(Data(json!({"records":records})))
}
fn token(access: &str, refresh: &str) -> Option<Reply> {
    Some(Data(
        json!({"access_token":access,"refresh_token":refresh,"expires_in":3600}),
    ))
}

/// A plain night and day.
fn cycle(ask: &Ask, id: u8, day: i64) -> Value {
    json!({"id":id,"start":ask.at(day, "03:10"),"end":ask.at(day + 1, "04:20"),"timezone_offset":"-05:00",
        "score_state":"SCORED","score":{"strain":11.25,"kilojoule":8000.5,"average_heart_rate":61.5,"max_heart_rate":150}})
}
/// The collections of an account with one day and nothing else.
fn small(ask: &Ask) -> Option<Reply> {
    match ask.path {
        "cycle" => page(vec![cycle(ask, 1, -3)]),
        "activity/sleep" | "recovery" | "activity/workout" => page(vec![]),
        "user/measurement/body" => Some(Status(404)),
        "user/profile/basic" => Some(Data(json!({"user_id":77,"email":"never@example.test"}))),
        "user/access" => Some(Status(204)),
        "token" => token("renewed", "rotated"),
        _ => None,
    }
}

/// Three pages of days, kinds of sleep, records that are wrong, and later the scores of
/// a day that had none.
fn everything(ask: &Ask) -> Option<Reply> {
    let late = ask.job == 2;
    match ask.path {
        "cycle" if late => page(vec![]),
        "cycle" => {
            let token = |name: &str, next: &str, records: Value| {
                let mut page = json!({"records":records});
                page[name] = json!(next);
                Some(Data(page))
            };
            match ask.query("nextToken") {
                "" => token(
                    "next_token",
                    "two",
                    json!([cycle(ask, 1, -3), {"id":9}, null]),
                ),
                "two" => {
                    let mut text = cycle(ask, 2, -2);
                    text["id"] = json!("two");
                    text["timezone_offset"] = json!("somewhere");
                    text["step_count"] = json!(4321.5);
                    token("nextToken", "three", json!([text]))
                }
                _ => {
                    let mut running = cycle(ask, 3, -1);
                    running["end"] = Value::Null;
                    running["score_state"] = json!("PENDING_SCORE");
                    running["score"] = Value::Null;
                    page(vec![running])
                }
            }
        }
        "activity/sleep" => {
            let sleep = |id: &str, cycle: u8, from: String, to: String, nap: bool| {
                json!({"id":id,"cycle_id":cycle,"start":from,"end":to,"nap":nap,"score_state":"SCORED",
                "score":{"sleep_performance_percentage":81.25,"sleep_consistency_percentage":72.5,"sleep_efficiency_percentage":93.75,
                    "respiratory_rate":15.5,"sleep_needed":{"baseline_milli":27000000},
                    "stage_summary":{"total_in_bed_time_milli":28800000,"total_awake_time_milli":1800000,"total_light_sleep_time_milli":14400000,
                        "total_slow_wave_sleep_time_milli":5400000,"total_rem_sleep_time_milli":7200000,"total_no_data_time_milli":0,
                        "disturbance_count":5,"sleep_cycle_count":4}}})
            };
            let (at, day) = (|day, time| ask.at(day, time), -3);
            if late {
                return page(vec![
                    sleep("late", 3, at(-1, "03:20"), at(-1, "11:00"), false),
                    sleep("late nap", 3, at(-1, "18:00"), at(-1, "18:30"), true),
                    sleep("of another", 250, at(-1, "18:00"), at(-1, "18:30"), false),
                ]);
            }
            let mut wrong = sleep("wrong", 1, "soon".into(), at(day, "12:00"), false);
            wrong["score"] = Value::Null;
            page(vec![
                sleep("first", 1, at(day, "03:20"), at(day, "06:00"), false),
                sleep("main", 1, at(day, "06:10"), at(day, "12:00"), false),
                sleep("nap", 1, at(day, "20:00"), at(day, "20:30"), true),
                json!({"id":"lost","start":at(day, "03:20"),"score_state":"SCORED"}),
                wrong,
            ])
        }
        "recovery" => {
            let score = |cycle: u8, sleep: &str, score: f64| {
                json!({"cycle_id":cycle,"sleep_id":sleep,"score_state":"SCORED","score":{"recovery_score":score,
                "resting_heart_rate":52.5,"hrv_rmssd_milli":61.125,"spo2_percentage":96.5,"skin_temp_celsius":33.25,"user_calibrating":false}})
            };
            if late {
                return page(vec![score(3, "late", 44.)]);
            }
            page(vec![
                score(1, "first", 11.),
                score(1, "main", 78.4),
                json!({"cycle_id":1,"score_state":"SCORED"}),
            ])
        }
        "activity/workout" => {
            let workout = |id: &str, at: String, strain: f64| {
                json!({"id":id,"start":at,"end":at,"score_state":"SCORED","sport_name":"rowing",
                "score":{"strain":strain,"average_heart_rate":130.5,"max_heart_rate":170,"kilojoule":1000.25,"distance_meter":5000.5}})
            };
            let mut plain = workout("plain", ask.at(-3, "22:00"), 1.);
            plain.as_object_mut().unwrap().remove("sport_name");
            page(vec![
                workout("row", ask.at(-3, "14:00"), if late { 9.5 } else { 8.5 }),
                plain,
                // The first is over when this one begins.
                workout("next", ask.at(-2, "04:20"), 2.),
                workout("running", ask.at(-1, "15:00"), 3.),
                workout("before", ask.at(-9, "15:00"), 4.),
                json!({"id":"lost"}),
            ])
        }
        "user/measurement/body" => Some(Data(
            json!({"height_meter":1.805,"weight_kilogram":80.25,"max_heart_rate":190}),
        )),
        _ => small(ask),
    }
}
fn weighed(ask: &Ask) -> Option<Reply> {
    match ask.path {
        "user/measurement/body" => Some(Data(
            json!({"height_meter":0,"weight_kilogram":80.25,"max_heart_rate":100000}),
        )),
        _ => small(ask),
    }
}

const WEIGHT: &str = "WITH e AS (INSERT INTO fitness_progress_entries(user_id,recorded_at,origin,created_at,updated_at)
      VALUES('me',current_date-5,'kamille',current_date-5,current_date-5) RETURNING id)
    INSERT INTO fitness_progress_measurements(entry_id,name,kind,value,unit,created_at) SELECT id,'Weight','weight',79,'kg',current_date-5 FROM e";
/// A person who disconnected. The rest of it is erased by the poll.
const LEFT: &str = "UPDATE integration_accounts SET status='revoked',
    settings='{\"whoopErasurePending\":\"mark\"}',updated_at=current_date-1";
const LONG_AGO: &str = "UPDATE integration_accounts SET updated_at=updated_at-interval '1 day'";
const LEFT_AND_KEPT: &str = "UPDATE integration_accounts SET status='revoked',
    settings='{\"whoopErasurePending\":\"mark\"}',updated_at=current_date-1;
    CREATE FUNCTION kept() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RAISE EXCEPTION ''kept''; END';
    CREATE TRIGGER kept BEFORE DELETE ON integration_credentials FOR EACH ROW WHEN (OLD.kind='oauth') EXECUTE FUNCTION kept()";
const FREE: &str =
    "DROP FUNCTION kept() CASCADE; UPDATE integration_accounts SET updated_at=current_date-1";
const DAYS: &str = "INSERT INTO whoop_cycles(user_id,external_id,start_time,timezone_offset,local_date,strain_state,created_at,updated_at)
      VALUES('me','1',current_date-3+time '03:10','-05:00',current_date-3,'SCORED',current_date-3,current_date-3);
    INSERT INTO fitness_progress_entries(user_id,recorded_at,origin,provider_slug,external_id,created_at,updated_at)
      VALUES('me',current_date-3,'whoop','whoop','one',current_date-3,current_date-3)";
const EXPIRED_DAYS: &str = "INSERT INTO whoop_cycles(user_id,external_id,start_time,timezone_offset,local_date,strain_state,created_at,updated_at)
      VALUES('me','1',current_date-3+time '03:10','-05:00',current_date-3,'SCORED',current_date-3,current_date-3);
    UPDATE integration_credentials SET expires_at=current_date-1";
/// Another run of the same account, which began a minute ago or a day ago.
const RUNNING: &str = "INSERT INTO integration_sync_runs(account_id,status,trigger,started_at,created_at,updated_at)
    SELECT id,'running','scheduled',(now() AT TIME ZONE 'UTC')-interval '1 minute',current_date,current_date FROM integration_accounts;
    INSERT INTO kamille_api_sync_jobs(account_id,generation,reason) SELECT id,gen_random_uuid(),'manual' FROM integration_accounts";
const STUCK: &str = "UPDATE integration_sync_runs SET started_at=current_date-1";
/// The last sync was long ago, and the one before it had read everything.
const GAP: &str = "UPDATE integration_sync_state SET last_incremental_sync_at=current_date-120,
    cursor=jsonb_build_object('backfillComplete',true,'newestAt',to_char(current_date-120,'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'),
        'backfillUntil',to_char(current_date-300,'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'))";
/// The person disconnects while a job runs.
const DISCONNECTED: &str = "UPDATE integration_accounts SET status='revoked',settings='{\"whoopErasurePending\":\"mark\"}'";

const SCENARIOS: &[Scenario] = &[
    // Before any other sync by hand, because this is the start of the process.
    Scenario {
        name: "somebody who left, when the program starts",
        setup: LEFT,
        jobs: &[(Drain, "")],
        answer: small,
    },
    Scenario {
        name: "everything, nothing new, and then late scores by hand",
        setup: "INSERT INTO user_preferences(user_id,preferences,created_at,updated_at) VALUES('me','{\"timezone\":\"@zone\"}',now(),now())",
        jobs: &[(Poll, ""), (Poll, ""), (Drain, ASKED), (Drain, "")],
        answer: everything,
    },
    Scenario {
        name: "a weight beside one that the person wrote down",
        setup: WEIGHT,
        jobs: &[(Poll, "")],
        answer: weighed,
    },
    Scenario {
        name: "a weight that the person writes down during the sync",
        setup: "",
        jobs: &[(Poll, "")],
        answer: |ask| match ask.path {
            "user/measurement/body" => Some(Meanwhile(WEIGHT, json!({"weight_kilogram":80.25}))),
            _ => small(ask),
        },
    },
    Scenario {
        name: "a gap of months, which takes two syncs",
        setup: GAP,
        jobs: &[(Poll, ""), (Poll, ""), (Poll, "")],
        answer: small,
    },
    Scenario {
        name: "two accounts, of which the first fails twice and then works",
        setup: TWIN,
        jobs: &[(Poll, ""), (Poll, SEEN), (Poll, "")],
        answer: |ask| match ask.path {
            "recovery" if ask.before == 0 && ask.job < 2 => Some(Status(500)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "too many requests on the second page, so the second account waits",
        setup: TWIN,
        jobs: &[(Poll, ""), (Poll, "")],
        answer: |ask| match ask.path {
            "cycle" if ask.job == 0 && ask.query("nextToken") == "two" => {
                Some(Wait(429, "60", json!({})))
            }
            "cycle" if ask.job == 0 => {
                Some(Data(json!({"records":[cycle(ask, 1, -3)],"next_token":"two"})))
            }
            _ => small(ask),
        },
    },
    Scenario {
        name: "access that ended before the sync and again during it",
        setup: EXPIRED,
        jobs: &[(Poll, "")],
        answer: |ask| match ask.path {
            "token" if ask.before == 0 => token("second", "new"),
            "token" => Some(Data(json!({"access_token":"third","refresh_token":"newer","expires_in":7200,"token_type":"Bearer","scope":"offline"}))),
            "activity/sleep" if ask.token == "Bearer second" => Some(Status(401)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "access that stays refused",
        setup: "",
        jobs: &[(Poll, "")],
        answer: |ask| match ask.path {
            "cycle" => Some(Status(401)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "access that cannot be renewed: too many requests, an error, and then no more",
        setup: EXPIRED,
        jobs: &[(Poll, ""), (Poll, ""), (Poll, ""), (Poll, "")],
        answer: |ask| match (ask.path, ask.job) {
            ("token", 0) => Some(Status(429)),
            ("token", 1) => Some(Status(502)),
            ("token", _) => Some(Refused(400, json!({"error":"invalid_grant"}))),
            _ => small(ask),
        },
    },
    Scenario {
        name: "new access without a token to renew it",
        setup: EXPIRED,
        jobs: &[(Poll, "")],
        answer: |ask| match ask.path {
            "token" => Some(Data(json!({"access_token":"second","expires_in":3600}))),
            _ => small(ask),
        },
    },
    Scenario {
        name: "an account without any access",
        setup: "DELETE FROM integration_credentials",
        jobs: &[(Poll, "")],
        answer: |_| None,
    },
    Scenario {
        name: "answers that are wrong: no JSON, no list, too many, no end, and somewhere else",
        setup: "",
        jobs: &[(Poll, ""), (Poll, ""), (Poll, ""), (Poll, ""), (Poll, "")],
        answer: |ask| match (ask.path, ask.job) {
            ("cycle", 0) => Some(Broken),
            ("cycle", 1) => Some(Data(json!({"records":{}}))),
            ("cycle", 2) => page((0..26).map(|id| cycle(ask, id, -3)).collect()),
            ("cycle", 3) => Some(Data(json!({"records":[],"next_token":"again"}))),
            ("cycle", _) => Some(Moved("/api.prod.whoop.com/developer/v2/recovery")),
            _ => small(ask),
        },
    },
    Scenario {
        name: "a body that fails after everything else",
        setup: "",
        jobs: &[(Drain, ASKED)],
        answer: |ask| match ask.path {
            "user/measurement/body" => Some(Status(500)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "no answer in time",
        setup: "",
        jobs: &[(Poll, "")],
        answer: |ask| match ask.path {
            "cycle" => Some(Slow),
            _ => small(ask),
        },
    },
    Scenario {
        name: "a person who connects again during the sync",
        setup: "",
        jobs: &[(Poll, ""), (Poll, "")],
        answer: |ask| match ask.path {
            "recovery" if ask.job == 0 => Some(Meanwhile(CONNECTED, json!({"records":[]}))),
            _ => small(ask),
        },
    },
    Scenario {
        name: "a person who disconnects during the sync",
        setup: "",
        jobs: &[(Poll, "")],
        answer: |ask| match ask.path {
            "recovery" => Some(Meanwhile(DISCONNECTED, json!({"records":[]}))),
            _ => small(ask),
        },
    },
    Scenario {
        name: "another run of the same account, until it is stuck",
        setup: RUNNING,
        jobs: &[(Poll, ""), (Drain, ""), (Poll, STUCK)],
        answer: small,
    },
    Scenario {
        name: "somebody who left",
        setup: LEFT,
        jobs: &[(Poll, ""), (Poll, "")],
        answer: small,
    },
    Scenario {
        name: "somebody who left, with a service that does not work",
        setup: LEFT,
        jobs: &[(Poll, "")],
        answer: |ask| match ask.path {
            "user/access" => Some(Status(503)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "somebody who left, and whose access cannot be renewed",
        setup: "UPDATE integration_accounts SET status='revoked',settings='{\"whoopErasurePending\":\"mark\"}',updated_at=current_date-1;
            UPDATE integration_credentials SET expires_at=current_date-1",
        jobs: &[(Poll, "")],
        answer: |ask| match ask.path {
            "token" => Some(Status(400)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "somebody who left, and whom the database keeps for five polls",
        setup: LEFT_AND_KEPT,
        jobs: &[
            (Poll, ""),
            (Poll, ""),
            (Poll, LONG_AGO),
            (Poll, LONG_AGO),
            (Poll, "UPDATE integration_accounts SET updated_at=updated_at-interval '1 hour'"),
            (Poll, FREE),
        ],
        answer: small,
    },
    Scenario {
        name: "connecting, again with the same account, and a first sync",
        setup: "DELETE FROM integration_accounts",
        jobs: &[(Link, ""), (Link, "code"), (Link, "code"), (Poll, "")],
        answer: |ask| match ask.path {
            "token" => token("linked", "kept"),
            _ => small(ask),
        },
    },
    Scenario {
        name: "connecting another account, which ends the access to the old one",
        setup: DAYS,
        jobs: &[(Link, "code")],
        answer: |ask| match ask.path {
            "token" => token("linked", "kept"),
            _ => small(ask),
        },
    },
    Scenario {
        name: "connecting another account, when the old access has to be renewed for that",
        setup: EXPIRED_DAYS,
        jobs: &[(Link, "code")],
        answer: |ask| match ask.path {
            "token" if ask.before == 0 => token("linked", "kept"),
            "user/access" => Some(Status(500)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "disconnecting twice, and connecting again",
        setup: DAYS,
        jobs: &[(Link, "unlink"), (Link, "unlink"), (Link, "code")],
        answer: small,
    },
    Scenario {
        name: "disconnecting, with a service that does not work at first",
        setup: DAYS,
        jobs: &[
            (Link, "unlink"),
            (Poll, "UPDATE integration_accounts SET updated_at=updated_at-interval '30 minutes'"),
        ],
        answer: |ask| match ask.path {
            "user/access" if ask.job == 0 => Some(Status(503)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "disconnecting what is not connected",
        setup: "DELETE FROM integration_accounts",
        jobs: &[(Link, "unlink")],
        answer: |_| None,
    },
    Scenario {
        name: "connections that fail",
        setup: "",
        jobs: &[
            (Link, "code"),
            (Link, "code"),
            (Link, "code"),
            (Link, "code"),
            (Link, "code"),
            (Link, "someone else"),
            (Link, "x\u{1}"),
        ],
        answer: |ask| match (ask.path, ask.job) {
            ("token", 0) => Some(Status(400)),
            ("token", 1) => Some(Data(json!({"access_token":"linked","expires_in":3600}))),
            ("token", 2) => Some(Data(json!({"access_token":"linked","refresh_token":"kept","expires_in":0}))),
            ("token", _) => token("linked", "kept"),
            ("user/profile/basic", 3) => Some(Status(403)),
            ("user/profile/basic", 4) => Some(Data(json!({"user_id":""}))),
            _ => None,
        },
    },
];
