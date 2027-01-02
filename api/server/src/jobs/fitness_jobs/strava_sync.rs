//! Which workouts a sync takes over from Strava, and how many requests it sends for them.
use super::{
    Ask, Broken, Data, Meanwhile, Moved, Refused, Reply, Situation, Slow, Status, StravaPoll,
    StravaRequest, Used,
};
use serde_json::{Value, json};

const ASKED: &str = "INSERT INTO kamille_api_sync_jobs(account_id,generation,reason) VALUES('#a2',gen_random_uuid(),'manual')";
/// All old workouts are there, so a sync only looks for new ones.
const SYNCED: &str = r##"UPDATE integration_sync_state SET last_status='ok',cursor='{"through":"@-2h","older":null,"lateAt":"@-2h","details":{}}' WHERE account_id='#a2'"##;
/// The same, and yesterday's run has no details yet.
const WAITING: &str = r##"UPDATE integration_sync_state SET last_status='ok',cursor='{"through":"@-2h","older":null,"lateAt":"@-2h","details":{}}' WHERE account_id='#a2';
    INSERT INTO activities(id,user_id,provider_slug,external_id,source,sport,title,start_time,end_time,created_at,updated_at)
     VALUES('#b1','me','strava','19','integration','run','Run','@-1d','@-23h','@-1d','@-1d')"##;
const SEEN: &str = "UPDATE notifications SET created_at='@-3h',read_at='@-2h'";
const EXPIRED: &str = "UPDATE integration_credentials SET expires_at='@+4m' WHERE account_id='#a2'";
const LOST: &str =
    r#"{"errors":[{"resource":"RefreshToken","field":"refresh_token","code":"invalid"}]}"#;

