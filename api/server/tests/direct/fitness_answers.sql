-- Accounts for fitness_answers.rs and fitness_tools_answers.rs: one with everything, a friend
-- of it with other units, one with nothing, one whose connections ended and that has no time
-- zone, one whose workouts lie around today, and one whose workouts lie in the last weeks.
-- No other test uses or changes them.
--
-- Every id is KIND7a10000-0000-4000-8000-NUMBER: a workout (a), an exercise (e), a routine (b),
-- a file (f) and what Strava sent (5). The numbers from 101 belong to the friend, those from
-- 301 to the one whose connections ended, and those from 401 and 501 to the last two.
SET timezone='UTC';
CREATE TEMP TABLE people(n int,id text,zone text,weight text,distance text,elevation text,rest int);
INSERT INTO people VALUES (1,'fit-full','America/New_York','kg','km','m',90),(2,'fit-friend','Europe/Oslo','lbs','mi','ft',NULL),
 (3,'fit-empty',NULL,NULL,NULL,NULL,NULL),(4,'fit-ended',NULL,'kg',NULL,NULL,45),
-- The last two live where their day has begun and does not end for two hours.
 (5,'fit-today',CASE WHEN extract(hour FROM now())<10 THEN 'Etc/GMT+12' ELSE 'Etc/GMT-14' END,NULL,NULL,NULL,NULL);
