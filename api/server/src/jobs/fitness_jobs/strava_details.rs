//! What belongs to one workout of Strava: its way, its pictures, the comments and who liked it.
use super::{
    Ask, Broken, Data, Meanwhile, Reply, Situation, Status, StravaPoll, StravaRefresh, Used,
};
use serde_json::{Value, json};

/// A workout of yesterday that is only on the list so far.
const LISTED: &str = r##"UPDATE integration_sync_state SET last_status='ok',cursor='{"through":"@-2h","older":null,"lateAt":"@-2h","details":{}}' WHERE account_id='#a2';
    INSERT INTO activities(id,user_id,provider_slug,external_id,source,sport,title,start_time,end_time,created_at,updated_at)
     VALUES('#b1','me','strava','19','integration','run','Run','@-1d','@-23h','@-1d','@-1d')"##;
/// The person wants it read anew.
const ASKED: &str = "INSERT INTO kamille_api_fitness_effects(id,user_id,activity_id,action,expires_at) VALUES(gen_random_uuid(),'me','#b1','strava',now()+interval '1 minute')";
/// It has one picture, one comment and one person who liked it, as of an earlier sync.
macro_rules! known {
    ($($more:literal),*) => {
        concat!(
            r##"UPDATE integration_sync_state SET last_status='ok',cursor='{"through":"@-2h","older":null,"lateAt":"@-2h","details":{"19":{"tries":2,"triedAt":"@-1d"}}}' WHERE account_id='#a2';
            INSERT INTO activities(id,user_id,provider_slug,external_id,source,sport,title,start_time,end_time,created_at,updated_at)
             VALUES('#b1','me','strava','19','integration','run','Run','@-1d','@-23h','@-1d','@-1d');
            INSERT INTO strava_activities(id,user_id,activity_id,provider_activity_id,visibility,sport_type,detail_json,created_at,updated_at)
             VALUES('#61','me','#b1','19','everyone','Run','{"streams":{"altitude":{"data":[1,2]}}}','@-1d','@-1d');
            INSERT INTO storage_files(id,user_id,bucket,region,key,folder,filename,extension,content_type,size_bytes,is_public,source,status,s3_uri,http_url,created_at,updated_at) VALUES
             ('#71','me','test','here','old-key','old','strava-19-1.jpg','jpg','image/jpeg',3,false,'integration','verified','s3://test/old-key','https://pictures.example.test/old-key','@-1d','@-1d'),
             ('#72','me','test','here','gone-key','old','strava-19-gone.jpg','jpg','image/jpeg',3,false,'integration','verified','s3://test/gone-key','https://pictures.example.test/gone-key','@-1d','@-1d');
            INSERT INTO strava_activity_photos(id,user_id,provider_activity_id,file_id,order_index,created_at,updated_at) VALUES
             ('#81','me','19','#71',0,'@-1d','@-1d'),('#82','me','19','#72',1,'@-1d','@-1d');
            INSERT INTO strava_activity_comments(id,user_id,provider_activity_id,comment_id,text,inserted_at,updated_at) VALUES('#91','me','19','5','Old','@-1d','@-1d');
            INSERT INTO strava_activity_kudos(id,user_id,provider_activity_id,athlete_id,created_at,updated_at) VALUES('#92','me','19','4','@-1d','@-1d');"##,
            $($more),*
        )
    };
}