pub(super) const SITUATIONS: &[Situation] = &[
    Situation {
        name: "everything, then what is new, then also what came late",
        setup: "",
        jobs: &[
            (StravaPoll, ""),
            (StravaPoll, ""),
            (
                StravaPoll,
                r#"UPDATE integration_sync_state SET cursor=cursor||'{"lateAt":"@-25h"}' WHERE account_id='#a2'"#,
            ),
            (StravaRequest, ASKED),
            (StravaRequest, ""),
            // After two months without a sync it begins anew.
            (
                StravaPoll,
                r#"UPDATE integration_sync_state SET cursor=cursor||'{"through":"@-61d"}' WHERE account_id='#a2'"#,
            ),
        ],
        answer: everything,
    },
    Situation {
        name: "workouts that are there already, in some way",
        setup: r##"UPDATE integration_sync_state SET cursor='{"through":"@-2h","older":null,"lateAt":"@-2h","details":{}}' WHERE account_id='#a2';
            INSERT INTO activities(id,user_id,provider_slug,external_id,source,sport,title,visibility,status,deleted_at,hidden_by_admin_at,start_time,end_time,provider_data,created_at,updated_at) VALUES
             ('#b1','me',NULL,NULL,'manual','strength','At Hevy, too','followers','active',NULL,NULL,'@-5d','@-119h','{}','@-9d','@-9d'),
             ('#b2','me','strava','12','integration','run','Deleted','followers','deleted','@-1d',NULL,'@-4d','@-95h','{}','@-9d','@-9d'),
             ('#b3','me','strava','13','integration','run','Hidden','private','active',NULL,'@-1d','@-4d','@-95h','{"visibility":"everyone"}','@-9d','@-9d'),
             ('#b4','me','strava','14','integration','run','Public','public','active',NULL,NULL,'@-4d','@-95h','{}','@-9d','@-9d'),
             ('#b5','other','strava','15','integration','run','Of another person','public','active',NULL,NULL,'@-4d','@-95h','{}','@-9d','@-9d');
            INSERT INTO strava_activities(id,user_id,activity_id,provider_activity_id,visibility,sport_type,created_at,updated_at)
             SELECT overlay(id::text PLACING '6' FROM 1 FOR 1)::uuid,user_id,id,external_id,'everyone','Run','@-9d','@-9d' FROM activities WHERE provider_slug='strava';
            INSERT INTO hevy_workout_exports(activity_id,user_id,status,hevy_workout_id,created_at,updated_at) VALUES('#b1','me','sent','sent','@-9d','@-9d')"##,
        jobs: &[(StravaPoll, "")],
        answer: |ask| {
            let mut private = run(ask, 14, "-4d");
            private["private"] = json!(true);
            match ask.what {
                "GET athlete/activities" => Some(Data(json!([
                    run(ask, 11, "-5d"),
                    run(ask, 12, "-4d"),
                    run(ask, 13, "-4d"),
                    private,
                    run(ask, 15, "-4d")
                ]))),
                _ => details(ask),
            }
        },
    },
    Situation {
        name: "half of the requests are used",
        setup: WAITING,
        jobs: &[
            // No old workouts, and yesterday's may still be read.
            (
                StravaPoll,
                r#"UPDATE integration_sync_state SET cursor=cursor||'{"older":{"before":"@-9d","page":3}}' WHERE account_id='#a2'"#,
            ),
            // After that all is as on any other day.
            (StravaPoll, ""),
        ],
        answer: |ask| {
            let used = if ask.job == 0 { "100,10" } else { "1,1" };
            let reply = match ask.what {
                "GET athlete/activities" => Data(json!([])),
                _ => details(ask)?,
            };
            Some(Used(used, Box::new(reply)))
        },
    },
    Situation {
        name: "most of the requests of the day are used",
        setup: WAITING,
        jobs: &[(StravaPoll, ""), (StravaPoll, "")],
        answer: |ask| {
            let used = if ask.job == 0 { "10,1600" } else { "1,1" };
            let reply = match ask.what {
                "GET athlete/activities" => Data(json!([])),
                _ => details(ask)?,
            };
            Some(Used(used, Box::new(reply)))
        },
    },
    Situation {
        name: "an older run waits while half of the requests are used",
        setup: r##"UPDATE integration_sync_state SET cursor='{"through":"@-2h","older":null,"lateAt":"@-25h","details":{}}' WHERE account_id='#a2';
            INSERT INTO activities(id,user_id,provider_slug,external_id,source,sport,title,start_time,end_time,created_at,updated_at)
             VALUES('#b1','me','strava','19','integration','run','Run','@-8d','@-191h','@-1d','@-1d')"##,
        jobs: &[(StravaPoll, "")],
        answer: |_| Some(Used("100,10", Box::new(Data(json!([]))))),
    },
    Situation {
        name: "too many requests for the list and then for the details",
        setup: WAITING,
        jobs: &[
            (StravaPoll, ""),
            (StravaPoll, ""),
            (StravaRequest, ASKED),
            (StravaPoll, ""),
        ],
        answer: |ask| {
            Some(match (ask.what, ask.job) {
                ("GET athlete/activities", 0) => Used("200,20", Box::new(Status(429))),
                ("GET athlete/activities", _) => Data(json!([])),
                (_, 1) => Used("20,2000", Box::new(Status(429))),
                (_, 2) => Status(429),
                _ => return details(ask),
            })
        },
    },
    Situation {
        name: "two people, and too many requests already with the first one",
        setup: r##"UPDATE integration_accounts SET status='connected' WHERE provider_slug='strava';
            UPDATE integration_sync_state SET last_status='ok',cursor='{"through":"@-2h","older":null,"lateAt":"@-2h","details":{}}'"##,
        jobs: &[(StravaPoll, "")],
        answer: |_| Some(Used("200,20", Box::new(Status(429)))),
    },
    Situation {
        name: "two people with old workouts share the requests",
        setup: r##"UPDATE integration_accounts SET status='connected' WHERE provider_slug='strava';
            UPDATE integration_sync_state SET last_status='ok',cursor='{"through":"@-2h","older":null,"lateAt":"@-2h","details":{}}';
            INSERT INTO activities(user_id,provider_slug,external_id,source,sport,title,start_time,created_at,updated_at)
             SELECT who,'strava',n::text,'integration','run','Run '||n,'@-50d'::timestamp-n*interval '1 day','@-9d','@-9d' FROM generate_series(1,30) n,(VALUES('me'),('other')) p(who)"##,
        jobs: &[(StravaPoll, "")],
        answer: |ask| {
            Some(match ask.what {
                "GET athlete/activities" => Data(json!([])),
                _ => Status(404),
            })
        },
    },
    Situation {
        name: "more old workouts than one sync reads",
        setup: "",
        jobs: &[(StravaPoll, ""), (StravaPoll, "")],
        answer: |ask| {
            if ask.what != "GET athlete/activities" {
                return Some(Status(404));
            }
            if ask.query.contains_key("after") {
                return Some(Data(json!([])));
            }
            let page: i64 = ask.page().parse().ok()?;
            let old = |page: i64| run(ask, page as u64, &format!("-{}d", page + 100));
            Some(Data(if page > 12 {
                json!([])
            } else {
                json!([old(page)])
            }))
        },
    },
    Situation {
        name: "access that ended before the sync, and again during it",
        setup: SYNCED,
        jobs: &[(StravaPoll, EXPIRED), (StravaPoll, ""), (StravaPoll, "")],
        answer: |ask| {
            Some(match (ask.what, ask.job) {
                ("POST oauth/token", 0) => {
                    renewed("second", json!({"expires_in":7200,"token_type":"bearer"}))
                }
                ("POST oauth/token", 1) => renewed("third", json!({"expires_in":21600})),
                // A new one does not help either.
                ("POST oauth/token", _) => renewed("fourth", json!({"expires_in":21600})),
                (_, 0) => Data(json!([])),
                (_, 1) if ask.token == "Bearer second" => Status(401),
                (_, 1) => Data(json!([])),
                _ => Status(401),
            })
        },
    },
    Situation {
        name: "access that Strava does not renew",
        setup: SYNCED,
        jobs: &[
            (StravaPoll, EXPIRED),
            (StravaPoll, SEEN),
            (StravaPoll, ""),
            (StravaPoll, ""),
            (StravaPoll, ""),
            (StravaPoll, ""),
            (StravaPoll, ""),
            // Now it says that the person ended it.
            (StravaPoll, ""),
            (StravaPoll, ""),
        ],
        answer: |ask| {
            let mut ours: Value = serde_json::from_str(LOST).unwrap();
            ours["errors"]
                .as_array_mut()
                .unwrap()
                .push(json!({"resource":"Application","field":"client_id","code":"invalid"}));
            Some(match ask.job {
                0 => Status(500),
                1 => Refused(401, ours),
                2 => Refused(400, json!({"message":"Bad Request"})),
                3 => Status(429),
                4 => renewed("", json!({"expires_in":21600})),
                5 => renewed("second", json!({"expires_in":86401})),
                6 => renewed(
                    "second",
                    json!({"expires_at":1_700_000_000,"expires_in":21600}),
                ),
                _ => Refused(400, serde_json::from_str(LOST).unwrap()),
            })
        },
    },
    Situation {
        name: "lists that make no sense",
        setup: SYNCED,
        jobs: &[
            (StravaPoll, ""),
            (StravaPoll, SEEN),
            (StravaPoll, ""),
            (StravaPoll, ""),
            (StravaPoll, ""),
            (StravaRequest, ASKED),
            (
                StravaRequest,
                r##"INSERT INTO user_preferences(user_id,preferences,created_at,updated_at) VALUES('me','{"notifications":{"inApp":{"syncFailures":false}}}',now(),now());
                    DELETE FROM notifications; INSERT INTO kamille_api_sync_jobs(account_id,generation,reason) VALUES('#a2',gen_random_uuid(),'manual')"##,
            ),
        ],
        answer: |ask| {
            let mut nameless = run(ask, 1, "-1d");
            nameless["name"] = Value::Null;
            Some(match ask.job {
                0 => Data(json!({"message":"none"})),
                1 => Data(json!([run(ask, 1, "-1d"), run(ask, 0, "-1d")])),
                // None of a page is kept when one of them is wrong.
                2 => Data(json!([run(ask, 1, "-1d"), nameless])),
                3 => Broken,
                4 => Moved("https://www.strava.com/login"),
                5 => Status(403),
                _ => Status(500),
            })
        },
    },
    Situation {
        name: "no answer in time",
        setup: SYNCED,
        jobs: &[(StravaPoll, "")],
        answer: |_| Some(Slow),
    },
    Situation {
        name: "the connection changes during the sync",
        setup: SYNCED,
        jobs: &[
            (StravaPoll, ""),
            (StravaPoll, ""),
            (
                StravaPoll,
                "UPDATE integration_accounts SET status='connected' WHERE id='#a2';
                 UPDATE integration_sync_runs SET status='error' WHERE status='running'",
            ),
        ],
        answer: |ask| {
            let workouts = json!([run(ask, 1, "-1d")]);
            Some(match (ask.what, ask.job) {
                ("GET athlete/activities", 0) => Meanwhile(
                    "UPDATE integration_credentials SET id='#c5' WHERE account_id='#a2'",
                    workouts,
                ),
                ("GET athlete/activities", 1) => Meanwhile(
                    "UPDATE integration_accounts SET status='revoked' WHERE id='#a2'",
                    workouts,
                ),
                // Somebody reads another workout anew, and that stays noted.
                ("GET athlete/activities", _) => Meanwhile(
                    r##"UPDATE integration_sync_state SET cursor=jsonb_set(cursor,'{details,7}','{"tries":0}') WHERE account_id='#a2'"##,
                    workouts,
                ),
                _ => return details(ask),
            })
        },
    },
    Situation {
        name: "a sync that still runs, one that stopped, and who has no connection",
        setup: SYNCED,
        jobs: &[
            (
                StravaPoll,
                "INSERT INTO integration_sync_runs(id,account_id,status,trigger,started_at,created_at,updated_at) VALUES('#11','#a2','running','scheduled','@-14m','@-14m','@-14m')",
            ),
            (StravaRequest, ASKED),
            (
                StravaPoll,
                "UPDATE integration_sync_runs SET started_at='@-16m'",
            ),
            (
                StravaRequest,
                "INSERT INTO kamille_api_sync_jobs(account_id,generation,reason,requested_at) VALUES('#a2',gen_random_uuid(),'manual','@-16m')",
            ),
            (
                StravaRequest,
                "UPDATE kamille_api_sync_jobs SET requested_at=now(),attempts=3",
            ),
            (
                StravaRequest,
                "UPDATE kamille_api_sync_jobs SET attempts=0,available_at='@+1h'",
            ),
            (
                StravaRequest,
                "UPDATE kamille_api_sync_jobs SET available_at=now(),account_id='#a102'",
            ),
            (
                StravaPoll,
                "UPDATE integration_credentials SET access_token_enc='broken' WHERE account_id='#a2'",
            ),
            (
                StravaPoll,
                r#"UPDATE integration_accounts SET settings='{"stravaErasurePending":"true"}' WHERE id='#a2'"#,
            ),
        ],
        answer: |_| Some(Data(json!([]))),
    },
];

