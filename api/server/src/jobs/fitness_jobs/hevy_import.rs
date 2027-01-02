//! What a sync takes over from Hevy, and the measurements that it sends there.
use super::{
    Ask, Broken, Data, ExerciseLinks, HevyPoll, HevyRequest, Meanwhile, Moved, Refused, Reply,
    Situation, Slow, Status,
};
use serde_json::{Value, json};

/// The person asks for a sync.
const ASKED: &str = "INSERT INTO kamille_api_sync_jobs(account_id,generation,reason) VALUES('#a1',gen_random_uuid(),'manual')";
/// The first sync was a while ago, so that the next one may look at less.
const SYNCED: &str = r##"UPDATE integration_sync_state SET last_status='ok',cursor='{"workouts":{"through":"@-2d","wholeAt":"@-2h","failed":[]},"exerciseTemplatesSyncedAt":"@-2h","exerciseTemplatesFailed":false}' WHERE account_id='#a1';
    INSERT INTO exercises(id,user_id,source,external_id,name,tracking_type,created_at,updated_at) VALUES('#d1','me','hevy','known','Known lift','weight_reps','@-9d','@-9d')"##;
/// The person has seen what they were told, so that it shows when they are told again.
const SEEN: &str = "UPDATE notifications SET created_at='@-3h',read_at='@-2h'";
/// The person gives another key meanwhile.
const NEW_KEY: &str =
    "UPDATE integration_credentials SET id=gen_random_uuid() WHERE account_id='#a1'";

/// Measurements in many places, and a day for each way that they can differ.
const MEASURED: &str = r##"INSERT INTO fitness_progress_entries(id,user_id,recorded_at,origin,provider_slug,external_id,provider_data,deleted_at,created_at,updated_at) VALUES
     ('#e1','me','2026-03-01 08:00',NULL,NULL,NULL,'{}',NULL,'@-9d','@-9d'),
     ('#e2','me','2026-03-02 12:00','hevy','hevy','2026-03-02','{"syncedAt":"@-5d","snapshot":{"chest_cm":100,"waist":80,"hips":90}}',NULL,'@-9d','@-4d'),
     ('#e3','me','2026-03-03 12:00','hevy','hevy','2026-03-03','{"syncedAt":"@-4d","snapshot":{"chest_cm":100,"waist":80,"hips":90}}',NULL,'@-9d','@-5d'),
     ('#e4','me','2026-03-04 08:00',NULL,NULL,NULL,'{}',NULL,'@-9d','@-9d'),
     ('#e5','me','2026-03-05 08:00',NULL,NULL,NULL,'{}',NULL,'@-9d','@-9d'),
     ('#e6','me','2026-03-05 20:00',NULL,NULL,NULL,'{}',NULL,'@-9d','@-8d'),
     ('#e7','me','2026-03-06 08:00','whoop',NULL,NULL,'{}',NULL,'@-9d','@-9d'),
     ('#e8','me','2026-03-07 08:00',NULL,NULL,NULL,'{}','@-8d','@-9d','@-8d'),
     ('#e9','me','2026-03-08 08:00',NULL,NULL,NULL,'{}',NULL,'@-9d','@-9d'),
     ('#e10','other','2026-03-01 08:00','kamille',NULL,NULL,'{}',NULL,'@-9d','@-9d');
    INSERT INTO fitness_progress_measurements(id,entry_id,name,kind,value,unit,created_at) VALUES
     ('#f1','#e1','Biceps','length',31,'cm','@-9d'),('#f2','#e1',' left BICEP ','length',30.25,'cm','@-9d'),
     ('#f3','#e1','Body fat','custom',20.5,'%','@-9d'),('#f4','#e1','Mood','custom',5,'','@-9d'),
     ('#f5','#e2','Chest','length',101,'cm','@-9d'),('#f6','#e2','Waist','length',80,'cm','@-9d'),('#f7','#e2','Mood','custom',5,'','@-9d'),
     ('#f8','#e3','Chest','length',101,'cm','@-9d'),('#f9','#e3','Waist','length',80,'cm','@-9d'),('#f10','#e3','Hips','length',90,'cm','@-9d'),
     ('#f11','#e4','Weight','weight',70,'kg','@-9d'),('#f12','#e5','Neck','length',36,'cm','@-9d'),
     ('#f13','#e6','Neck','length',37,'cm','@-9d'),('#f14','#e7','Weight','weight',71,'kg','@-9d'),
     ('#f15','#e8','Weight','weight',72,'kg','@-9d'),('#f16','#e9','Mood','custom',5,'','@-9d'),
     ('#f17','#e10','Weight','weight',90,'kg','@-9d')"##;