pub(super) const SITUATIONS: &[Situation] = &[
    Situation {
        name: "everything that belongs to a workout",
        setup: LISTED,
        jobs: &[(StravaPoll, ""), (StravaPoll, "")],
        answer: full,
    },
    Situation {
        name: "parts are missing, and come with the next sync",
        setup: LISTED,
        jobs: &[(StravaPoll, ""), (StravaPoll, ""), (StravaPoll, "")],
        answer: |ask| {
            Some(match (ask.what, ask.job) {
                ("GET activities/19/streams", 0 | 1) => Status(500),
                ("GET activities/19/photos", 0) => Data(json!([
                    {"unique_id":"gone","urls":{"2048":"https://pictures.example.test/gone"}},
                    {"unique_id":"a/b","urls":{"2048":"https://pictures.example.test/b"}},
                    {"unique_id":"without","urls":{"2048":"http://pictures.example.test/c"}},
                    {"unique_id":"broken","urls":{"2048":"https://pictures.example.test/broken"}}])),
                // One of them belongs to another workout.
                ("GET activities/19/comments", 0) => Data(json!([{"id":1,"text":"Hi"},{"id":2,"text":"No","activity_id":20}])),
                ("GET activities/19/kudos", 0) => Broken,
                _ => return full(ask),
            })
        },
    },
    Situation {
        name: "no details at all, until nobody asks any more",
        setup: LISTED,
        jobs: &[
            (StravaPoll, ""),
            (StravaPoll, ""),
            (StravaPoll, ""),
            (StravaPoll, ""),
            // Four times, then only after a week, and never after the eighth time.
            (StravaPoll, r##"UPDATE integration_sync_state SET cursor=jsonb_set(cursor,'{details,19,tries}','5') WHERE account_id='#a2'"##),
            (StravaPoll, r##"UPDATE integration_sync_state SET cursor=jsonb_set(cursor,'{details,19}','{"tries":5,"triedAt":"@-8d"}') WHERE account_id='#a2'"##),
            (StravaPoll, r##"UPDATE integration_sync_state SET cursor=jsonb_set(cursor,'{details,19}','{"tries":8,"triedAt":"@-8d"}') WHERE account_id='#a2'"##),
        ],
        answer: |ask| {
            Some(match (ask.what, ask.job) {
                ("GET athlete/activities", _) => Data(json!([])),
                (_, 0) => Status(404),
                (_, 1) => Status(500),
                // Another workout than the one that it wanted.
                (_, 2) => Data(workout(ask, 20)),
                (_, 3) => Status(401),
                _ => Status(403),
            })
            .map(|reply| match ask.what {
                "POST oauth/token" => Status(500),
                _ => reply,
            })
        },
    },
    Situation {
        name: "three in a row without an answer end the details of this sync",
        setup: r##"UPDATE integration_sync_state SET cursor='{"through":"@-2h","older":null,"lateAt":"@-2h","details":{},"isCatchingUp":true}' WHERE account_id='#a2';
            INSERT INTO activities(id,user_id,provider_slug,external_id,source,sport,title,start_time,created_at,updated_at)
             SELECT ('b0000000-0000-4000-8000-00000000000'||n)::uuid,'me','strava',n::text,'integration','run','Run '||n,'@-1d'::timestamp-n*interval '1 hour','@-1d','@-1d' FROM generate_series(1,6) n"##,
        jobs: &[(StravaPoll, ""), (StravaPoll, "")],
        answer: |ask| {
            Some(match (ask.what, ask.job) {
                ("GET athlete/activities", _) => Data(json!([])),
                // One that is not for everyone is an answer, too.
                ("GET activities/2", 0) => Status(404),
                (_, 0) => Status(500),
                ("GET activities/3", _) => Status(500),
                (what, _) => {
                    let id = what.strip_prefix("GET activities/")?.parse().ok()?;
                    Data(workout(ask, id))
                }
            })
        },
    },
    Situation {
        name: "too many requests in the middle of a workout",
        setup: LISTED,
        jobs: &[(StravaPoll, ""), (StravaPoll, ""), (StravaPoll, ""), (StravaPoll, "")],
        answer: |ask| {
            let part = ["streams", "photos", "comments", "kudos"][ask.job];
            if ask.what == format!("GET activities/19/{part}") {
                return Some(Used("200,20", Box::new(Status(429))));
            }
            full(ask)
        },
    },
    Situation {
        name: "a workout that is deleted while it is read",
        setup: LISTED,
        jobs: &[(StravaPoll, "")],
        answer: |ask| match ask.what {
            "GET activities/19/photos" => Some(Meanwhile(
                "UPDATE activities SET status='deleted',deleted_at=now() WHERE id='#b1'",
                json!([{"unique_id":"one","urls":{"2048":"https://pictures.example.test/one"}}]),
            )),
            _ => full(ask),
        },
    },
    Situation {
        name: "one workout anew",
        setup: known!(),
        jobs: &[
            (StravaRefresh, ASKED),
            (StravaRefresh, ""),
            // Nobody likes it any more, and there are no comments.
            (StravaRefresh, ASKED),
        ],
        answer: |ask| match ask.job {
            0 => full(ask),
            _ => (ask.what == "GET activities/19").then(|| Data(workout(ask, 19))),
        },
    },
    Situation {
        name: "one workout anew, of which parts are missing",
        setup: known!(),
        jobs: &[(StravaRefresh, ASKED), (StravaRefresh, ASKED), (StravaRefresh, ASKED)],
        answer: |ask| {
            Some(match (ask.what, ask.job) {
                // What is missing does not take away what is there.
                ("GET activities/19", _) => return full(ask),
                (_, 0) => Status(429),
                ("GET activities/19/photos", 1) => Data(json!([{"id":1},{"id":"7","urls":{"2048":"https://pictures.example.test/gone"}}])),
                ("GET activities/19/streams", 1) => Data(json!({"distance":{"data":[1,2]}})),
                ("GET activities/19/photos", _) => Data(json!({"message":"none"})),
                _ => return full(ask),
            })
        },
    },
    Situation {
        name: "one workout anew, without an answer",
        setup: r##"UPDATE integration_sync_state SET cursor=NULL WHERE account_id='#a2';
            INSERT INTO activities(id,user_id,provider_slug,external_id,source,sport,title,start_time,end_time,created_at,updated_at)
             VALUES('#b1','me','strava','19','integration','run','Run','@-1d','@-23h','@-1d','@-1d')"##,
        jobs: &[
            (StravaRefresh, ASKED),
            (StravaRefresh, ASKED),
            (
                StravaRefresh,
                "UPDATE integration_credentials SET expires_at='@-1h' WHERE account_id='#a2';
                 INSERT INTO kamille_api_fitness_effects(id,user_id,activity_id,action,expires_at) VALUES(gen_random_uuid(),'me','#b1','strava',now()+interval '1 minute')",
            ),
        ],
        answer: |ask| {
            Some(match (ask.what, ask.job) {
                ("POST oauth/token", _) => Data(json!({"access_token":"second","refresh_token":"second-refresh","expires_in":21600})),
                (_, 0) => Status(429),
                (_, 1) => Status(404),
                ("GET activities/19", _) => Data(workout(ask, 19)),
                _ => return None,
            })
        },
    },
    Situation {
        name: "one workout anew that is not there, or not any more",
        setup: known!("INSERT INTO activities(id,user_id,source,sport,created_at,updated_at) VALUES('#b2','me','manual','run','@-1d','@-1d');
            INSERT INTO kamille_api_fitness_effects(id,user_id,activity_id,action,status,created_at,expires_at) VALUES('#31','me','#b1','strava','done','@-17m','@-2m');"),
        jobs: &[
            (StravaRefresh, "INSERT INTO kamille_api_fitness_effects(id,user_id,activity_id,action,expires_at) VALUES(gen_random_uuid(),'me','#b2','strava',now()+interval '1 minute')"),
            (StravaRefresh, "INSERT INTO kamille_api_fitness_effects(id,user_id,activity_id,action,created_at,expires_at) VALUES('#32','me','#b1','strava','@-2m','@-1m')"),
            (StravaRefresh, "UPDATE integration_accounts SET status='error' WHERE id='#a2';
                INSERT INTO kamille_api_fitness_effects(id,user_id,activity_id,action,expires_at) VALUES(gen_random_uuid(),'me','#b1','strava',now()+interval '1 minute')"),
            // The connection changes while it is read.
            (StravaRefresh, "UPDATE integration_accounts SET status='connected' WHERE id='#a2';
                INSERT INTO kamille_api_fitness_effects(id,user_id,activity_id,action,expires_at) VALUES(gen_random_uuid(),'me','#b1','strava',now()+interval '1 minute')"),
        ],
        answer: |ask| Some(Meanwhile("UPDATE integration_credentials SET id='#c5' WHERE account_id='#a2'", workout(ask, 19))),
    },
    Situation {
        name: "who may see a workout",
        setup: r##"UPDATE integration_sync_state SET cursor='{"through":"@-2h","older":null,"lateAt":"@-2h","details":{}}' WHERE account_id='#a2';
            INSERT INTO activities(id,user_id,provider_slug,external_id,source,sport,title,visibility,hidden_by_admin_at,start_time,created_at,updated_at)
             SELECT ('b0000000-0000-4000-8000-00000000000'||n)::uuid,'me','strava',n::text,'integration','run','Run '||n,CASE n WHEN 5 THEN 'private' ELSE 'followers' END,
              CASE n WHEN 5 THEN '@-1h'::timestamp END,'@-1d'::timestamp-n*interval '1 hour','@-1d','@-1d' FROM generate_series(1,5) n"##,
        jobs: &[(StravaPoll, "")],
        answer: |ask| {
            if ask.what == "GET athlete/activities" {
                return Some(Data(json!([])));
            }
            let id: u64 = ask.what.strip_prefix("GET activities/")?.parse().ok()?;
            let mut workout = workout(ask, id);
            match id {
                1 => workout["visibility"] = json!("only_me"),
                2 => workout["visibility"] = json!("followers_only"),
                3 => workout["private"] = json!(true),
                4 => workout["visibility"] = json!(""),
                _ => workout["visibility"] = json!("everyone"),
            }
            Some(Data(workout))
        },
    },
];

/// A workout in a hall, with nothing else to read.
fn workout(ask: &Ask, id: u64) -> Value {
    json!({"id":id,"name":"Long run","start_date":ask.at("-1d"),"elapsed_time":3600,"moving_time":3000,"distance":5000,
        "type":"Run","sport_type":"Run","trainer":true,"start_latlng":[1.5,2.5],"calories":0,"average_heartrate":140.4,"max_heartrate":170.5})
}

fn full(ask: &Ask) -> Option<Reply> {
    Some(Data(match ask.what {
        "GET athlete/activities" => json!([]),
        "GET activities/19" => {
            let mut workout = workout(ask, 19);
            let more = json!({"trainer":false,"visibility":"everyone","calories":500.5,"map":{"polyline":"long","summary_polyline":"line"},
                "photo_count":0,"total_photo_count":2,"comment_count":2,"kudos_count":4});
            workout
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            workout
        }
        "GET activities/19/streams" => {
            json!([{"type":"altitude","data":[1,2,3]},{"type":"distance","data":[0,"5"]},{"type":"time","data":[1,2]}])
        }
        "GET activities/19/photos" => json!([
            {"id":1,"unique_id":"one","urls":{"100":"https://pictures.example.test/small","2048":" https://pictures.example.test/large "}},
            {"id":"012","unique_id":"two-2","urls":{"5000":"ftp://pictures.example.test/two","600":"https://pictures.example.test/two"}}]),
        "GET activities/19/comments" => {
            json!([{"id":5,"activity_id":19,"text":"New","athlete":{"id":4},"created_at":"2026-01-02T10:00:00Z"},
            {"id":6,"text":"Without a person"}])
        }
        "GET activities/19/kudos" => {
            json!([{"id":4,"firstname":"Known"},{"firstname":"Ann","lastname":" B. "},{"resource_state":2},{}])
        }
        _ => return None,
    }))
}
