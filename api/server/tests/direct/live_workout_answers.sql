-- Accounts for live_workout_answers.rs: one with a history and routines, its friend, one with
-- nothing, one with a workout that it began long ago, and one with a workout that no version
-- of the program can read. No other test uses or changes them.
--
-- The ids are like those of fitness_answers.sql, with numbers from 601.
SET timezone='UTC';
CREATE TEMP TABLE people(id text,zone text);
INSERT INTO people VALUES ('live-full','America/New_York'),('live-friend','Europe/Oslo'),('live-empty',NULL),('live-old','UTC'),('live-broken',NULL);
INSERT INTO public."user"(id,name,username,email,email_verified,created_at,updated_at)
SELECT id,'Name of '||id,id,id||'@example.test',true,now(),now() FROM people;
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT p.id,p.id,p.id,'credential',a.password,now(),now() FROM people p CROSS JOIN public.account a WHERE a.id='auth-parity';
INSERT INTO public.follows(follower_id,followed_id,created_at,updated_at)
VALUES ('live-full','live-friend',now(),now()),('live-friend','live-full',now(),now());
INSERT INTO public.user_preferences(user_id,preferences,created_at,updated_at)
SELECT id,CASE WHEN zone IS NULL THEN '{}' ELSE jsonb_build_object('timezone',zone) END,'2026-01-01','2026-01-01' FROM people;
CREATE FUNCTION pg_temp.ref(kind text,n int) RETURNS uuid LANGUAGE sql IMMUTABLE AS $$SELECT (kind||'7a10000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid$$;
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
VALUES ('hevy','Hevy','fitness','api_key',now(),now()) ON CONFLICT (slug) DO NOTHING;
-- A finished workout is sent there.
INSERT INTO public.integration_accounts(user_id,provider_slug,external_account_id,status,settings,created_at,updated_at)
VALUES ('live-full','hevy','live-hevy','connected','{"sendWorkouts":true}',now(),now());

-- One of each way to count. 604 was removed, and 611 is the friend's.
INSERT INTO public.exercises(id,user_id,source,external_id,name,aliases,tracking_type,primary_muscles,secondary_muscles,deleted_at,created_at,updated_at)
SELECT pg_temp.ref('e',n),owner,CASE WHEN owner IS NULL THEN 'catalog' ELSE 'custom' END,'live-'||n,name,'{}',kind,'{}','{}',CASE WHEN n=604 THEN timestamp '2026-02-20' END,'2026-01-01','2026-01-01' FROM (VALUES
 (601,'live-full','Full Press','weight_reps'),(602,'live-full','Full Plank','duration'),(603,'live-full','Full Row','distance_duration'),
 (604,'live-full','Full Curl','weight_reps'),(605,'live-full','Full Carry','short_distance_weight'),(606,'live-full','Full Pull-up','bodyweight_reps'),
 (611,'live-friend','Friend Press','weight_reps'),(621,NULL,'Live Test Squat','weight_reps'),(631,'live-old','Old Press','weight_reps')) e(n,owner,name,kind);

-- The last time of 601 is workout 602. The best sets are in 601. Three do not count: one that
-- was removed, a warm-up and one of the friend.
INSERT INTO public.activities(id,user_id,source,sport,title,start_time,duration_sec,visibility,status,deleted_at,created_at,updated_at)
SELECT pg_temp.ref('a',n),owner,'manual','strength',title,at::timestamp,1800,'private','active',CASE WHEN n=603 THEN timestamp '2026-02-04' END,at::timestamp,at::timestamp FROM (VALUES
 (601,'live-full','First','2026-02-01 08:00'),(602,'live-full','Second','2026-02-02 08:00'),(603,'live-full','Removed','2026-02-03 08:00'),
 (611,'live-friend','Of the friend','2026-02-05 08:00'),(631,'live-old','Before','2026-02-01 08:00')) a(n,owner,title,at);
INSERT INTO public.activity_sets(activity_id,order_index,exercise_id,exercise_name,set_type,reps,weight_kg,duration_sec,distance_m)
SELECT pg_temp.ref('a',w),row_number() OVER (PARTITION BY w ORDER BY line)-1,pg_temp.ref('e',e),name,kind,reps,kg,long,metres FROM (VALUES
 (601,1,601,'Full Press',NULL,5,80,NULL::int,NULL::int),(601,2,601,'Full Press','failure',10,70.25,NULL,NULL),(601,3,602,'Full Plank',NULL,NULL,NULL,60,NULL),
 (601,4,601,'Full Press','warmup',1,150,NULL,NULL),(601,5,621,'Live Test Squat',NULL,5,100,NULL,NULL),
 (602,6,601,'Full Press','warmup',10,20,NULL,NULL),(602,7,601,'Full Press',NULL,8,60,NULL,NULL),(602,8,601,'Full Press','dropset',8,40,NULL,NULL),
 (602,9,603,'Full Row',NULL,NULL,NULL,300,1000),(603,10,601,'Full Press',NULL,1,300,NULL,NULL),
 (611,11,611,'Friend Press',NULL,5,30,NULL,NULL),(611,12,621,'Live Test Squat',NULL,5,200,NULL,NULL),(631,13,631,'Old Press',NULL,5,50,NULL,NULL)
) s(w,line,e,name,kind,reps,kg,long,metres);

-- 601 has each kind of plan. 602 has an exercise that was removed and one without a link, and
-- 603 more exercises than a workout can have. 604 was removed, and 605 is from Hevy.
INSERT INTO public.fitness_routines(id,user_id,provider_slug,external_id,name,notes,provider_data,deleted_at,created_at,updated_at)
SELECT pg_temp.ref('b',n),owner,provider,CASE WHEN provider IS NOT NULL THEN 'live-'||n END,name,notes,'{}',CASE WHEN n=604 THEN timestamp '2026-02-20' END,'2026-02-01','2026-02-01' FROM (VALUES
 (601,'live-full',NULL,'Full plan','Full notes'),(602,'live-full',NULL,'  ','Full: two are gone'),(603,'live-full',NULL,'Full and long',NULL),(604,'live-full',NULL,'Full and removed',NULL),
 (605,'live-full','hevy','Full from Hevy',NULL),(611,'live-friend',NULL,'Friend plan','Friend notes')) r(n,owner,provider,name,notes);
INSERT INTO public.fitness_routine_items(id,routine_id,day_index,order_index,exercise_id,exercise_name,notes,rest_seconds,superset_id,target_weight_kg,target_reps,duration_sec,created_at,updated_at)
SELECT pg_temp.ref('5',n),pg_temp.ref('b',r),0,line,pg_temp.ref('e',e),name,notes,rest,pair,kg,reps,long,'2026-02-01','2026-02-01' FROM (VALUES
 (601,601,0,601,'Full Press','Full: slowly',120,1,NULL::numeric,NULL::int,NULL::int),(602,601,1,602,'Full Plank',NULL,NULL::int,1,NULL,NULL,45),(603,601,2,621,'Live Test Squat',NULL,0,NULL::int,90,5,NULL),
 (604,602,0,604,'Full Curl',NULL,60,NULL,NULL,NULL,NULL),(605,602,1,NULL,'Unlinked Full Lift',NULL,NULL,NULL,NULL,NULL,NULL),(606,602,2,601,'Full Press',NULL,NULL,NULL,NULL,NULL,NULL),
 (607,605,0,601,'Full Press',NULL,90,NULL,NULL,NULL,NULL),(611,611,0,611,'Friend Press',NULL,NULL,NULL,NULL,NULL,NULL)) i(n,r,line,e,name,notes,rest,pair,kg,reps,long);
INSERT INTO public.fitness_routine_items(routine_id,day_index,order_index,exercise_id,exercise_name,created_at,updated_at)
SELECT pg_temp.ref('b',603),0,n,pg_temp.ref('e',601),'Full Press','2026-02-01','2026-02-01' FROM generate_series(0,40) n;
INSERT INTO public.fitness_routine_sets(id,item_id,order_index,set_type,reps,rep_range_start,rep_range_end,weight_kg,created_at,updated_at)
SELECT pg_temp.ref('5',650+n),pg_temp.ref('5',i),line,kind,reps,low,high,kg,'2026-02-01','2026-02-01' FROM (VALUES
 (1,601,0,'warmup',10,NULL::int,NULL::int,20::numeric),(2,601,1,NULL,NULL,6,10,60.5),(3,601,2,' Failure ',8,NULL,NULL,60),(4,604,0,NULL,12,NULL,NULL,15),
 (5,605,0,NULL,3,NULL,NULL,40),(6,607,0,'normal',5,NULL,NULL,62.5),(7,611,0,NULL,5,NULL,NULL,30)) s(n,i,line,kind,reps,low,high,kg);

-- One began long ago on a device that is known, and has a rest and a notice. The other has a
-- document of an unknown kind.
INSERT INTO public.fitness_live_workouts(id,user_id,version,title,notes,started_at,activity_id,document,client_id,client_base_version,updated_at) VALUES
 (pg_temp.ref('1',601),'live-old',4,'Old lift','Old notes','2026-02-27 12:00',pg_temp.ref('a',691),jsonb_build_object('notice','Two sets were added.','defaultRestSec',90,
   'rest',jsonb_build_object('endsAt','2026-02-27T12:12:00.000Z','startedAt','2026-02-27T12:10:00.000Z','durationSec',120,'exerciseKey','press'),
   'exercises',jsonb_build_array(jsonb_build_object('key','press','exerciseId',pg_temp.ref('e',631),'name','Old Press','trackingType','weight_reps','restSeconds',120,'sets',jsonb_build_array(
     jsonb_build_object('key','one','setType','warmup','weightKg','20.00','reps',10,'durationSec',NULL,'distanceM',NULL,'completed',true,'completedAt','2026-02-27T12:05:00.000Z','plan',jsonb_build_object('weightKg',NULL,'reps',NULL,'durationSec',NULL,'distanceM',NULL)),
     jsonb_build_object('key','two','setType',NULL,'weightKg',NULL,'reps',NULL,'durationSec',NULL,'distanceM',NULL,'completed',true,'completedAt','2026-02-27T12:10:00.000Z','plan',jsonb_build_object('weightKg','50.00','reps',5,'durationSec',NULL,'distanceM',NULL)),
     jsonb_build_object('key','three','setType',NULL,'weightKg',NULL,'reps',NULL,'durationSec',NULL,'distanceM',NULL,'completed',false,'completedAt',NULL,'plan',jsonb_build_object('weightKg','50.00','reps',5,'durationSec',NULL,'distanceM',NULL)))))),'device-old',3,'2026-02-27 12:10'),
 (pg_temp.ref('1',602),'live-broken',1,'Broken lift',NULL,'2026-02-27 12:00',pg_temp.ref('a',692),'{"exercises":"none"}',NULL,NULL,'2026-02-27 12:00');
DROP TABLE people;

CREATE SCHEMA live_test;
GRANT USAGE ON SCHEMA live_test TO kamille_parity_auth;
-- What an account has after some changes.
CREATE FUNCTION live_test.rows(person text) RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog SET timezone='UTC' AS $$
 SELECT jsonb_build_object(
  'live',(SELECT jsonb_agg(to_jsonb(w)-'user_id') FROM public.fitness_live_workouts w WHERE user_id=person),
  'finished',(SELECT jsonb_agg(to_jsonb(a)-'user_id'-'provider_data'||jsonb_build_object('sets',
     (SELECT jsonb_agg(to_jsonb(s)-'id'-'activity_id' ORDER BY order_index) FROM public.activity_sets s WHERE activity_id=a.id)) ORDER BY created_at,title,id) FROM public.activities a WHERE user_id=person AND created_at>'2026-03-01'),
  'exercises',(SELECT jsonb_agg(to_jsonb(e)-'user_id' ORDER BY created_at,name) FROM public.exercises e WHERE user_id=person AND created_at>'2026-03-01'),
  'exports',(SELECT jsonb_agg(to_jsonb(h)-'user_id' ORDER BY created_at) FROM public.hevy_workout_exports h WHERE user_id=person),
  'effects',(SELECT jsonb_agg(jsonb_build_object('action',action,'activity',activity_id,'status',status) ORDER BY created_at) FROM public.kamille_api_fitness_effects WHERE user_id=person AND action<>'link'))
$$;
-- As if it had begun then.
CREATE FUNCTION live_test.began(person text,at text) RETURNS void LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 UPDATE public.fitness_live_workouts SET started_at=at::timestamp WHERE user_id=person $$;
-- Nobody can change the workout that is going on, or begin one, until the transaction ends.
CREATE FUNCTION live_test.hold(person text,going_on boolean) RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
BEGIN
 IF going_on THEN PERFORM FROM public.fitness_live_workouts WHERE user_id=person FOR UPDATE;
 ELSE LOCK TABLE public.fitness_live_workouts IN SHARE MODE; END IF;
END $$;
REVOKE ALL ON ALL FUNCTIONS IN SCHEMA live_test FROM PUBLIC;
GRANT EXECUTE ON ALL FUNCTIONS IN SCHEMA live_test TO kamille_parity_auth;