pub(super) const SITUATIONS: &[Situation] = &[
    Situation {
        name: "everything, then nothing new, then changes",
        setup: "",
        jobs: &[
            (HevyPoll, ""),
            (ExerciseLinks, ""),
            (HevyPoll, ""),
            // This one reads all workouts and all exercises again, as they were a day ago.
            (
                HevyPoll,
                r#"UPDATE integration_sync_state SET cursor=cursor||'{"exerciseTemplatesSyncedAt":"@-25h"}'||jsonb_build_object('workouts',cursor->'workouts'||'{"wholeAt":"@-25h"}') WHERE account_id='#a1'"#,
            ),
            (ExerciseLinks, ""),
            (HevyRequest, ASKED),
            (HevyRequest, ""),
        ],
        answer: everything,
    },
    Situation {
        name: "each part fails in its own way",
        setup: "INSERT INTO fitness_routine_folders(id,user_id,provider_slug,external_id,title,created_at,updated_at) VALUES('#b1','me','hevy','5','Kept','@-9d','@-9d')",
        jobs: &[(HevyPoll, ""), (HevyPoll, ""), (HevyPoll, "")],
        answer: parts_fail,
    },
    Situation {
        name: "no workouts",
        setup: SYNCED,
        jobs: &[
            (HevyPoll, ""),
            (HevyPoll, SEEN),
            (HevyPoll, ""),
            (HevyRequest, ASKED),
            (HevyPoll, ""),
            (HevyPoll, ""),
            (HevyPoll, ""),
            (
                HevyRequest,
                r##"INSERT INTO user_preferences(user_id,preferences,created_at,updated_at) VALUES('me','{"notifications":{"inApp":{"syncFailures":false}}}',now(),now());
                    DELETE FROM notifications; INSERT INTO kamille_api_sync_jobs(account_id,generation,reason) VALUES('#a1',gen_random_uuid(),'manual')"##,
            ),
        ],
        answer: no_workouts,
    },
    Situation {
        name: "no answer in time",
        setup: SYNCED,
        jobs: &[(HevyPoll, "")],
        answer: |_| Some(Slow),
    },
    Situation {
        name: "the connection changes during the sync",
        setup: SYNCED,
        jobs: &[
            (HevyPoll, ""),
            (HevyPoll, ""),
            (
                HevyPoll,
                "UPDATE integration_accounts SET status='connected' WHERE id='#a1'",
            ),
        ],
        answer: |ask| {
            Some(match (ask.what, ask.job) {
                ("GET workouts", 0) => Meanwhile(NEW_KEY, json!({"page_count":1,"workouts":[lift(ask, "one", "-1d")]})),
                ("GET routines", 1) => Meanwhile(
                    "UPDATE integration_accounts SET status='revoked' WHERE id='#a1'",
                    json!({"page_count":1,"routines":[]}),
                ),
                ("GET body_measurements", 2) => Meanwhile(
                    "UPDATE integration_sync_runs SET status='error' WHERE status='running'",
                    json!({"page_count":1,"body_measurements":[{"date":"2026-03-01","hips":90}]}),
                ),
                _ => return nothing(ask),
            })
        },
    },
    Situation {
        name: "a sync that still runs, one that stopped, and who has no connection",
        setup: SYNCED,
        jobs: &[
            (
                HevyPoll,
                "INSERT INTO integration_sync_runs(id,account_id,status,trigger,started_at,created_at,updated_at) VALUES('#11','#a1','running','scheduled','@-14m','@-14m','@-14m')",
            ),
            (HevyRequest, ASKED),
            (
                HevyPoll,
                "UPDATE integration_sync_runs SET started_at='@-16m'",
            ),
            // Too old, already tried, for another reason, and not yet.
            (
                HevyRequest,
                "INSERT INTO kamille_api_sync_jobs(account_id,generation,reason,requested_at) VALUES('#a1',gen_random_uuid(),'manual','@-16m')",
            ),
            (
                HevyRequest,
                "UPDATE kamille_api_sync_jobs SET requested_at=now(),attempts=3",
            ),
            (
                HevyRequest,
                "UPDATE kamille_api_sync_jobs SET attempts=0,available_at='@+1h'",
            ),
            (
                HevyRequest,
                "UPDATE kamille_api_sync_jobs SET available_at=now(),account_id='#a101'",
            ),
            (
                HevyPoll,
                "UPDATE integration_credentials SET access_token_enc='broken' WHERE account_id='#a1'",
            ),
            (
                HevyPoll,
                "UPDATE integration_accounts SET deleted_at='@-1h' WHERE id='#a1'",
            ),
        ],
        answer: nothing,
    },
    Situation {
        name: "two people, of whom the first one's key is refused",
        setup: r##"UPDATE integration_accounts SET status='connected',last_synced_at='@-2h' WHERE id='#a101';
            UPDATE integration_sync_state SET cursor='{"exerciseTemplatesSyncedAt":"@-2h"}'"##,
        jobs: &[(HevyPoll, "")],
        answer: |ask| {
            if ask.token == "first" {
                return Some(Refused(401, json!({"error":"Invalid key"})));
            }
            match ask.what {
                "GET workouts" => one(ask, lift(ask, "theirs", "-1d")),
                _ => nothing(ask),
            }
        },
    },
    Situation {
        name: "more than a hundred workouts that make no sense",
        setup: "",
        jobs: &[(HevyPoll, ""), (HevyPoll, "")],
        answer: |ask| match ask.what {
            "GET workouts" => {
                let page: u64 = ask.page().parse().unwrap();
                let bad = |n| json!({"id":format!("bad-{page}-{n}"),"start_time":ask.at("-3d")});
                let bad: Vec<Value> = (0..10).map(bad).collect();
                Some(Data(json!({"page":page,"page_count":11,"workouts":bad})))
            }
            _ => nothing(ask),
        },
    },
    Situation {
        name: "a workout that failed ten times waits for a day, and one that failed less goes on",
        setup: r##"UPDATE integration_sync_state SET cursor='{"workouts":{"through":"@-2d","wholeAt":"@-2h","failed":[{"id":"ten","tries":10,"triedAt":"@-3h"},{"id":"one","tries":9,"triedAt":"@-3h"}]},"exerciseTemplatesSyncedAt":"@-2h"}' WHERE account_id='#a1'"##,
        jobs: &[
            (HevyPoll, ""),
            (
                HevyPoll,
                r##"UPDATE integration_sync_state SET cursor=jsonb_set(cursor,'{workouts,failed}','[{"id":"ten","tries":10,"triedAt":"@-25h"}]') WHERE account_id='#a1'"##,
            ),
        ],
        answer: |ask| match (ask.what, ask.page()) {
            ("GET workouts", page) => {
                let found = match page {
                    "1" => lift(ask, "old", "-3d"),
                    "2" => json!({"id":"one","start_time":ask.at("-4d")}),
                    _ => lift(ask, "ten", "-5d"),
                };
                let page: u64 = page.parse().unwrap();
                Some(Data(json!({"page":page,"page_count":4,"workouts":[found]})))
            }
            _ => nothing(ask),
        },
    },
    Situation {
        name: "workouts that Kamille sent there itself",
        setup: r##"INSERT INTO activities(id,user_id,provider_slug,external_id,source,sport,title,start_time,end_time,created_at,updated_at) VALUES
             ('#b1','me',NULL,NULL,'manual','strength','Sent','2026-02-01 10:00','2026-02-01 11:00','@-9d','@-9d'),
             ('#b2','me',NULL,NULL,'manual','strength','Lost','2026-02-02 10:00','2026-02-02 11:00','@-9d','@-9d'),
             ('#b3','me',NULL,NULL,'manual','strength','Other title','2026-02-02 10:00','2026-02-02 11:00','@-9d','@-9d'),
             ('#b4','me','hevy','lost','integration','strength','Lost','2026-02-02 10:00','2026-02-02 11:00','@-9d','@-9d');
            INSERT INTO hevy_workout_exports(activity_id,user_id,status,hevy_workout_id,posted_start,posted_end,posted_title,post_attempted_at,created_at,updated_at) VALUES
             ('#b1','me','sent','sent','2026-02-01 10:00','2026-02-01 11:00','Sent','2026-02-01 12:00','@-9d','@-9d'),
             ('#b2','me','sending',NULL,'2026-02-02 10:00:01','2026-02-02 10:59:59','Lost','2026-02-02 12:00','@-8d','@-8d'),
             ('#b3','me','sending',NULL,'2026-02-02 10:00:01','2026-02-02 10:59:59','Other title','2026-02-02 12:00','@-9d','@-9d')"##,
        jobs: &[(HevyPoll, ""), (HevyPoll, "")],
        answer: |ask| match ask.what {
            "GET workouts" => Some(Data(json!({"page_count":1,"workouts":[
                {"id":"lost","title":"Lost","start_time":"2026-02-02T10:00:00Z","end_time":"2026-02-02T11:00:00Z",
                    "created_at":"2026-02-02T12:00:00Z","exercises":[]},
                // Another one of these times that was there ten minutes before.
                {"id":"before","title":"Other title","start_time":"2026-02-02T10:00:00Z","end_time":"2026-02-02T11:00:00Z",
                    "created_at":"2026-02-02T11:49:00Z","exercises":[]},
                {"id":"sent","title":"Sent","start_time":"2026-02-01T10:00:00Z","end_time":"2026-02-01T11:00:00Z","exercises":[]},
            ]}))),
            _ => nothing(ask),
        },
    },
    Situation {
        name: "measurements in both places",
        setup: MEASURED,
        jobs: &[
            (HevyPoll, ""),
            (HevyPoll, ""),
            // From here on, a weight from Kamille makes it the one that is right.
            (
                HevyPoll,
                "UPDATE fitness_progress_entries SET origin='kamille',updated_at=now() WHERE id='#e4';
                 UPDATE fitness_progress_measurements SET value=69.5 WHERE entry_id='#e4' AND kind='weight'",
            ),
            (HevyPoll, ""),
        ],
        answer: measured,
    },
    Situation {
        name: "measurements that Hevy refuses or that change meanwhile",
        setup: MEASURED,
        jobs: &[(HevyPoll, ""), (HevyPoll, ""), (HevyPoll, "")],
        answer: |ask| {
            Some(match (ask.what, ask.job) {
                ("POST body_measurements", 0) => match ask.body["date"].as_str().unwrap() {
                    "2026-03-01" => Status(400),
                    "2026-03-04" => Status(429),
                    _ => Meanwhile(
                        "UPDATE fitness_progress_entries SET updated_at=now() WHERE id='#e6'",
                        json!({}),
                    ),
                },
                ("POST body_measurements", 1) => match ask.body["date"].as_str().unwrap() {
                    "2026-03-01" | "2026-03-04" => Status(409),
                    _ => Status(400),
                },
                ("POST body_measurements", _) => Meanwhile(NEW_KEY, json!({})),
                ("GET body_measurements/2026-03-01", _) => Data(json!({"date":"2026-03-02"})),
                ("GET body_measurements/2026-03-04", _) => {
                    Data(json!({"date":"2026-03-04","neck_cm":"36","waist":80.456,"note":"Theirs"}))
                }
                ("PUT body_measurements/2026-03-04", _) => Status(500),
                _ => return nothing(ask),
            })
        },
    },
];

