//! The workouts that Kamille sends to Hevy.
use super::{
    Ask, Broken, Data, Dispatch, HevyExport, Meanwhile, Moved, Refused, Reply, Situation, Status,
};
use serde_json::{Value, json};

const FIRST: super::Job = HevyExport(r##"{"userId":"me","activityId":"#b1"}"##);
const SECOND: super::Job = HevyExport(r##"{"userId":"me","activityId":"#b2"}"##);
/// The next try may come at once.
const NOW: &str = "UPDATE hevy_workout_exports SET next_attempt_at=NULL";
const EDITED: &str =
    "UPDATE activities SET title='Evening',notes=NULL,visibility='friends' WHERE id='#b1';
    UPDATE hevy_workout_exports SET revision=revision+1,status='pending' WHERE activity_id='#b1'";

/// The accounts may get workouts, and there is one of an hour with a squat, which Hevy knows.
macro_rules! workout {
    ($($more:literal),*) => {
        concat!(
            r##"UPDATE integration_sync_state SET cursor='{"exerciseTemplatesSyncedAt":"@-2h"}';
            INSERT INTO exercises(id,user_id,source,external_id,name,tracking_type,equipment,primary_muscles,secondary_muscles,canonical_exercise_id,created_at,updated_at) VALUES
             ('#d1','me','hevy','squat','Squat','weight_reps',NULL,'{}','{}','d5175588-4668-5d65-8c32-3872aeb3affa','@-9d','@-9d'),
             ('#d2','me','custom','auto:mine','My  lift','weight_reps','cable','{chest,neck}','{chest,lats}',NULL,'@-9d','@-9d');
            INSERT INTO activities(id,user_id,source,sport,title,notes,visibility,start_time,end_time,duration_sec,created_at,updated_at)
             VALUES('#b1','me','manual','strength','Morning',' Good ','private','2026-01-02 10:00:00.9','2026-01-02 11:00:00.9',3600,'@-9d','@-9d');
            INSERT INTO activity_sets(id,activity_id,order_index,exercise_name,reps,weight_kg,set_type,exercise_id)
             VALUES('#21','#b1',0,'Squat (Barbell)',5,80.5,'normal','d5175588-4668-5d65-8c32-3872aeb3affa');
            INSERT INTO hevy_workout_exports(activity_id,user_id,created_at,updated_at) VALUES('#b1','me','@-9d','@-9d');"##,
            $($more),*
        )
    };
}
/// The workout has one set of an exercise that Hevy does not know.
macro_rules! unknown {
    () => {
        workout!("UPDATE activity_sets SET exercise_name='My lift',exercise_id='#d2'")
    };
}

pub(super) const SITUATIONS: &[Situation] = &[
    Situation {
        name: "a new workout, an edit, and one while it is sent",
        setup: workout!(),
        jobs: &[
            (HevyExport(r#"{"userId":"me"}"#), ""),
            (FIRST, ""),
            (FIRST, ""),
            (FIRST, EDITED),
            (FIRST, EDITED),
            (FIRST, ""),
            (HevyExport(r#"{"userId":"me"}"#), ""),
        ],
        answer: |ask| {
            Some(match (ask.what, ask.job) {
                ("POST workouts", _) => Data(json!({"workout":[{"title":"Without an id"},{"id":"sent"}]})),
                ("PUT workouts/sent", 4) => Meanwhile(
                    "UPDATE hevy_workout_exports SET revision=revision+1",
                    json!({}),
                ),
                ("PUT workouts/sent", _) => Broken,
                _ => return None,
            })
        },
    },
    Situation {
        name: "which exercises it has at Hevy",
        setup: workout!(
            "INSERT INTO exercises(id,user_id,source,external_id,name,tracking_type,canonical_exercise_id,deleted_at,created_at,updated_at) VALUES
             ('#d3','me','hevy','a-plank','Plank','duration',NULL,NULL,'@-9d','@-9d'),('#d4','me','hevy','b-plank','Plank','weight_duration',NULL,NULL,'@-9d','@-9d'),
             ('#d5','me','hevy','gone','Gone','weight_reps',NULL,'@-8d','@-9d','@-9d'),('#d6','me','custom','row','Row','weight_reps',NULL,NULL,'@-9d','@-9d'),
             ('#d7','other','hevy','theirs','Theirs','weight_reps',NULL,NULL,'@-9d','@-9d');
            INSERT INTO hevy_exercise_links(user_id,exercise_id,hevy_template_id,created_at,updated_at) VALUES('me','#d6','remembered','@-9d','@-9d');
            INSERT INTO activity_sets(id,activity_id,order_index,exercise_name,reps,weight_kg,duration_sec,distance_m,notes,set_type,exercise_id) VALUES
             ('#22','#b1',1,'Squat (Barbell)',3,90,NULL,NULL,'Deep','failure','d5175588-4668-5d65-8c32-3872aeb3affa'),
             ('#23','#b1',2,'Squat (Barbell)',3,90,NULL,NULL,' Deep ','warmup','d5175588-4668-5d65-8c32-3872aeb3affa'),
             ('#24','#b1',3,'Squat (Barbell)',3,90,NULL,NULL,'Slow','dropset','d5175588-4668-5d65-8c32-3872aeb3affa'),
             ('#25','#b1',4,'Plank',NULL,NULL,60,NULL,NULL,NULL,'ba45bddc-c326-5342-8113-9237fab0f4be'),
             ('#26','#b1',5,'Plank',NULL,10,60,NULL,NULL,NULL,'ba45bddc-c326-5342-8113-9237fab0f4be'),
             ('#27','#b1',6,'Row',8,NULL,NULL,NULL,NULL,NULL,'#d6'),
             ('#28','#b1',7,'ＳＱＵＡＴ ',8,NULL,NULL,NULL,NULL,NULL,NULL),
             ('#29','#b1',8,'squat',8,NULL,NULL,NULL,NULL,NULL,NULL);"
        ),
        jobs: &[
            (FIRST, ""),
            // An exercise that is no longer there has no id to ask Hevy for.
            (
                FIRST,
                "UPDATE hevy_workout_exports SET revision=2,status='pending'; UPDATE activity_sets SET exercise_id='#d7',exercise_name='Theirs' WHERE id='#29'",
            ),
        ],
        answer: sent,
    },
    Situation {
        name: "an exercise that is on the second page of Hevy's own",
        setup: unknown!(),
        jobs: &[(FIRST, "")],
        answer: |ask| {
            Some(match (ask.what, ask.page()) {
                ("GET exercise_templates", "1") => Data(json!({"page_count":3,"exercise_templates":[
                    {"id":"wrong-kind","title":"My lift","type":"Duration"},{"id":"longer","title":"My lift 2","type":"weight_reps"}]})),
                ("GET exercise_templates", "2") => Data(json!({"page_count":3,"data":[
                    {"id":"z","title":" my LIFT ","type":"Weight-Reps"},{"id":9,"title":"My lift","type":"new kind"}]})),
                _ => return sent(ask),
            })
        },
    },
    Situation {
        name: "an exercise that Kamille adds there",
        setup: unknown!(),
        jobs: &[
            (FIRST, ""),
            // It is known from now on.
            (FIRST, EDITED),
        ],
        answer: |ask| match ask.what {
            "POST exercise_templates" => Some(Data(json!({"exercise":{"id":"added"}}))),
            _ => sent(ask),
        },
    },
    Situation {
        name: "an exercise whose answer is lost",
        setup: unknown!(),
        jobs: &[(FIRST, "")],
        answer: |ask| {
            Some(match ask.what {
                "GET exercise_templates" if ask.before > 0 => Data(json!({"page_count":1,"exercise_templates":[
                    {"id":"added","title":"My lift","type":"weight_reps","is_custom":true}]})),
                "POST exercise_templates" => Status(500),
                _ => return sent(ask),
            })
        },
    },
    Situation {
        name: "an exercise that Hevy does not take",
        setup: unknown!(),
        jobs: &[
            (FIRST, ""),
            (FIRST, NOW),
            (FIRST, NOW),
            // Somebody else adds it at the moment, and a while later not any more.
            (
                FIRST,
                "UPDATE hevy_workout_exports SET revision=2,status='pending',permanent=false,attempts=0;
                 UPDATE hevy_exercise_links SET claim_token=gen_random_uuid(),claimed_at='@-1m'",
            ),
            (
                FIRST,
                "UPDATE hevy_workout_exports SET next_attempt_at=NULL;
                 UPDATE hevy_exercise_links SET claimed_at='@-3m'",
            ),
        ],
        answer: |ask| {
            Some(match (ask.what, ask.job) {
                ("POST exercise_templates", 0) => Status(400),
                // It is not there afterwards either.
                ("POST exercise_templates", 1) => Data(json!({"id":" "})),
                ("GET exercise_templates", 2) => Status(401),
                ("POST exercise_templates", _) => Status(403),
                _ => return sent(ask),
            })
        },
    },
    Situation {
        name: "the answer of a new workout is lost, and it is there",
        setup: workout!("INSERT INTO activities(id,user_id,source,sport,created_at,updated_at) VALUES('#b2','me','manual','strength','@-9d','@-9d');
            INSERT INTO hevy_workout_exports(activity_id,user_id,status,hevy_workout_id,created_at,updated_at) VALUES('#b2','me','sent','taken','@-9d','@-9d');"),
        jobs: &[(FIRST, "")],
        answer: |ask| {
            let at = |id: &str, title: &str, start: &str, end: &str| {
                json!({"type":"updated","workout":{"id":id,"title":title,"start_time":format!("2026-01-02T{start}Z"),"end_time":format!("2026-01-02T{end}Z")}})
            };
            Some(match (ask.what, ask.page()) {
                ("POST workouts", _) => Moved("https://api.hevyapp.com/v1/elsewhere"),
                ("GET workouts/events", "1") => {
                    let mut old = at("made-before", "Morning", "10:00:00", "11:00:00");
                    old["workout"]["created_at"] = json!(ask.at("-11m"));
                    Data(json!({"page_count":2,"events":[{"type":"deleted","id":"deleted"},old,
                        at("taken", "Morning", "10:00:00", "11:00:00"),at("earlier", "Morning", "09:59:57", "11:00:00"),
                        at("longer", "Morning", "10:00:00", "11:00:03"),at("a-title", "Evening", "10:00:00", "11:00:00")]}))
                }
                ("GET workouts/events", "2") => {
                    Data(json!({"page_count":2,"workout_events":[at("z", " Morning ", "10:00:02", "10:59:58")]}))
                }
                _ => return None,
            })
        },
    },
    Situation {
        name: "the answer of a new workout is lost, and it is found with the next try",
        setup: workout!(),
        jobs: &[(FIRST, ""), (FIRST, ""), (FIRST, NOW)],
        answer: |ask| {
            let found = json!({"id":"late","title":"Morning","start_time":"2026-01-02T10:00:00Z","end_time":"2026-01-02T11:00:00Z"});
            let older = json!({"id":"older","title":"Morning","start_time":"2026-01-01T10:00:00Z","end_time":"2026-01-01T11:00:00Z"});
            Some(match (ask.what, ask.job) {
                ("POST workouts", _) => Status(502),
                // An installation without this list has all workouts, the newest first.
                ("GET workouts/events", 0) => Status(404),
                ("GET workouts", 0) => Data(json!({"page_count":9,"data":[older]})),
                ("GET workouts/events", _) => Data(json!({"events":[found]})),
                _ => return None,
            })
        },
    },
    Situation {
        name: "a workout that was edited since its answer was lost",
        setup: workout!("UPDATE hevy_workout_exports SET revision=2,posted_revision=1,posted_start='2026-01-02 10:00',posted_end='2026-01-02 11:00',
             posted_title='Before',post_attempted_at='@-1h',attempts=4,last_error='Hevy didn''t answer.';"),
        jobs: &[(FIRST, ""), (FIRST, NOW)],
        answer: |ask| {
            Some(match (ask.what, ask.job) {
                // Without knowing what is there, it is not sent again.
                ("GET workouts/events", 0) => Status(403),
                ("GET workouts/events", _) => Data(json!({"page_count":1,"events":[{"workout":{"id":"before","title":"Before",
                    "start_time":"2026-01-02T10:00:00Z","end_time":"2026-01-02T11:00:00Z"}}]})),
                ("PUT workouts/before", _) => Data(json!({})),
                _ => return None,
            })
        },
    },
    Situation {
        name: "a workout that Hevy refuses",
        setup: workout!(),
        jobs: &[
            (FIRST, ""),
            (FIRST, NOW),
            (FIRST, NOW),
            (FIRST, NOW),
            // An edit gives it three more.
            (
                FIRST,
                "UPDATE hevy_workout_exports SET revision=2,status='pending',permanent=false,attempts=0",
            ),
            (FIRST, NOW),
        ],
        answer: |ask| {
            Some(match (ask.what, ask.job) {
                ("POST workouts", 0) => Refused(401, json!({"error":"Invalid key"})),
                ("POST workouts", 1) => Status(400),
                ("POST workouts", 2) => Status(403),
                ("POST workouts", 4) => Meanwhile(
                    "UPDATE hevy_workout_exports SET revision=3",
                    json!({"workout":{}}),
                ),
                // Too many requests can have saved it, so it looks for it.
                ("POST workouts", _) => Status(429),
                ("GET workouts/events", _) => Data(json!({"events":[]})),
                _ => return None,
            })
        },
    },
    Situation {
        name: "no answer for the seventeenth time",
        setup: workout!("UPDATE hevy_workout_exports SET attempts=15;"),
        jobs: &[(FIRST, ""), (FIRST, NOW)],
        answer: |ask| match ask.what {
            "POST workouts" => Some(Broken),
            "GET workouts/events" => Some(Data(json!({"page_count":"many","events":"none"}))),
            _ => None,
        },
    },
    Situation {
        name: "a workout that is no longer at Hevy, and one with a name that is none",
        setup: workout!("UPDATE hevy_workout_exports SET hevy_workout_id='removed';
            INSERT INTO activities(id,user_id,source,sport,title,start_time,end_time,created_at,updated_at) SELECT '#b2',user_id,source,sport,' ',start_time,end_time,created_at,updated_at FROM activities;
            INSERT INTO activity_sets(id,activity_id,order_index,exercise_name) VALUES('#22','#b2',0,'Squat');
            INSERT INTO hevy_workout_exports(activity_id,user_id,hevy_workout_id,created_at,updated_at) VALUES('#b2','me','a/b','@-9d','@-9d');"),
        jobs: &[(FIRST, ""), (FIRST, NOW), (SECOND, "")],
        answer: |ask| (ask.what == "PUT workouts/removed").then_some(Status(404)),
    },
    Situation {
        name: "other kinds of sport",
        setup: workout!("DELETE FROM activity_sets; UPDATE activities SET sport='run',distance_m=5000;
            INSERT INTO exercises(id,user_id,source,external_id,name,tracking_type,created_at,updated_at) VALUES
             ('#d3','me','hevy','z-run','Running','duration','@-9d','@-9d'),('#d4','me','hevy','b-run','Running','distance_duration','@-9d','@-9d'),
             ('#d5','me','hevy','ride','cycling','distance_duration','@-9d','@-9d'),('#d6','me','hevy','walk','Walking','duration','@-9d','@-9d');"),
        jobs: &[
            (FIRST, ""),
            (FIRST, "UPDATE hevy_workout_exports SET revision=2,status='pending'; UPDATE activities SET distance_m=NULL"),
            (FIRST, "UPDATE hevy_workout_exports SET revision=3,status='pending'; UPDATE activities SET sport='ride'"),
            // There is none with a distance, no such exercise, and no such sport.
            (FIRST, "UPDATE hevy_workout_exports SET revision=4,status='pending'; UPDATE activities SET sport='walk',distance_m=10"),
            (FIRST, "UPDATE hevy_workout_exports SET revision=5,status='pending',permanent=false; UPDATE activities SET sport='hike'"),
            (FIRST, "UPDATE hevy_workout_exports SET revision=6,status='pending',permanent=false; UPDATE activities SET sport='other'"),
            (FIRST, "UPDATE hevy_workout_exports SET revision=7,status='pending',permanent=false; UPDATE activities SET sport='strength'"),
            (FIRST, "UPDATE hevy_workout_exports SET revision=8,status='pending',permanent=false; UPDATE activities SET end_time=NULL"),
        ],
        answer: |ask| match ask.what {
            "PUT workouts/sent" => Some(Data(Value::Null)),
            _ => sent(ask),
        },
    },
    Situation {
        name: "what is not sent",
        setup: workout!(),
        jobs: &[
            (HevyExport("{}"), ""),
            (HevyExport(r##"{"userId":"","activityId":""}"##), ""),
            (HevyExport(r##"{"userId":"me","activityId":"none"}"##), ""),
            (HevyExport(r##"{"userId":"me","activityId":"#b9"}"##), ""),
            (HevyExport(r##"{"userId":"other","activityId":"#b1"}"##), ""),
            (HevyExport(r##"{"userId":"other"}"##), ""),
            (FIRST, "UPDATE hevy_workout_exports SET next_attempt_at='@+1h'"),
            (HevyExport(r##"{"userId":"me"}"##), ""),
            (FIRST, "UPDATE hevy_workout_exports SET next_attempt_at=NULL,status='sending',claimed_at='@-1m'"),
            (HevyExport(r##"{"userId":"me"}"##), ""),
            (HevyExport(r##"{"userId":"me"}"##), "UPDATE hevy_workout_exports SET claimed_at='@-3m'"),
            (FIRST, r##"UPDATE integration_accounts SET settings='{"sendWorkouts":false}' WHERE id='#a1'"##),
            (FIRST, "UPDATE integration_accounts SET settings='{}' WHERE id='#a1'; UPDATE integration_sync_state SET cursor='{}' WHERE account_id='#a1'"),
            (FIRST, r##"UPDATE integration_sync_state SET cursor='{"exerciseTemplatesSyncedAt":"@-2h"}' WHERE account_id='#a1'; UPDATE integration_accounts SET status='error' WHERE id='#a1'"##),
            (FIRST, "UPDATE integration_accounts SET status='connected' WHERE id='#a1'; UPDATE integration_credentials SET access_token_enc='broken' WHERE account_id='#a1'"),
            (FIRST, "UPDATE hevy_workout_exports SET next_attempt_at=NULL; UPDATE activities SET status='deleted'"),
            (FIRST, "UPDATE hevy_workout_exports SET status='pending',permanent=false,hevy_workout_id='sent'"),
        ],
        answer: |_| None,
    },
    Situation {
        name: "what changes while it is sent",
        setup: unknown!(),
        jobs: &[
            (FIRST, ""),
            (FIRST, ""),
            (FIRST, ""),
        ],
        answer: |ask| {
            let none = json!({"page_count":1,"exercise_templates":[]});
            Some(match (ask.what, ask.job) {
                // An edit, which is the next one to be sent.
                ("GET exercise_templates", 0) => {
                    Meanwhile("UPDATE hevy_workout_exports SET revision=revision+1", none)
                }
                // Another worker takes it over, because this one is too slow.
                ("GET exercise_templates", 1) => Meanwhile(
                    "UPDATE hevy_workout_exports SET claim_token=gen_random_uuid()",
                    none,
                ),
                _ => return sent(ask),
            })
        },
    },
    Situation {
        name: "the key changes while it is sent",
        setup: unknown!(),
        jobs: &[(FIRST, "")],
        answer: |ask| {
            Some(match ask.what {
                "GET exercise_templates" => Meanwhile(
                    "UPDATE integration_credentials SET access_token_iv='new' WHERE account_id='#a1'",
                    json!({"page_count":1,"exercise_templates":[]}),
                ),
                _ => return None,
            })
        },
    },
    Situation {
        name: "saved workouts come to the queue",
        setup: workout!("INSERT INTO activities(id,user_id,source,sport,deleted_at,created_at,updated_at) VALUES('#b2','me','manual','strength','@-1h','@-9d','@-9d'),('#b3','me','manual','strength',NULL,'@-9d','@-9d');
            INSERT INTO hevy_workout_exports(activity_id,user_id,status,created_at,updated_at) VALUES('#b2','me','sent','@-9d','@-9d'),('#b3','me','pending','@-9d','@-9d');
            INSERT INTO kamille_api_fitness_effects(id,user_id,activity_id,action,status,created_at,expires_at,lease_until) VALUES
             ('#31','me','#b1','hevy','waiting','@-2m','@+10m',NULL),('#32','me','#b2','hevy','waiting','@-2m','@+10m',NULL),
             ('#33','me','#b3','hevy','running','@-1m','@+10m','@-10m');"),
        jobs: &[(Dispatch, "")],
        answer: |_| None,
    },
];

/// Hevy has no exercise that Kamille looks for, and takes the workout.
fn sent(ask: &Ask) -> Option<Reply> {
    Some(Data(match ask.what {
        "GET exercise_templates" => json!({"page_count":1,"exercise_templates":[]}),
        "POST workouts" => json!({"id":"sent"}),
        what if what.starts_with("PUT workouts/") => json!({}),
        _ => return None,
    }))
}