/// A run of an hour.
pub(super) fn run(ask: &Ask, id: u64, day: &str) -> Value {
    json!({"id":id,"name":format!("Run {id}"),"start_date":ask.at(day),"elapsed_time":3600,"moving_time":3000,
        "distance":9999.5,"total_elevation_gain":12.4,"type":"Run","sport_type":"TrailRun","map":{"summary_polyline":"line"}})
}
/// A workout in full, without anything that needs one more request.
fn details(ask: &Ask) -> Option<Reply> {
    let id = ask.what.strip_prefix("GET activities/")?.parse().ok()?;
    let mut workout = run(ask, id, "-1d");
    workout["map"] = Value::Null;
    Some(Data(workout))
}
fn renewed(name: &str, more: Value) -> Reply {
    let mut tokens = json!({"access_token":name,"refresh_token":format!("{name}-refresh")});
    tokens
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    Data(tokens)
}

fn everything(ask: &Ask) -> Option<Reply> {
    let workout = |id: u64| {
        let (day, kind) = match id {
            1 => ("-1d", "Run"),
            2 => ("-10d", "EBikeRide"),
            3 => ("-30d", "Hike"),
            4 => ("-31d", "Walk"),
            5 => ("-32d", "Swim"),
            6 => ("-2h", "VirtualRun"),
            _ => ("-40d", "Run"),
        };
        let mut workout = run(ask, id, day);
        workout["type"] = json!(kind);
        workout["sport_type"] = json!(kind);
        if id == 3 {
            workout["private"] = json!(true);
            workout["commute"] = json!(false);
            workout["distance"] = Value::Null;
        }
        if id == 1 && ask.job > 0 {
            workout["name"] = json!("Renamed");
            workout["distance"] = json!(5000);
        }
        workout
    };
    if let Some(id) = ask.what.strip_prefix("GET activities/") {
        let mut workout = workout(id.parse().ok()?);
        // Nothing that needs one more request.
        workout["manual"] = json!(true);
        return Some(Data(workout));
    }
    let list: &[u64] = match (ask.query.contains_key("before"), ask.page(), ask.job) {
        (true, "1", _) => &[1, 2, 3, 4, 5],
        (false, "1", 1) => &[1, 6],
        // Each page until an empty one. A workout on two of them counts once.
        (false, "1", 2) => &[6],
        (false, "2", 2) => &[6, 7],
        _ => &[],
    };
    Some(Data(list.iter().map(|id| workout(*id)).collect()))
}