INSERT INTO people SELECT 6,'fit-weeks',zone,NULL,NULL,NULL,NULL FROM people WHERE n=5;
INSERT INTO public."user"(id,name,username,email,email_verified,created_at,updated_at)
SELECT id,'Name of '||id,id,id||'@example.test',true,now(),now() FROM people;
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT p.id,p.id,p.id,'credential',a.password,now(),now() FROM people p CROSS JOIN public.account a WHERE a.id='auth-parity';
INSERT INTO public.follows(follower_id,followed_id,created_at,updated_at)
VALUES ('fit-full','fit-friend',now(),now()),('fit-friend','fit-full',now(),now());
INSERT INTO public.user_preferences(user_id,preferences,fitness_weight_unit,fitness_distance_unit,fitness_elevation_unit,fitness_rest_seconds,created_at,updated_at)
SELECT id,CASE WHEN zone IS NULL THEN '{}' ELSE jsonb_build_object('timezone',zone) END,weight,distance,elevation,rest,'2026-01-01','2026-01-01' FROM people WHERE n<>3;
CREATE FUNCTION pg_temp.ref(kind text,n int) RETURNS uuid LANGUAGE sql IMMUTABLE AS $$SELECT (kind||'7a10000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid$$;

INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
VALUES ('hevy','Hevy','fitness','api_key',now(),now()),('strava','Strava','fitness','oauth',now(),now()),('whoop','WHOOP','health','oauth',now(),now()) ON CONFLICT (slug) DO NOTHING;
INSERT INTO public.integration_accounts(user_id,provider_slug,external_account_id,status,settings,last_synced_at,created_at,updated_at) VALUES
 ('fit-full','hevy','fit-hevy','connected','{"sendWorkouts":true}','2026-03-20 08:00',now(),now()),
 ('fit-full','strava','fit-strava','connected','{}','2026-03-20 09:00',now(),now()),
 ('fit-full','whoop','fit-whoop','connected','{}','2026-03-20 10:00',now(),now()),
 ('fit-ended','hevy','fit-hevy-ended','revoked','{}','2026-03-01 08:00',now(),now()),
 ('fit-ended','strava','fit-strava-ended','revoked','{}','2026-03-01 09:00',now(),now());

-- 7 was removed and is in old workouts. 8 and 9 are from Hevy, and the name of 9 differs from
-- that of 1 only in its case. Everybody can see 21 and 22. 10 is what the first account has
-- instead of 22.
INSERT INTO public.exercises(id,user_id,source,external_id,name,aliases,tracking_type,equipment,primary_muscles,secondary_muscles,instructions,canonical_exercise_id,deleted_at,created_at,updated_at)
SELECT pg_temp.ref('e',n),owner,source,'fit-'||n,name,aliases::text[],kind,equipment,first::text[],second::text[],instructions,pg_temp.ref('e',canonical),
 CASE WHEN n=7 THEN timestamp '2026-02-20' END,'2026-01-01','2026-01-02' FROM (VALUES
 (21,NULL,'catalog','Fit Test Hinge','{deadfit}','weight_reps','barbell','{glutes}','{hamstrings}','Stand up.',NULL::int),
 (22,NULL,'catalog','Fit Test Twist','{}','reps_only','none','{abdominals}','{}',NULL,NULL),
 (1,'fit-full','custom','Bench Press','{"Fit bench"}','weight_reps','barbell','{chest}','{triceps,shoulders}','Full: lower it slowly.',NULL),
 (2,'fit-full','custom','Élévation latérale','{}','weight_reps','dumbbell','{shoulders}','{}',NULL,NULL),
 (3,'fit-full','custom','Plank','{}','duration',NULL,'{abdominals}','{}',NULL,NULL),
 (4,'fit-full','custom','100%_Carry','{}','short_distance_weight','kettlebell','{forearms,traps}','{}',NULL,NULL),
 (5,'fit-full','custom','Row','{}','distance_duration','machine','{cardio}','{}',NULL,NULL),
 (6,'fit-full','custom','Pull-up','{}','bodyweight_reps','none','{lats}','{biceps}',NULL,NULL),
 (7,'fit-full','custom','Old Curl','{}','weight_reps','dumbbell','{biceps}','{}',NULL,NULL),
 (8,'fit-full','hevy','Hevy Squat','{}','weight_reps','barbell','{quadriceps}','{glutes}',NULL,NULL),
 (9,'fit-full','hevy','bench press','{}','weight_reps','barbell','{chest}','{}',NULL,NULL),
 (10,'fit-full','hevy','Twist of mine','{}','reps_only','none','{abdominals}','{}',NULL,22),
 (101,'fit-friend','custom','Friend Curl','{}','weight_reps','dumbbell','{biceps}','{}',NULL,NULL),
 (301,'fit-ended','hevy','Ended Press','{}','weight_reps','barbell','{chest}','{}',NULL,NULL),
 (401,'fit-today','custom','Today Press','{}','weight_reps','barbell','{chest}','{}',NULL,NULL)
) e(n,owner,source,name,aliases,kind,equipment,first,second,instructions,canonical);

-- 3 is on the day before for its owner. 7 and 8 are at one time, and so are 10 and 11, which
-- have no start. 12 and 13 were removed, and 15 was hidden by an admin.
INSERT INTO public.activities(id,user_id,provider_slug,external_id,source,sport,title,notes,start_time,end_time,duration_sec,distance_m,elevation_gain_m,
 calories_kcal,avg_hr,max_hr,rpe,route_polyline,visibility,status,deleted_at,hidden_by_admin_at,likes_count,comments_count,created_at,updated_at)
SELECT pg_temp.ref('a',n),owner,provider,CASE WHEN provider IS NOT NULL THEN 'fit-'||n END,coalesce(provider,'manual'),sport,title,notes,at::timestamp,at::timestamp+long*interval '1 second',
 long,metres,climb,kcal,hr,top,effort,CASE WHEN n=7 THEN 'manual_route' END,sight,CASE WHEN n=13 THEN 'deleted' ELSE 'active' END,CASE WHEN n=12 THEN timestamp '2026-03-01' END,
 CASE WHEN n=15 THEN timestamp '2026-03-01' END,0,0,coalesce(made,at)::timestamp+interval '2 hours',coalesce(made,at)::timestamp+interval '3 hours' FROM (VALUES
 (1,'fit-full',NULL,'strength','Full push','Full notes 100%','2026-02-02 15:00:00.123456',3600,NULL::int,NULL::int,310,NULL::int,NULL::int,8,'followers',NULL),
 (2,'fit-full',NULL,'strength','Evening push',NULL,'2026-02-09 23:30',2700,NULL,NULL,NULL,NULL,NULL,NULL,'private',NULL),
 (3,'fit-full',NULL,'strength','Late lift',NULL,'2026-02-10 04:30',NULL,NULL,NULL,NULL,NULL,NULL,NULL,'public',NULL),
 (4,'fit-full','hevy','strength','Hevy legs','From Hevy','2026-02-16 10:00',4000,NULL,NULL,NULL,NULL,NULL,NULL,'private',NULL),
 (5,'fit-full','strava','run','Strava run','From Strava','2026-02-17 12:00',1900,5000,80,400,150,171,NULL,'followers',NULL),
 (6,'fit-full','strava','ride','Strava ride',NULL,'2026-02-18 12:00',3600,20000,NULL,NULL,NULL,NULL,NULL,'private',NULL),
 (7,'fit-full',NULL,'run','Full run',NULL,'2026-02-19 06:00',1800,5000,30,350,140,160,6,'public',NULL),
 (8,'fit-full',NULL,'walk','Walk of_100%',NULL,'2026-02-19 06:00',600,900,NULL,NULL,NULL,NULL,NULL,'followers',NULL),
 (9,'fit-full',NULL,'other','Yoga',NULL,'2026-02-21 18:00',1500,NULL,NULL,90,NULL,NULL,2,'private',NULL),
 (10,'fit-full',NULL,'strength',NULL,NULL,NULL,1200,NULL,NULL,NULL,NULL,NULL,NULL,'private','2026-02-22 08:00'),
 (11,'fit-full',NULL,'hike','Without a start',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'private','2026-02-22 08:00'),
 (12,'fit-full',NULL,'strength','Removed',NULL,'2026-02-27 08:00',60,NULL,NULL,NULL,NULL,NULL,NULL,'private',NULL),
 (13,'fit-full',NULL,'run','Removed by its source',NULL,'2026-02-24 08:00',60,10,NULL,NULL,NULL,NULL,NULL,'private',NULL),
 (14,'fit-full',NULL,'strength','No sets',NULL,'2026-02-25 08:00',60,NULL,NULL,NULL,NULL,NULL,NULL,'private',NULL),
 (15,'fit-full',NULL,'strength','Hidden',NULL,'2026-02-26 08:00',900,NULL,NULL,NULL,NULL,NULL,NULL,'private',NULL),
 (16,'fit-full',NULL,'strength','Many sets',NULL,'2026-03-02 08:00',7200,NULL,NULL,NULL,NULL,NULL,NULL,'private',NULL),
 (101,'fit-friend',NULL,'strength','Friend lift','Friend notes','2026-02-03 08:00',1800,NULL,NULL,NULL,NULL,NULL,NULL,'followers',NULL),
 (102,'fit-friend',NULL,'run','Friend run',NULL,'2026-02-04 08:00',3600,10000,NULL,NULL,NULL,NULL,NULL,'private',NULL),
 (301,'fit-ended','hevy','strength','Ended lift',NULL,'2026-02-05 08:00',1800,NULL,NULL,NULL,NULL,NULL,NULL,'private',NULL),
 (302,'fit-ended','strava','run','Ended run',NULL,'2026-02-06 08:00',1800,4000,NULL,NULL,NULL,NULL,NULL,'private',NULL),
 (303,'fit-ended',NULL,'strength','Sent before the end',NULL,'2026-02-07 08:00',1800,NULL,NULL,NULL,NULL,NULL,NULL,'private',NULL)
) a(n,owner,provider,sport,title,notes,at,long,metres,climb,kcal,hr,top,effort,sight,made);
-- The days of these are whole days away from today, or from the Monday of this week, which is
-- never later than today. Only different days count for a goal.
INSERT INTO public.activities(id,user_id,source,sport,title,start_time,duration_sec,distance_m,visibility,created_at,updated_at)
SELECT pg_temp.ref('a',a.n),p.id,'manual',sport,title,(day+at::time) AT TIME ZONE p.zone AT TIME ZONE 'UTC',1200,metres,'private','2026-01-01','2026-01-01'
FROM people p CROSS JOIN LATERAL (SELECT (now() AT TIME ZONE p.zone)::date AS today,date_trunc('week',now() AT TIME ZONE p.zone)::date AS monday) c
CROSS JOIN LATERAL (VALUES (401,5,'strength','Today',c.today,'00:00',NULL::int),
 (402,5,'run','Start of 30 days',c.today-29,'00:00',1000),(403,5,'run','Before 30 days',c.today-30,'23:59:59.999',2000),
 (501,6,'run','This Monday',c.monday,'00:00',1000),(502,6,'run','Last Sunday',c.monday-1,'23:59:59.999',1000),(503,6,'strength','Twice a day',c.monday-4,'08:00',NULL),
 (504,6,'walk','Twice a day',c.monday-4,'09:00',500),(505,6,'hike','Last Monday',c.monday-7,'00:00',500),(506,6,'other','Counts for the goal only',c.monday-6,'12:00',NULL),
 (507,6,'run','Two weeks ago',c.monday-8,'12:00',500),(508,6,'run','Three weeks ago',c.monday-15,'12:00',500),(509,6,'run','Three weeks ago',c.monday-16,'12:00',500),
 (510,6,'run','Three weeks ago',c.monday-17,'12:00',500),(511,6,'run','Four weeks ago',c.monday-22,'12:00',500)) a(n,who,sport,title,day,at,metres) WHERE p.n=a.who;

-- A warm-up does not count. A weight without repetitions has no volume. 3 has sets without an
-- exercise, one of them with the name of 1.
INSERT INTO public.activity_sets(activity_id,order_index,exercise_id,exercise_name,set_type,reps,weight_kg,duration_sec,distance_m,notes)
SELECT pg_temp.ref('a',w),row_number() OVER (PARTITION BY w ORDER BY line)-1,pg_temp.ref('e',e),name,kind,reps,kg,long,metres,notes FROM (VALUES
 (1,1,1,'Bench Press','warmup',10,20.00,NULL::int,NULL::int,NULL),(1,2,1,'Bench Press',NULL,8,60,NULL,NULL,NULL),(1,3,1,'Bench Press','normal',8,60,NULL,NULL,NULL),
 (1,4,1,'Bench Press','failure',5,62.55,NULL,NULL,'Full: hard'),(1,5,2,'Élévation latérale',NULL,12,NULL,NULL,NULL,NULL),(1,6,2,'Élévation latérale','dropset',10,7.25,NULL,NULL,NULL),
 (2,7,1,'Bench Press',NULL,5,65,NULL,NULL,NULL),(2,8,1,'Bench Press',NULL,NULL,70,NULL,NULL,NULL),(2,9,1,'Bench Press',NULL,31,31,NULL,NULL,NULL),
 (2,10,3,'Plank',NULL,NULL,NULL,60,NULL,NULL),(2,11,5,'Row',NULL,NULL,NULL,300,1000,NULL),(2,12,4,'100%_Carry',NULL,NULL,32,NULL,40,NULL),(2,13,6,'Pull-up',NULL,8,NULL,NULL,NULL,NULL),
 (3,14,NULL::int,'Bench Press',NULL,10,50,NULL,NULL,NULL),(3,15,NULL,'Unlinked Lift',NULL,3,40,NULL,NULL,NULL),
 (4,16,8,'Hevy Squat',NULL,5,100,NULL,NULL,NULL),(4,17,7,'Old Curl',NULL,10,15,NULL,NULL,NULL),(4,18,9,'bench press',NULL,1,80,NULL,NULL,NULL),
 (10,19,6,'Pull-up',NULL,12,NULL,NULL,NULL,NULL),(12,20,1,'Bench Press',NULL,1,500,NULL,NULL,NULL),(15,21,1,'Bench Press',NULL,8,60,NULL,NULL,NULL),
 (101,22,101,'Friend Curl',NULL,10,12.5,NULL,NULL,NULL),(101,23,21,'Fit Test Hinge',NULL,5,90,NULL,NULL,NULL),
 (301,24,301,'Ended Press',NULL,5,40,NULL,NULL,NULL),(301,25,NULL,'Ended Press',NULL,5,45,NULL,NULL,NULL),(303,26,301,'Ended Press',NULL,5,50,NULL,NULL,NULL),(401,27,401,'Today Press',NULL,5,50,NULL,NULL,NULL)
) s(w,line,e,name,kind,reps,kg,long,metres,notes);
-- More sets than one exercise of the app can have.
INSERT INTO public.activity_sets(activity_id,order_index,exercise_id,exercise_name,reps,weight_kg)
SELECT pg_temp.ref('a',16),n,pg_temp.ref('e',8),'Hevy Squat',5,100+n*0.5 FROM generate_series(0,30) n;

-- The exports to Hevy: sent, refused for good, tried often, one that Hevy deleted, one that
-- failed too often, and one that was sent before the connection ended.
INSERT INTO public.hevy_workout_exports(activity_id,user_id,status,revision,sent_revision,hevy_workout_id,attempts,permanent,last_error,hevy_missing_at,created_at,updated_at)
SELECT pg_temp.ref('a',n),owner,status,revision,sent,copy,attempts,permanent,reason,missing::timestamp,'2026-03-01','2026-03-01' FROM (VALUES
 (1,'fit-full','sent',2,2,'hevy-1',0,false,NULL,NULL),(2,'fit-full','failed',1,NULL::int,NULL,1,true,'Hevy does not take this exercise.',NULL),
 (3,'fit-full','pending',2,1,'hevy-3',3,false,'HTTP 503',NULL),(10,'fit-full','sent',1,1,'hevy-10',0,false,NULL,'2026-03-02'),
 (16,'fit-full','failed',1,NULL,NULL,8,false,'HTTP 500',NULL),
 (303,'fit-ended','sent',1,1,'hevy-303',0,false,NULL,NULL)) h(n,owner,status,revision,sent,copy,attempts,permanent,reason,missing);

-- What Strava sent: one run with all of it, and one ride with the address of a photo only.
INSERT INTO public.strava_activities(id,user_id,activity_id,provider_activity_id,visibility,sport_type,moving_time_sec,elapsed_time_sec,distance_m,elev_gain_m,summary_json,detail_json,created_at,updated_at) VALUES
 (pg_temp.ref('5',1),'fit-full',pg_temp.ref('a',5),'fit-5','everyone','Run',1750,1950,5000,80,'{}',
  '{"map":{"polyline":" strava_route "},"streams":{"altitude":{"data":[10,12.5,11]},"distance":{"data":[0,2500.5,5000]}},"private":"never-return"}',now(),now()),
 (pg_temp.ref('5',2),'fit-full',pg_temp.ref('a',6),'fit-6','only_me','Ride',3500,3600,20000,NULL,'{"photos":{"primary":{"urls":{"100":"https://photos.example.test/100.jpg","600":"https://photos.example.test/600.jpg"}}}}',
  '{"map":{"summary_polyline":"summary_route"},"altitude":[3,4]}',now(),now());
INSERT INTO public.strava_activity_comments(id,user_id,provider_activity_id,comment_id,author_id,text,created_at,raw_json,inserted_at,updated_at) VALUES
 (pg_temp.ref('5',11),'fit-full','fit-5','1','9','Well done','2026-02-17 13:00','{"athlete":{"firstname":"Ann","lastname":"B."}}',now(),now()),
 (pg_temp.ref('5',12),'fit-full','fit-5','2',NULL,'Later','2026-02-17 14:00','{}',now(),now());
INSERT INTO public.strava_activity_kudos(id,user_id,provider_activity_id,athlete_id,raw_json,created_at,updated_at) VALUES
 (pg_temp.ref('5',21),'fit-full','fit-5','9','{"firstname":"Ann"}','2026-02-17 13:00',now()),(pg_temp.ref('5',22),'fit-full','fit-5','8','{}','2026-02-17 13:30',now());
INSERT INTO public.storage_files(id,user_id,bucket,region,key,folder,filename,content_type,is_public,source,status,s3_uri,http_url,deleted_at,created_at,updated_at)
SELECT pg_temp.ref('f',n),'fit-full','images','auto','users/fit/strava/'||n||'.jpg','activity',n||'.jpg','image/jpeg',false,'integration','ready','','',CASE WHEN n=3 THEN timestamp '2026-03-01' END,now(),now() FROM generate_series(1,3) n;
INSERT INTO public.strava_activity_photos(id,user_id,provider_activity_id,file_id,is_primary,width,height,order_index,created_at,updated_at)
SELECT pg_temp.ref('5',30+n),'fit-full','fit-5',pg_temp.ref('f',n),n=2,800,600,3-n,now(),now() FROM generate_series(1,3) n;
-- Two cycles of 9 February, and one with a strain that is no number.
INSERT INTO public.whoop_cycles(user_id,external_id,start_time,timezone_offset,local_date,strain_state,strain,recovery_state,recovery_score,created_at,updated_at) VALUES
 ('fit-full','fit-1','2026-02-02 06:00','-05:00','2026-02-02','SCORED',12.5,'SCORED',61,now(),now()),
 ('fit-full','fit-2','2026-02-09 06:00','-05:00','2026-02-09','SCORED',8.25,'SCORED',40,now(),now()),
 ('fit-full','fit-3','2026-02-09 20:00','-05:00','2026-02-09','PENDING',NULL,'PENDING',NULL,now(),now()),
 ('fit-full','fit-4','2026-02-17 06:00','-05:00','2026-02-17','SCORED','NaN','PENDING',NULL,now(),now());

-- 2 and 3 were changed at one time. 4 was removed. An exercise of 5 has no link.
INSERT INTO public.fitness_routine_folders(user_id,provider_slug,external_id,title,created_at,updated_at) VALUES ('fit-full','hevy','folder-1','Hevy folder',now(),now());
INSERT INTO public.fitness_routines(id,user_id,provider_slug,external_id,name,notes,provider_data,folder_external_id,deleted_at,created_at,updated_at)
SELECT pg_temp.ref('b',n),owner,provider,CASE WHEN provider IS NOT NULL THEN 'fit-'||n END,name,notes,data::jsonb,folder,gone::timestamp,made::timestamp-interval '1 day',made::timestamp FROM (VALUES
 (1,'fit-full',NULL,'Push day','Full plan','{}',NULL,NULL,'2026-03-05 08:00'),(2,'fit-full','hevy','Hevy day',NULL,'{"from":"Hevy"}','folder-1',NULL,'2026-03-04 08:00:00.123456'),
 (3,'fit-full',NULL,NULL,NULL,'{}',NULL,NULL,'2026-03-04 08:00:00.123456'),(4,'fit-full',NULL,'Removed',NULL,'{}',NULL,'2026-03-04','2026-03-03 08:00'),
 (5,'fit-full',NULL,'Unlinked day',NULL,'{}',NULL,NULL,'2026-03-02 08:00'),(101,'fit-friend',NULL,'Friend day',NULL,'{}',NULL,NULL,'2026-03-05 09:00'),
 (301,'fit-ended','hevy','Ended day',NULL,'{}','folder-1',NULL,'2026-03-05 10:00'),(302,'fit-ended',NULL,'Long day',NULL,'{}',NULL,NULL,'2026-03-05 09:00')) r(n,owner,provider,name,notes,data,folder,gone,made);
INSERT INTO public.fitness_routine_items(id,routine_id,day_index,order_index,exercise_id,exercise_name,notes,rest_seconds,superset_id,created_at,updated_at)
SELECT pg_temp.ref('5',100+n),pg_temp.ref('b',r),0,line,pg_temp.ref('e',e),name,notes,rest,pair,'2026-03-01','2026-03-01' FROM (VALUES
 (1,1,0,1,'Bench Press','Slowly',120,1),(2,1,1,3,'Plank',NULL,NULL,1),(3,1,2,7,'Old Curl',NULL,0,NULL),(4,1,3,1,'Bench Press',NULL,NULL,NULL),
 (5,2,0,8,'Hevy Squat',NULL,90,NULL::int),(6,5,0,NULL::int,'Unlinked Lift',NULL,NULL,NULL),(7,101,0,101,'Friend Curl',NULL,NULL,NULL),(8,301,0,301,'Ended Press',NULL,NULL,NULL),(9,302,0,301,'Ended Press',NULL,NULL,NULL)) i(n,r,line,e,name,notes,rest,pair);
INSERT INTO public.fitness_routine_sets(id,item_id,order_index,set_type,reps,rep_range_start,rep_range_end,weight_kg,distance_m,duration_sec,custom_metric,created_at,updated_at)
SELECT pg_temp.ref('5',200+n),pg_temp.ref('5',100+i),line,kind,reps,low,high,kg,metres,long,custom,'2026-03-01','2026-03-01' FROM (VALUES
 (1,1,0,'warmup',10,NULL::int,NULL::int,20.00,NULL::int,NULL::int,NULL::numeric),(2,1,1,NULL,NULL,6,10,60.5,NULL,NULL,NULL),(3,1,2,'failure',8,NULL,NULL,60,NULL,NULL,NULL),
 (4,2,0,NULL,NULL,NULL,NULL,NULL,NULL,45,NULL),(5,3,0,NULL,12,NULL,NULL,15,NULL,NULL,NULL),(6,5,0,'normal',5,NULL,NULL,100,NULL,NULL,2.5),(7,5,1,' DropSet ',8,5,NULL,80,NULL,NULL,NULL),
 (8,7,0,NULL,10,NULL,NULL,12.5,NULL,NULL,NULL),(9,8,0,NULL,5,NULL,NULL,40,NULL,NULL,NULL)) s(n,i,line,kind,reps,low,high,kg,metres,long,custom);
-- More sets than one exercise of the app can have.
INSERT INTO public.fitness_routine_sets(id,item_id,order_index,reps,created_at,updated_at)
SELECT pg_temp.ref('5',300+n),pg_temp.ref('5',109),n,5,'2026-03-01','2026-03-01' FROM generate_series(0,30) n;
DROP TABLE people;

CREATE SCHEMA fitness_test;
GRANT USAGE ON SCHEMA fitness_test TO kamille_parity_auth;
-- What these accounts have, without what the fixture made and nobody can change here. An id
-- that the database made up says nothing.
CREATE FUNCTION fitness_test.rows(person text) RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog SET timezone='UTC' AS $$
 SELECT jsonb_build_object(
  'exercises',(SELECT jsonb_agg(to_jsonb(e)-'user_id' ORDER BY created_at,name,id) FROM public.exercises e WHERE user_id=person),
  'activities',(SELECT jsonb_agg(to_jsonb(a)-'user_id'-'provider_data'||jsonb_build_object('sets',
     (SELECT jsonb_agg(to_jsonb(s)-'id'-'activity_id' ORDER BY order_index) FROM public.activity_sets s WHERE activity_id=a.id)) ORDER BY created_at,title,id) FROM public.activities a WHERE user_id=person),
  'routines',(SELECT jsonb_agg(to_jsonb(r)-'user_id'||jsonb_build_object('items',
     (SELECT jsonb_agg(to_jsonb(i)-'id'-'routine_id'||jsonb_build_object('sets',
        (SELECT jsonb_agg(to_jsonb(s)-'id'-'item_id' ORDER BY order_index) FROM public.fitness_routine_sets s WHERE item_id=i.id)) ORDER BY order_index)
       FROM public.fitness_routine_items i WHERE routine_id=r.id)) ORDER BY created_at,name,id) FROM public.fitness_routines r WHERE user_id=person),
  'exports',(SELECT jsonb_agg(to_jsonb(h)-'user_id' ORDER BY created_at,activity_id) FROM public.hevy_workout_exports h WHERE user_id=person),
  'effects',(SELECT jsonb_agg(jsonb_build_object('action',action,'activity',activity_id,'status',status) ORDER BY created_at) FROM public.kamille_api_fitness_effects WHERE user_id=person AND action<>'link'),
  'preferences',(SELECT to_jsonb(p)-'id'-'user_id'-'created_at' FROM public.user_preferences p WHERE user_id=person))
$$;
-- In place of the worker: every wish for links is done, and of Strava one workout is, one is
-- not, and the rest stay.
CREATE FUNCTION fitness_test.work() RETURNS boolean LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 WITH done AS (UPDATE public.kamille_api_fitness_effects SET status=CASE WHEN activity_id='a7a10000-0000-4000-8000-000000000006' THEN 'failed' ELSE 'done' END,photos_imported=2,photos_failed=1
  WHERE user_id LIKE 'fit-%' AND status='waiting' AND (action='link' OR action='strava') RETURNING 1) SELECT EXISTS(SELECT FROM done)
$$;
-- Somebody asked for so many refreshes, the last of which another process has now or not.
CREATE FUNCTION fitness_test.refreshes(person text,workout uuid,times int,running boolean) RETURNS void LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 DELETE FROM public.kamille_api_fitness_effects WHERE user_id=person AND action='strava';
 INSERT INTO public.kamille_api_fitness_effects(id,user_id,action,activity_id,status,expires_at,lease_until)
 SELECT gen_random_uuid(),person,'strava',workout,CASE WHEN running THEN 'running' ELSE 'done' END,now()+interval '1 hour',CASE WHEN running THEN now()+interval '1 hour' END FROM generate_series(1,times)
$$;
REVOKE ALL ON ALL FUNCTIONS IN SCHEMA fitness_test FROM PUBLIC;
GRANT EXECUTE ON ALL FUNCTIONS IN SCHEMA fitness_test TO kamille_parity_auth;
