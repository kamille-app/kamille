//! Each way to renew the tokens of Strava, when the database fails. See `kept_tokens.rs`.
use super::{rehearsal::Fixture, *};
use crate::jobs::kept_tokens::{Fault, SHORT, Service, Situation, compare, key};
use Step::{Check, Later, Refresh, Short, Sync};
use kamille_platform::database::line::Cut;

#[derive(Clone, Copy, Debug)]
pub(super) enum Step {
    Sync,
    /// A sync that first looks whether the person has ended the access at Strava.
    Check,
    /// A sync that gets only the time of `SHORT`.
    Short,
    /// The person reads one workout anew, which gets the same time.
    Refresh,
    /// So many days pass.
    Later(i32),
}
const SITUATIONS: &[Situation<Step>] = &[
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
        name: "sync: only the answer of the save is lost",
        fault: Fault::Lost(Cut::After),
        steps: &[Sync, Sync],
    },
    Situation {
        name: "sync: another process has newer tokens",
        fault: Fault::Renewed,
        steps: &[Sync, Sync],
    },
    Situation {
        name: "sync: another process waits for the account",
        fault: Fault::Waiting,
        steps: &[Sync],
    },
    Situation {
        name: "sync: the database refuses the save at first",
        fault: Fault::Refusing,
        steps: &[Sync],
    },
    Situation {
        name: "sync: the stored token has no iv",
        fault: Fault::Nameless,
        steps: &[Sync],
    },
    Situation {
        name: "sync: the time of the run ends before the save works",
        fault: Fault::LostAndBusy,
        steps: &[Short, Later(1), Sync],
    },
    Situation {
        name: "one workout: the time of the job ends before the save works",
        fault: Fault::LostAndBusy,
        steps: &[Refresh, Sync],
    },
    // The tokens are lost here. Only a change in SQL could save them.
    Situation {
        name: "one workout: a sync uses the old tokens between two tries",
        fault: Fault::Overtaken,
        steps: &[Refresh, Sync],
    },
    Situation {
        name: "report: another process has the account",
        fault: Fault::Busy,
        steps: &[Check, Later(2), Check, Later(7), Check],
    },
    Situation {
        name: "report: only the answer of the save is lost",
        fault: Fault::Lost(Cut::After),
        steps: &[Check, Sync],
    },
    Situation {
        name: "report: another process has newer tokens",
        fault: Fault::Renewed,
        steps: &[Check, Sync],
    },
];

impl Service for Provider {
    type Step = Step;
    const SLUG: &'static str = "strava";
    const SITUATIONS: &'static [Situation<Step>] = SITUATIONS;
    const STORED: &'static str = include_str!("tokens.txt");
    const TOKENS: &'static str = "/oauth/token";
    const DATA: &'static str = "/api/v3/";
    const REFUSED: (u16, &'static str) = (
        400,
        r#"{"errors":[{"resource":"RefreshToken","field":"refresh_token","code":"invalid"}]}"#,
    );
    const LEFT: &'static str =
        "'reported',CASE WHEN a.settings?'stravaRevocationReported' THEN true END,
        'workouts',(SELECT count(*) FROM activities),
        'refreshed',(SELECT j.status FROM kamille_api_fitness_effects j)";

    const BESIDE: Option<Step> = Some(Sync);

    fn at(base: String) -> Self {
        Self {
            client: Client::builder().no_proxy().build().unwrap(),
            base,
            id: "test".into(),
            secret: "test".into(),
            key: key(),
        }
    }
    /// One workout.
    fn setup(steps: &[Step]) -> String {
        let mut sql = "WITH w AS (INSERT INTO activities(user_id,provider_slug,external_id,source,sport,start_time,created_at,updated_at)
           VALUES('me','strava','19','strava','run','2026-11-01 11:45',now(),now()) RETURNING id)
         INSERT INTO strava_activities(user_id,activity_id,provider_activity_id,visibility,sport_type,created_at,updated_at)
           SELECT 'me',id,'19','everyone','Run',now(),now() FROM w;".to_owned();
        if steps.iter().any(|step| matches!(step, Check)) {
            sql += "SELECT kamille_api_strava_report('7')";
        }
        sql
    }
    fn words(first: Step) -> &'static [&'static str] {
        match first {
            // A report has its save in one statement, and the other jobs have a transaction.
            Check => &["works"],
            _ => &["renew", "COMMIT"],
        }
    }
    fn data(path: &str, _: &str) -> Option<Value> {
        Some(match path {
            "athlete" => json!({"id":7}),
            "athlete/activities" => json!([]),
            "activities/19" => {
                json!({"id":19,"name":"Run","start_date":"2026-11-01T11:45:00Z","elapsed_time":3600,
                    "type":"Run","sport_type":"Run","visibility":"everyone"})
            }
            _ => return None,
        })
    }
    async fn step(&self, db: &PgPool, owner: &PgPool, step: Step) -> Value {
        match step {
            Sync | Check | Short => {
                let time = if matches!(step, Short) { SHORT } else { RUN };
                let result = run(db, &Fixture, self, time).await;
                result.unwrap_or_else(|error| json!(format!("{error:?}")))
            }
            Refresh => {
                sqlx::query(
                "INSERT INTO kamille_api_fitness_effects(id,user_id,activity_id,action,expires_at)
                 SELECT gen_random_uuid(),'me',id,'strava',now()+interval '1 minute' FROM activities",
            )
            .execute(owner)
            .await
            .unwrap();
                let claim = claim_refresh(db).await.unwrap().unwrap();
                let end = refresh_claimed(db, &Fixture, Some(self), claim, SHORT).await;
                end.unwrap();
                Value::Null
            }
            Later(days) => {
                sqlx::query(
                "WITH r AS (UPDATE integration_sync_runs SET started_at=started_at-make_interval(days=>$1))
                 UPDATE integration_accounts SET settings=settings||(SELECT coalesce(jsonb_object_agg(key,value::timestamptz-make_interval(days=>$1)),'{}')
                   FROM jsonb_each_text(settings) WHERE key LIKE 'stravaRevocation%')",
            )
            .bind(days)
            .execute(owner)
            .await
            .unwrap();
                Value::Null
            }
        }
    }
}

#[tokio::test]
#[ignore = "needs the database of scripts/queue-maintenance.sh"]
async fn strava_keeps_renewed_tokens() {
    compare::<Provider>().await;
}