/// Every part of Hevy with nothing in it.
pub(super) fn nothing(ask: &Ask) -> Option<Reply> {
    let part = ask.what.strip_prefix("GET ")?;
    let parts = [
        "workouts",
        "routines",
        "body_measurements",
        "routine_folders",
        "exercise_templates",
    ];
    parts
        .contains(&part)
        .then(|| Data(json!({"page_count":0,part:[]})))
}
/// All of a part, which is one thing.
fn one(ask: &Ask, found: Value) -> Option<Reply> {
    let part = ask.what.strip_prefix("GET ")?;
    Some(Data(json!({"page":1,"page_count":1,part:[found]})))
}
/// A workout of an hour that is long enough ago.
fn lift(ask: &Ask, id: &str, day: &str) -> Value {
    json!({"id":id,"title":"Lift","start_time":ask.at(day),"end_time":ask.at(day),"updated_at":ask.at(day),
        "exercises":[{"title":"Squat (Barbell)","exercise_template_id":"squat","sets":[{"type":"normal","reps":5,"weight_kg":80}]}]})
}

fn everything(ask: &Ask) -> Option<Reply> {
    // The fourth sync and later ones find the changes.
    let new = ask.job >= 3;
    Some(Data(match (ask.what, ask.page()) {
        ("GET workouts", "1") => {
            let mut workout = json!({"id":"one","title":"Morning","description":"Good","routine_id":"routine","is_private":true,
                "start_time":ask.at("-1d"),"end_time":ask.at("-1440m"),"updated_at":ask.at("-20h"),"exercises":[
                    {"index":0,"title":"Bench Press (Barbell)","notes":"Slow","exercise_template_id":"bench","superset_id":0,"sets":[
                        {"index":0,"type":"warmup","reps":10,"weight_kg":20.126},{"index":1,"type":" Normal ","reps":8,"weight_kg":60},
                        {"index":2,"type":"failure","reps":3,"weight_kg":60},{"index":3,"type":"unknown","reps":1,"weight_kg":60}]},
                    {"index":1,"title":"My lift","notes":"","exercise_template_id":"mine","sets":[{"type":"dropset","reps":12}]},
                    {"index":2,"title":"Never seen","sets":[{"type":"normal","duration_seconds":30}]}]});
            workout["end_time"] = json!(ask.at("-23h"));
            if new {
                // Only the words, so the sets stay.
                workout["title"] = json!("Morning again");
            }
            json!({"page":1,"page_count":2,"workouts":[workout,
                {"id":"future","title":"Later","start_time":ask.at("+1d"),"end_time":ask.at("+1d"),"updated_at":null,"exercises":[]}]})
        }
        ("GET workouts", "2") => {
            let reps = if new { 6 } else { 5 };
            json!({"page":2,"page_count":2,"data":[
                {"id":"two","title":"Run","start_time":ask.at("-3d"),"end_time":ask.at("-71h"),"updated_at":ask.at("-3d"),"exercises":[
                    {"title":"Running","exercise_template_id":"run","sets":[{"type":"normal","distance_meters":5000,"duration_seconds":1500}]},
                    {"title":"Pull-Up","exercise_template_id":"gone","sets":[{"type":"normal","reps":reps}]}]},
                {"id":3,"title":null,"start_time":ask.at("-4d"),"end_time":ask.at("-4d"),"updated_at":ask.at("-4d"),"exercises":[]}]})
        }
        ("GET routines", "1") => {
            let title = if new { "Push 2" } else { "Push" };
            json!({"page_count":2,"routines":[{"id":"routine","title":title,"folder_id":5,"notes":"Twice a week","updated_at":ask.at("-2d"),"exercises":[
                {"index":0,"title":"Bench Press (Barbell)","exercise_template_id":"bench","rest_seconds":90.4,"superset_id":1,"notes":"Slow","sets":[
                    {"index":0,"type":"warmup","reps":null,"rep_range":{"start":8,"end":12},"weight_kg":40},
                    {"index":1,"type":"normal","reps":6,"weight_kg":60.5,"custom_metric":2}]},
                {"index":1,"title":" ","sets":[{"type":"normal","duration_seconds":45,"distance_meters":100}]},
                {"index":2,"title":"Plank","sets":[]}]}]})
        }
        ("GET routines", _) => {
            json!({"page_count":2,"routines":[{"id":"empty","title":" ","folder_id":"text","exercises":[]}]})
        }
        ("GET body_measurements", "1") => {
            let chest = if new { 101. } else { 100. };
            json!({"page_count":2,"body_measurements":[
                {"date":"2026-03-02","weight_kg":70.456,"lean_mass_kg":50,"fat_percent":20,"neck_cm":36,"shoulder_cm":110,"chest_cm":chest,
                    "left_bicep_cm":30,"right_bicep_cm":30,"left_forearm_cm":25,"right_forearm_cm":26,"abdomen":80,"waist":75,"hips":90,
                    "left_thigh":50,"right_thigh":null,"left_calf":35,"right_calf":35.004,"picture":"none"}]})
        }
        ("GET body_measurements", _) => {
            json!({"page_count":2,"body_measurements":[{"date":"2026-03-01","waist":76},{"date":"2026-02-01","picture":"none"}]})
        }
        ("GET routine_folders", _) => {
            let mut folders = vec![json!({"id":5,"title":"Mine","index":1.4})];
            if new {
                folders[0]["title"] = json!("Ours");
            } else {
                folders.push(json!({"id":6,"title":"","index":2}));
            }
            json!({"page_count":1,"routine_folders":folders})
        }
        ("GET exercise_templates", page) => {
            let template = |id: &str, title: &str, kind: &str, muscle: &str, others: Value| json!({"id":id,"title":title,"type":kind,"primary_muscle_group":muscle,"secondary_muscle_groups":others});
            let first = json!([
                template("bench", "Bench Press (Barbell)", "weight_reps", "chest", json!(["Triceps", "delts", "chest", ""])),
                template("mine", " My lift ", "bodyweight assisted", "Upper Back", json!(["traps", "trapezius"])),
                template("run", if new { "Running fast" } else { "Running" }, "distance_duration", "cardio", json!(null)),
                template("band", "Row (Resistance Band)", "REPS", "middle-back", json!(["lats", "unknown"])),
                template("trx", "Press (TRX)", "short distance weight", "quads", json!([])),
                template("odd", "Odd (Thing)", "something", "", json!([7])),
                {"id":"nameless","title":" "},
                {"title":"Without an id"},
            ]);
            match page {
                "1" => json!({"page":1,"page_count":2,"exercise_templates":first}),
                // One that is gone later.
                _ if new => json!({"page_count":2,"exercise_templates":[]}),
                _ => {
                    json!({"page_count":2,"exercise_templates":[template("old", "Old", "duration", "neck", json!([]))]})
                }
            }
        }
        _ => return None,
    }))
}

