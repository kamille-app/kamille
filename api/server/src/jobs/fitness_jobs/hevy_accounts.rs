//! An account at Hevy that a person connects, and what the exercises of a workout are linked to.
use super::{Data, ExerciseLinks, HevyAccount, Refused, Situation, Status};
use serde_json::json;

const ASKED: &str = "INSERT INTO kamille_api_fitness_effects(id,user_id,action,expires_at) VALUES(gen_random_uuid(),'me','link',now()+interval '15 minutes')";

pub(super) const SITUATIONS: &[Situation] = &[
    Situation {
        name: "connect for the first time",
        setup: "DELETE FROM integration_accounts WHERE id='#a1'",
        jobs: &[(HevyAccount, "link key"), (HevyAccount, "")],
        answer: |_| Some(Data(json!({"workouts":[]}))),
    },
    Situation {
        name: "connect again during a sync",
        setup: r##"UPDATE integration_accounts SET status='revoked',deleted_at='@-1h',last_error='Hevy sync failed' WHERE id='#a1';
            UPDATE integration_sync_state SET cursor='{"exerciseTemplatesSyncedAt":"@-2h"}';
            INSERT INTO integration_sync_runs(id,account_id,status,trigger,started_at,created_at,updated_at) VALUES('#11','#a1','running','scheduled','@-1m','@-1m','@-1m');
            INSERT INTO notifications(id,user_id,kind,dedupe_key,created_at) VALUES('#12','me','reconnectNeeded','reconnect:hevy','@-1h'),('#13','me','syncFailures','sync:hevy','@-1h')"##,
        jobs: &[(HevyAccount, "link key")],
        answer: |_| Some(Data(json!({"workouts":[]}))),
    },
    Situation {
        name: "keys that do not work",
        setup: "",
        jobs: &[
            (HevyAccount, "link refused"),
            (HevyAccount, "link forbidden"),
            (HevyAccount, "link busy"),
            (HevyAccount, "link down"),
            (HevyAccount, "link down-at-first"),
            (HevyAccount, "link "),
            (HevyAccount, "link two\nlines"),
            (HevyAccount, "link of-someone-else"),
            (HevyAccount, "link of-another-service"),
            (HevyAccount, "link too-old"),
        ],
        answer: |ask| {
            Some(match (ask.token, ask.before) {
                ("refused", _) => Refused(401, json!({})),
                ("forbidden", _) => Status(403),
                ("busy", _) => Status(429),
                ("down", _) | ("down-at-first", 0) => Status(503),
                ("down-at-first", _) => Data(json!({})),
                _ => return None,
            })
        },
    },
    Situation {
        name: "the person wants their workouts sent",
        setup: "",
        jobs: &[(HevyAccount, "drain")],
        answer: |_| None,
    },
    Situation {
        name: "what an exercise is linked to",
        setup: r##"UPDATE integration_sync_state SET cursor='{"exerciseTemplatesSyncedAt":"@-2h"}' WHERE account_id='#a1';
            INSERT INTO exercises(id,user_id,source,external_id,name,tracking_type,deleted_at,created_at,updated_at) VALUES
             ('#d1','me','hevy','mine','At Hevy','weight_reps',NULL,'@-9d','@-9d'),('#d2','me','custom','auto:own','Own','weight_reps',NULL,'@-9d','@-9d'),
             ('#d3','me','custom','twice-1','Twice','weight_reps',NULL,'@-9d','@-9d'),('#d4','me','hevy','twice-2','twice','weight_reps',NULL,'@-9d','@-9d'),
             ('#d5','me','custom','auto:removed','Removed','weight_reps','@-8d','@-9d','@-9d'),('#d6','other','custom','auto:theirs','Theirs','weight_reps',NULL,'@-9d','@-9d');
            INSERT INTO hevy_exercise_links(user_id,exercise_id,hevy_template_id,created_at,updated_at) VALUES('me','#d2','linked','@-9d','@-9d');
            INSERT INTO activities(id,user_id,provider_slug,external_id,source,sport,provider_data,created_at,updated_at) VALUES
             ('#b1','me','hevy','w','integration','strength','{"raw":{"exercises":[{"title":"Renamed","exercise_template_id":" mine "},{"title":"Linked name","exercise_template_id":"linked"},
               {"title":"Without","exercise_template_id":""},{"title":7,"exercise_template_id":"mine"}]}}','@-9d','@-9d'),
             ('#b2','me',NULL,NULL,'manual','strength','{}','@-9d','@-9d'),('#b3','other',NULL,NULL,'manual','strength','{}','@-9d','@-9d');
            INSERT INTO activity_sets(id,activity_id,order_index,exercise_name) VALUES
             ('#21','#b1',0,'RENAMED'),('#22','#b1',1,'Linked name'),('#23','#b1',2,'Without'),('#24','#b2',0,'own '),('#25','#b2',1,'Twice'),
             ('#26','#b2',2,'Removed'),('#27','#b2',3,'Theirs'),('#28','#b2',4,'Pull-Up'),('#29','#b2',5,' pull  up'),('#210','#b2',6,'New one'),
             ('#211','#b2',7,'new ONE'),('#212','#b2',8,' '),('#213','#b3',0,'New one');
            INSERT INTO fitness_routines(id,user_id,provider_slug,name,created_at,updated_at) VALUES('#41','me','hevy','Plan','@-9d','@-9d'),('#42','me',NULL,'Own plan','@-9d','@-9d');
            INSERT INTO fitness_routine_items(id,routine_id,day_index,order_index,exercise_name,exercise_template_id,created_at,updated_at) VALUES
             ('#51','#41',0,0,'Called so',' mine','@-9d','@-9d'),('#52','#41',0,1,'Plank','unknown','@-9d','@-9d'),('#53','#42',0,0,'Plank',NULL,'@-9d','@-9d')"##,
        jobs: &[
            (ExerciseLinks, ""),
            (ExerciseLinks, ASKED),
            (ExerciseLinks, ""),
            // All of them have one now.
            (ExerciseLinks, ASKED),
        ],
        answer: |_| None,
    },
    Situation {
        name: "nothing is linked before all exercises of Hevy are there",
        setup: "INSERT INTO activities(id,user_id,source,sport,created_at,updated_at) VALUES('#b1','me','manual','strength','@-9d','@-9d');
            INSERT INTO activity_sets(id,activity_id,order_index,exercise_name) VALUES('#21','#b1',0,'Plank')",
        jobs: &[
            (ExerciseLinks, ASKED),
            (
                ExerciseLinks,
                r##"UPDATE integration_sync_state SET cursor='{"exerciseTemplatesSyncedAt":"@-2h","exerciseTemplatesFailed":true}' WHERE account_id='#a1';
                    INSERT INTO kamille_api_fitness_effects(id,user_id,action,expires_at) VALUES(gen_random_uuid(),'me','link',now()+interval '15 minutes')"##,
            ),
            // Without the account there is nothing to wait for. A request ends after a while.
            (
                ExerciseLinks,
                "UPDATE integration_accounts SET status='revoked' WHERE id='#a1';
                 INSERT INTO kamille_api_fitness_effects(id,user_id,action,expires_at) VALUES(gen_random_uuid(),'me','link','@-1m')",
            ),
            (ExerciseLinks, ASKED),
        ],
        answer: |_| None,
    },
    Situation {
        name: "one link is refused, and then it is not",
        setup: r##"UPDATE integration_sync_state SET cursor='{"exerciseTemplatesSyncedAt":"@-2h"}' WHERE account_id='#a1';
            INSERT INTO activities(id,user_id,source,sport,created_at,updated_at) VALUES('#b1','me','manual','strength','@-9d','@-9d');
            INSERT INTO activity_sets(id,activity_id,order_index,exercise_name) VALUES('#21','#b1',0,'Plank'),('#22','#b1',1,'Refused');
            CREATE FUNCTION refuse_link() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'refused'; END $$;
            CREATE TRIGGER refuse_link BEFORE UPDATE ON activity_sets FOR EACH ROW WHEN (NEW.exercise_name='Refused') EXECUTE FUNCTION refuse_link()"##,
        jobs: &[
            (ExerciseLinks, ASKED),
            // That request is over.
            (ExerciseLinks, "DROP FUNCTION refuse_link CASCADE"),
            (ExerciseLinks, ASKED),
        ],
        answer: |_| None,
    },
    Situation {
        name: "the time for a request ran out",
        setup: r##"UPDATE integration_sync_state SET cursor='{"exerciseTemplatesSyncedAt":"@-2h"}' WHERE account_id='#a1';
            INSERT INTO activities(id,user_id,source,sport,created_at,updated_at) VALUES('#b1','me','manual','strength','@-9d','@-9d');
            INSERT INTO activity_sets(id,activity_id,order_index,exercise_name) VALUES('#21','#b1',0,'Plank');
            CREATE FUNCTION end_claim() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN NEW.lease_until:=now(); RETURN NEW; END $$;
            CREATE TRIGGER end_claim BEFORE UPDATE ON kamille_api_fitness_effects FOR EACH ROW WHEN (NEW.status='running') EXECUTE FUNCTION end_claim()"##,
        jobs: &[
            (ExerciseLinks, ASKED),
            (ExerciseLinks, "DROP FUNCTION end_claim CASCADE"),
            (ExerciseLinks, ASKED),
        ],
        answer: |_| None,
    },
];
