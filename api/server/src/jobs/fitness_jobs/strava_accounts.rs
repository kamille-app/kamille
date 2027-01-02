//! An account at Strava that a person connects, disconnects, or has ended at Strava itself.
use super::{
    Data, Refused, Situation, Status, StravaAccount, StravaPoll, StravaRefresh, StravaRequest, Used,
};
use serde_json::{Value, json};

/// One workout with a picture, and a sync that runs.
macro_rules! full {
    ($($more:literal),*) => {
        concat!(
            r##"UPDATE integration_sync_state SET cursor='{"through":"@-2h"}',last_status='ok' WHERE account_id='#a2';
            INSERT INTO activities(id,user_id,provider_slug,external_id,source,sport,title,start_time,created_at,updated_at) VALUES
             ('#b1','me','strava','19','integration','run','Run','@-1d','@-1d','@-1d'),('#b2','me',NULL,NULL,'manual','run','Own','@-1d','@-1d','@-1d'),
             ('#b3','other','strava','20','integration','run','Of another person','@-1d','@-1d','@-1d');
            INSERT INTO strava_activities(id,user_id,activity_id,provider_activity_id,visibility,sport_type,created_at,updated_at) VALUES('#61','me','#b1','19','everyone','Run','@-1d','@-1d');
            INSERT INTO storage_files(id,user_id,bucket,region,key,folder,filename,extension,content_type,size_bytes,is_public,source,status,s3_uri,http_url,created_at,updated_at)
             VALUES('#71','me','test','here','one-key','old','strava-19-1.jpg','jpg','image/jpeg',3,false,'integration','verified','s3://test/one-key','https://pictures.example.test/one-key','@-1d','@-1d');
            INSERT INTO storage_file_variants(id,file_id,variant,bucket,region,key,content_type,size_bytes,s3_uri,http_url,created_at,updated_at)
             VALUES('#72','#71','small','test','here','one-key.small.webp','image/webp',3,'s3://test/one-key.small.webp','https://pictures.example.test/one-key.small.webp','@-1d','@-1d');
            INSERT INTO strava_activity_photos(id,user_id,provider_activity_id,file_id,created_at,updated_at) VALUES('#81','me','19','#71','@-1d','@-1d');
            INSERT INTO strava_activity_comments(id,user_id,provider_activity_id,comment_id,text,inserted_at,updated_at) VALUES('#91','me','19','5','Hi','@-1d','@-1d');
            INSERT INTO strava_activity_kudos(id,user_id,provider_activity_id,athlete_id,created_at,updated_at) VALUES('#92','me','19','4','@-1d','@-1d');
            INSERT INTO notifications(id,user_id,kind,data,dedupe_key,created_at) VALUES('#12','me','reconnectNeeded','{"provider":"strava"}','reconnect:strava','@-1h'),
             ('#13','me','likes','{"activityId":"b0000000-0000-4000-8000-000000000001"}',NULL,'@-1h'),('#14','me','likes','{"activityId":"b0000000-0000-4000-8000-000000000002"}',NULL,'@-1h');
            INSERT INTO integration_sync_runs(id,account_id,status,trigger,started_at,created_at,updated_at) VALUES('#11','#a2','running','scheduled','@-1m','@-1m','@-1m');
            INSERT INTO kamille_api_sync_jobs(account_id,generation,reason,requested_at,available_at) VALUES('#a2','#15','manual','@-1m','@-1m');"##,
            $($more),*
        )
    };
}
/// Strava has said that the person ended the access there.
macro_rules! reported {
    ($at:literal) => {
        concat!(
            r##"UPDATE integration_accounts SET settings='{"stravaRevocationReported":"##, $at,
            r##"}' WHERE id='#a2';
            UPDATE integration_sync_state SET last_status='ok',cursor='{"through":"@-2h","older":null,"lateAt":"@-2h","details":{}}' WHERE account_id='#a2';
            INSERT INTO activities(id,user_id,provider_slug,external_id,source,sport,title,start_time,created_at,updated_at)
             VALUES('#b1','me','strava','19','integration','run','Run','@-1d','@-1d','@-1d');
            INSERT INTO strava_activities(id,user_id,activity_id,provider_activity_id,visibility,sport_type,created_at,updated_at) VALUES('#61','me','#b1','19','everyone','Run','@-1d','@-1d')"##
        )
    };
}
const NO_LONGER: &str =
    r#"{"errors":[{"resource":"Athlete","field":"access_token","code":"Invalid"}]}"#;