fn parts_fail(ask: &Ask) -> Option<Reply> {
    Some(match (ask.what, ask.job) {
        ("GET workouts", 0 | 1) => {
            let mut without_end = lift(ask, "without-end", "-2d");
            without_end["end_time"] = Value::Null;
            Data(
                json!({"page_count":1,"workouts":[lift(ask, "right", "-1d"),without_end,
                {"id":"without-exercises","start_time":ask.at("-3d"),"end_time":ask.at("-3d")}]}),
            )
        }
        ("GET workouts", _) => Data(json!({"page_count":1,"workouts":[lift(ask, "right", "-1d"),
            lift(ask, "without-end", "-2d"),lift(ask, "without-exercises", "-3d")]})),
        ("GET routines", 0) => Status(500),
        ("GET routines", 1) => Data(
            json!({"page_count":1,"routines":[{"id":"wrong"},{"id":"right","title":"Right","exercises":[]}]}),
        ),
        ("GET body_measurements", 0) => {
            Data(json!({"page_count":1,"body_measurements":[{"date":"2026-02-30","waist":70}]}))
        }
        // Nothing, although there are more pages.
        ("GET body_measurements", 1) => Data(json!({"page_count":2,"body_measurements":[]})),
        ("GET routine_folders", 0) => Status(403),
        ("GET routine_folders", 1) => match ask.page() {
            "1" => Data(json!({"page_count":2,"routine_folders":[{"id":6,"title":"New"}]})),
            _ => Broken,
        },
        ("GET exercise_templates", 0) => Status(404),
        // Another page than the one that it wanted.
        ("GET exercise_templates", 1) => {
            Data(json!({"page":2,"page_count":2,"exercise_templates":[]}))
        }
        _ => return nothing(ask),
    })
}

