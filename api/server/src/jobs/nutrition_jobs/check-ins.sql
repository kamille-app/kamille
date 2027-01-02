-- Accounts for nutrition_jobs.rs, each with a check-in that waits for today, in a zone where
-- it is well after seven. Every date counts from that day.
SET timezone='UTC';
DELETE FROM public."user" WHERE id IN ('due','more','quiet','unconfirmed','nobody','early','told','idle','fails','without')
 -- Those of the other half, which used this database before.
 OR id LIKE 'plan-%';
DELETE FROM public.app_problems;
DROP TABLE IF EXISTS public.nutrition_jobs_clock;
CREATE TABLE public.nutrition_jobs_clock AS SELECT zone,(now() AT TIME ZONE zone)::date AS today,
 -- And one where it is three in the morning.
 'Etc/GMT'||CASE WHEN early>0 THEN '-' ELSE '+' END||abs(early) AS early
FROM (SELECT CASE WHEN h<8 THEN 'Etc/GMT-10' WHEN h<22 THEN 'UTC' ELSE 'Etc/GMT+12' END AS zone,
 (39-h)%24-12 AS early FROM (SELECT extract(hour FROM now())::int AS h) t) z;
CREATE TEMP TABLE people(n int,id text,confirmed boolean,settings jsonb);
INSERT INTO people VALUES
 (1,'due',true,'{}'),
 -- Nobody has a device here, and the bell shows it.
 (2,'nobody',true,'{}'),
 (3,'quiet',true,'{"notifications":{"checkInReady":false,"inApp":{"checkInReady":false}}}'),
 (4,'unconfirmed',false,'{"notifications":{"checkInReady":true}}'),
 (5,'more',true,'{}'),
 -- Nothing is due for these: too early, told already, nothing logged, no result.
 (6,'early',true,'{}'),(7,'told',true,'{}'),(8,'idle',true,'{}'),(9,'fails',true,'{}'),(10,'without',true,'{}');
INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
SELECT id,id,id||'@example.invalid',confirmed,now(),now() FROM people;
INSERT INTO public.user_preferences(user_id,preferences,created_at,updated_at)
SELECT id,settings||jsonb_build_object('timezone',CASE id WHEN 'early' THEN early ELSE zone END),now(),now()
FROM people CROSS JOIN public.nutrition_jobs_clock;
INSERT INTO public.nutrition_profiles(user_id,sex,birth_year,height_cm,activity_level,checkin_day_of_week,created_at,updated_at)
SELECT p.id,'male',1990,180,'light',extract(dow FROM (now() AT TIME ZONE (CASE p.id WHEN 'early' THEN early ELSE zone END)))::int,now(),now()
FROM people p CROSS JOIN public.nutrition_jobs_clock;
INSERT INTO public.nutrition_goals(id,user_id,goal_type,started_on,is_active,created_at,updated_at)
SELECT ('c1700000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,id,'maintain',today-30,true,today-30,today-30 FROM people CROSS JOIN public.nutrition_jobs_clock;
INSERT INTO public.nutrition_programs(id,user_id,goal_id,mode,protein_level,macro_split,target_calories_kcal,target_protein_g,target_carbs_g,
 target_fat_g,target_fiber_g,effective_from,is_active,created_at,updated_at)
SELECT ('d1700000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,id,('c1700000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,'coached',
 'moderate','balanced',2000,100,200,70,30,today-30,true,today-30,today-30 FROM people CROSS JOIN public.nutrition_jobs_clock;
INSERT INTO public.nutrition_log_entries(user_id,local_date,logged_hour,entry_kind,food_name,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,created_at,updated_at)
SELECT id,today-CASE id WHEN 'idle' THEN 7 ELSE 1 END,12,'quick_add','Dinner',900,1,1,1,1,now(),now()
FROM people CROSS JOIN public.nutrition_jobs_clock;
-- The one of the first account waits since last week, and was told of then.
INSERT INTO public.nutrition_check_ins(id,user_id,program_id,scheduled_for,status,adherence_logged_days,adherence_weigh_in_days,
 previous_expenditure_kcal,new_expenditure_kcal,previous_targets,proposed_targets,created_at,updated_at,notified_for)
SELECT ('71700000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,id,('d1700000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,today,'pending',
 5,2,2000,2100,'{}','{}',today-1,today-1,CASE id WHEN 'due' THEN today-7 WHEN 'told' THEN today END
FROM people CROSS JOIN public.nutrition_jobs_clock WHERE id<>'without';
-- Devices: two that work, one that is turned off, one whose sign-in has ended, and more
-- than one alert goes to.
CREATE TEMP TABLE devices AS SELECT * FROM (VALUES (1,'due',true,1),(2,'due',true,1),(3,'due',false,1),(4,'due',true,-1),
 (5,'quiet',true,1),(6,'unconfirmed',true,1)) v(n,owner,enabled,ends) UNION ALL SELECT 10+n,'more',true,1 FROM generate_series(1,11) n;
INSERT INTO public.session(id,token,user_id,expires_at,created_at,updated_at)
SELECT 'nutrition-'||n,'nutrition-'||n,owner,now()+ends*interval '1 day',now(),now() FROM devices;
INSERT INTO public.push_devices(id,user_id,session_id,token,environment,enabled,registered_at)
SELECT ('e1700000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,owner,'nutrition-'||n,'device-'||n,'development',enabled,
 now()-n*interval '1 minute' FROM devices;
-- A notice of last week that was read becomes new again.
INSERT INTO public.notifications(user_id,kind,data,created_at,read_at,dedupe_key)
VALUES ('due','checkInReady','{"checkInId":"71700000-0000-4000-8000-000000000001"}',now()-interval '7 days',now()-interval '6 days',
 'check-in:71700000-0000-4000-8000-000000000001');
DROP TABLE people,devices;