const EXPIRED: &str = "UPDATE integration_credentials SET expires_at='@+4m' WHERE account_id='#a2'";

fn tokens(name: &str, athlete: Value) -> super::Reply {
    Data(
        json!({"access_token":name,"refresh_token":format!("{name}-refresh"),"expires_in":21600,"athlete":{"id":athlete}}),
    )
}

pub(super) const SITUATIONS: &[Situation] = &[
    Situation {
        name: "connect for the first time",
        setup: "DELETE FROM integration_accounts WHERE id='#a2'",
        jobs: &[(StravaAccount, "link code"), (StravaAccount, "")],
        answer: |_| Some(tokens("new", json!(7))),
    },
    Situation {
        name: "connect the same account again",
        setup: full!(r##"UPDATE integration_accounts SET status='error',last_error='Reconnect Strava',last_synced_at='@-2h',
             settings='{"stravaRevocationReported":"true","stravaRevocationWarned":"@-1d","other":1}' WHERE id='#a2'"##),
        jobs: &[(StravaAccount, "link code")],
        answer: |_| Some(tokens("new", json!(7))),
    },
    Situation {
        name: "connect another account, and the access to the old one ends",
        setup: full!("UPDATE integration_accounts SET last_synced_at='@-2h' WHERE id='#a2'"),
        jobs: &[(StravaAccount, "link code")],
        answer: |ask| {
            Some(match ask.what {
                "POST oauth/token" => tokens("new", json!(9)),
                _ => Data(json!({"access_token":"first"})),
            })
        },
    },
    Situation {
        name: "an account that another person has",
        setup: full!("UPDATE integration_accounts SET status='connected' WHERE id='#a102'"),
        jobs: &[
            (StravaAccount, "link code"),
            (StravaAccount, "link code"),
        ],
        answer: |_| Some(tokens("new", json!(8))),
    },
    Situation {
        name: "sign in with the account of another person, who has the same one",
        setup: "UPDATE integration_accounts SET external_account_id='7',status='error' WHERE id='#a102'",
        jobs: &[(StravaAccount, "link code"), (StravaAccount, "unlink")],
        answer: |_| Some(tokens("new", json!(7))),
    },
    Situation {
        name: "codes that do not work",
        setup: full!(),
        jobs: &[
            (StravaAccount, "link code"),
            (StravaAccount, "link code"),
            (StravaAccount, "link code"),
            (StravaAccount, "link code"),
            (StravaAccount, "link "),
            (StravaAccount, "link two\nlines"),
            (StravaAccount, "link of-someone-else"),
            (StravaAccount, "link of-another-service"),
            (StravaAccount, "link too-old"),
        ],
        answer: |ask| {
            Some(match ask.job {
                0 => Status(400),
                1 => tokens("new", json!(0)),
                2 => tokens("new", Value::Null),
                3 => Data(json!({"access_token":"new","athlete":{"id":7}})),
                _ => return None,
            })
        },
    },
    Situation {
        name: "disconnect",
        setup: full!(),
        jobs: &[(StravaAccount, "unlink"), (StravaAccount, "unlink")],
        answer: |ask| (ask.what == "POST oauth/deauthorize").then(|| Data(json!({}))),
    },
    Situation {
        name: "disconnect after the access ended",
        setup: full!("UPDATE integration_credentials SET expires_at='@+4m' WHERE account_id='#a2'"),
        jobs: &[(StravaAccount, "unlink")],
        answer: |ask| {
            Some(match ask.what {
                "POST oauth/token" => tokens("last", json!(7)),
                _ => Status(500),
            })
        },
    },
    Situation {
        name: "disconnect while it is being erased, and without tokens",
        setup: full!(r##"UPDATE integration_accounts SET status='revoked',settings='{"stravaErasurePending":"true"}' WHERE id='#a2';
            DELETE FROM integration_credentials WHERE account_id='#a2'"##),
        jobs: &[(StravaAccount, "unlink")],
        answer: |_| None,
    },
    Situation {
        name: "connect while it is being erased",
        setup: full!(r##"UPDATE integration_accounts SET status='revoked',settings='{"stravaErasurePending":"true"}' WHERE id='#a2'"##),
        jobs: &[(StravaAccount, "link code")],
        answer: |_| Some(tokens("new", json!(7))),
    },
    Situation {
        name: "Strava says that the access ended, and it did not",
        setup: reported!(r#""@-1h""#),
        jobs: &[
            (StravaPoll, "UPDATE integration_accounts SET last_error='Reconnect Strava' WHERE id='#a2';
                INSERT INTO notifications(id,user_id,kind,dedupe_key,created_at) VALUES('#12','me','reconnectNeeded','reconnect:strava','@-1h')"),
            // The same with a token that it renews for that.
            (StravaPoll, r##"UPDATE integration_accounts SET status='error',settings='{"stravaRevocationReported":"@-1h"}' WHERE id='#a2';
                UPDATE integration_credentials SET expires_at='@+4m' WHERE account_id='#a2'"##),
        ],
        answer: |ask| {
            Some(match ask.what {
                "GET athlete" => Data(json!({"id":7})),
                "POST oauth/token" => tokens("second", json!(7)),
                _ => Data(json!([])),
            })
        },
    },
    Situation {
        name: "Strava says that the access ended, and it did",
        setup: reported!(r#""@-1h""#),
        jobs: &[
            // The person has signed in for somebody else a while ago, so it waits.
            (StravaPoll, r#"UPDATE integration_accounts SET status='error',settings=settings||'{"stravaSignInElsewhereAt":"@-6h"}' WHERE id='#a2'"#),
            (StravaPoll, r#"UPDATE integration_accounts SET settings=settings||'{"stravaSignInElsewhereAt":"@-8h"}' WHERE id='#a2'"#),
            (StravaPoll, ""),
        ],
        answer: |ask| (ask.what == "GET athlete").then(|| Refused(401, serde_json::from_str(NO_LONGER).unwrap())),
    },
    Situation {
        name: "answers that do not say whether the access ended",
        setup: "UPDATE integration_accounts SET status='error',settings='{\"stravaRevocationReported\":\"@-1h\"}' WHERE id='#a2'",
        jobs: &[
            (StravaPoll, ""),
            (StravaPoll, ""),
            (StravaPoll, ""),
            (StravaPoll, ""),
            (StravaPoll, EXPIRED),
        ],
        answer: |ask| {
            let mut ours: Value = serde_json::from_str(NO_LONGER).unwrap();
            ours["errors"].as_array_mut().unwrap().push(json!({"resource":"Application"}));
            Some(match ask.job {
                0 => Refused(401, ours),
                1 => Refused(401, json!({"message":"Authorization Error"})),
                2 => Status(403),
                3 => Used("200,20", Box::new(Status(429))),
                _ => Status(500),
            })
        },
    },
    Situation {
        name: "the access cannot be renewed, which the person learns a week before all is erased",
        setup: reported!(r#""@-23h""#),
        jobs: &[
            (StravaPoll, "UPDATE integration_accounts SET status='error' WHERE id='#a2'; UPDATE integration_credentials SET expires_at='@+4m' WHERE account_id='#a2'"),
            (StravaPoll, r#"UPDATE integration_accounts SET settings=settings||'{"stravaRevocationReported":"@-25h"}' WHERE id='#a2'"#),
            (StravaPoll, ""),
            (StravaPoll, r#"UPDATE integration_accounts SET settings=settings||'{"stravaRevocationWarned":"@-5d"}' WHERE id='#a2'"#),
            (StravaPoll, r#"UPDATE integration_accounts SET settings=settings||'{"stravaRevocationWarned":"@-7d"}' WHERE id='#a2'"#),
        ],
        answer: |_| Some(Refused(400, json!({"errors":[{"resource":"RefreshToken","field":"refresh_token","code":"invalid"}]}))),
    },
    Situation {
        name: "an erasure that stopped goes on",
        setup: full!(r##"UPDATE integration_accounts SET status='revoked',settings='{"stravaErasurePending":"true"}',updated_at='@-9m' WHERE id='#a2'"##),
        jobs: &[
            (StravaPoll, ""),
            (StravaPoll, "UPDATE integration_accounts SET updated_at='@-11m' WHERE id='#a2'"),
        ],
        answer: |_| None,
    },
];

/// What the jobs do on an installation that is not registered at Strava.
pub(super) const NOT_SET_UP: &[Situation] = &[Situation {
    name: "no credentials of the service",
    setup: full!("DELETE FROM integration_sync_runs"),
    jobs: &[
        (StravaPoll, ""),
        (StravaRequest, ""),
        (
            StravaRefresh,
            "INSERT INTO kamille_api_fitness_effects(id,user_id,activity_id,action,expires_at) VALUES(gen_random_uuid(),'me','#b1','strava',now()+interval '1 minute')",
        ),
        (StravaAccount, "link code"),
        // Nobody can tell Strava, but what it gave is erased.
        (StravaAccount, "unlink"),
    ],
    answer: |_| None,
}];