fn no_workouts(ask: &Ask) -> Option<Reply> {
    Some(match ask.job {
        0 | 1 => Status(500),
        2 => match ask.what {
            "GET workouts" => return nothing(ask),
            // A sync that ended with something wrong.
            "GET routines" => Status(500),
            _ => return nothing(ask),
        },
        3 => Status(429),
        4 => Status(429),
        5 => Broken,
        6 => Moved("https://api.hevyapp.com/v1/elsewhere"),
        _ => Data(json!({"page_count":1,"workouts":{}})),
    })
}

fn measured(ask: &Ask) -> Option<Reply> {
    Some(match ask.what {
        "GET body_measurements" => {
            let mut days = vec![
                json!({"date":"2026-03-02","chest_cm":100,"waist":79,"hips":91}),
                json!({"date":"2026-03-03","chest_cm":102,"waist":79}),
                json!({"date":"2026-03-09","waist":79}),
            ];
            if ask.job > 0 {
                days[0] = json!({"date":"2026-03-02","chest_cm":101,"waist":79,"hips":91});
                days.push(json!({"date":"2026-03-04","weight_kg":70,"neck_cm":36}));
                days.push(json!({"date":"2026-03-10","waist":79}));
            }
            Data(json!({"page_count":1,"body_measurements":days}))
        }
        "POST body_measurements" if ask.body["date"] == "2026-03-04" => Status(409),
        "POST body_measurements" => Broken,
        "GET body_measurements/2026-03-04" => Data(json!({"date":"2026-03-04","neck_cm":36})),
        what if what.starts_with("PUT ") => Status(204),
        _ => return nothing(ask),
    })
}
