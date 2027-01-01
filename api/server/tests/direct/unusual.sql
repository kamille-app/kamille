-- One account for each kind of time zone that somebody can have stored, with the same
-- same runs and a coached plan. Each time is in another day somewhere: 02:30 is still the
-- day before in New York, 15:30 the day after in Tokyo, and in summer 21:30 the day after
-- in Athens, 22:30 in Brussels and 23:30 in Lisbon. On the days around a clock change only
-- the right offset gives the right day.
SET timezone='UTC';
CREATE TEMP TABLE odd(n int, id text, zone text);
INSERT INTO odd VALUES
 (1,'odd-eastern','US/Eastern'),(2,'odd-gmt','GMT'),(3,'odd-japan','Japan'),
 (4,'odd-est5edt','EST5EDT'),(5,'odd-cet','CET'),(6,'odd-calcutta','Asia/Calcutta'),
 (7,'odd-offset','+05:30'),(8,'odd-unknown','Mars/Base'),(9,'odd-factory','Factory'),
 (10,'odd-new','US/Pacific-New'),(11,'odd-oslo','europe/oslo'),
 (12,'odd-met','MET'),(13,'odd-eet','EET'),(14,'odd-wet','WET');
CREATE TEMP TABLE odd_run(at timestamp);
INSERT INTO odd_run VALUES
 ('2026-01-14 04:30'),('2026-01-14 21:30'),('2026-01-14 22:30'),('2026-01-14 23:30'),
 ('2026-03-08 04:30'),('2026-03-09 04:30'),
 ('2026-03-28 21:30'),('2026-03-28 22:30'),('2026-03-28 23:30'),
 ('2026-03-29 21:30'),('2026-03-29 22:30'),('2026-03-29 23:30'),
 ('2026-07-01 02:30'),('2026-07-01 15:30'),('2026-07-01 21:30'),('2026-07-01 22:30'),('2026-07-01 23:30');
INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
 SELECT id,id,id||'@example.test',true,now(),now() FROM odd;
-- Nine usernames that differ only in case. The last one comes first in the table.
INSERT INTO public."user"(id,name,username,email,email_verified,created_at,updated_at)
 SELECT 'twin-'||n,'Twin '||n,overlay('samename' PLACING upper(substr('samename',n,1)) FROM n FOR 1),'twin-'||n||'@example.test',true,now(),now()
 FROM generate_series(9,1,-1) n;
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
 SELECT o.id,o.id,o.id,'credential',a.password,now(),now() FROM odd o, public.account a WHERE a.id='auth-parity';
INSERT INTO public.user_preferences(user_id,preferences,created_at,updated_at)
 SELECT id,jsonb_build_object('timezone',zone),now(),now() FROM odd;
INSERT INTO public.activities(user_id,source,sport,title,visibility,status,start_time,duration_sec,distance_m,created_at,updated_at)
 SELECT id,'manual','run','Run','private','active',at,1800,5000,now(),now() FROM odd, odd_run;
INSERT INTO public.account_feature_flags(user_id,flag,enabled_at) SELECT id,'bowel_movement_tracking',now() FROM odd;
INSERT INTO public.bowel_movements(user_id,occurred_at,client_request_id,request_hash,created_at,updated_at)
 SELECT id,at AT TIME ZONE 'UTC',at::text,repeat('0',64),now(),now() FROM odd, odd_run;
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('github','GitHub','developer','oauth',now(),now()) ON CONFLICT(slug) DO NOTHING;
INSERT INTO public.integration_accounts(user_id,provider_slug,status,created_at,updated_at)
 SELECT id,'github','connected',now(),now() FROM odd;
INSERT INTO public.nutrition_profiles(user_id,sex,birth_year,height_cm,activity_level,created_at,updated_at)
 SELECT id,'female',1990,170,'moderate',now(),now() FROM odd;
INSERT INTO public.nutrition_goals(id,user_id,goal_type,target_rate_pct_per_week,started_on,created_at,updated_at)
 SELECT ('0dd00000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,id,'lose',0.4,current_date-2,now(),now() FROM odd;
INSERT INTO public.nutrition_programs(user_id,goal_id,mode,protein_level,macro_split,target_calories_kcal,target_protein_g,target_carbs_g,target_fat_g,target_fiber_g,effective_from,created_at,updated_at)
 SELECT id,('0dd00000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,'coached','moderate','balanced',2000,120,220,70,28,current_date-2,now(),now() FROM odd;
INSERT INTO public.fitness_progress_entries(id,user_id,recorded_at,created_at,updated_at)
 SELECT ('0dd10000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,id,now()-interval '3 days',now(),now() FROM odd;
INSERT INTO public.fitness_progress_measurements(entry_id,name,kind,value,unit,created_at)
 SELECT ('0dd10000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,'Weight','weight',70,'kg',now() FROM odd;
-- Imports of books that lack what a newer one has: no progress at all, or only a part of
-- the result.
INSERT INTO public.reading_imports(id,user_id,status,rows,progress,summary,created_at,updated_at) VALUES
 ('0dd20000-0000-4000-8000-000000000001','odd-eastern','running','[]','{}',NULL,now(),now()),
 ('0dd20000-0000-4000-8000-000000000002','odd-gmt','preview','[{"kind":"new"}]','{}',NULL,now(),now()),
 ('0dd20000-0000-4000-8000-000000000003','odd-japan','done',NULL,'{"total":4}','{"cursor":4,"imported":3,"failures":[]}',now(),now());
-- A task that was completed after midnight in Brussels in summer.
INSERT INTO public.task_projects(id,user_id,name,is_inbox,created_at,updated_at)
 VALUES('0dd30000-0000-4000-8000-000000000001','odd-cet','Inbox',true,now(),now());
INSERT INTO public.tasks(id,user_id,project_id,content,checked,completed_at,created_at,updated_at)
 VALUES('0dd30000-0000-4000-8000-000000000002','odd-cet','0dd30000-0000-4000-8000-000000000001','Late task',true,'2026-07-01 22:30','2026-06-30','2026-07-01 22:30');
INSERT INTO public.tasks(id,user_id,project_id,content,created_at,updated_at)
 VALUES('0dd30000-0000-4000-8000-000000000003','odd-cet','0dd30000-0000-4000-8000-000000000001','Open task',now(),now());
-- Comments from a year that no cursor can name, below a workout and below a book.
INSERT INTO public.activities(id,user_id,source,sport,title,visibility,status,start_time,created_at,updated_at)
 VALUES('0dd40000-0000-4000-8000-000000000001','odd-oslo','manual','walk','Walk','private','active','2026-08-01 10:00',now(),now());
INSERT INTO public.activity_comments(activity_id,user_id,body,created_at,updated_at) VALUES
 ('0dd40000-0000-4000-8000-000000000001','odd-oslo','Now',now(),now()),
 ('0dd40000-0000-4000-8000-000000000001','odd-oslo','Far','10000-01-01','10000-01-01');
INSERT INTO public.books(id,hardcover_book_id,title,authors,created_at,updated_at)
 VALUES('0dd40000-0000-4000-8000-000000000002',1974531121,'Odd book','{"Ada Example"}',now(),now());
INSERT INTO public.reading_entries(id,user_id,book_id,status,visibility,added_at,created_at,updated_at)
 VALUES('0dd40000-0000-4000-8000-000000000003','odd-oslo','0dd40000-0000-4000-8000-000000000002','read','private',now(),now(),now());
INSERT INTO public.reading_sessions(id,user_id,entry_id,started_on,finished_on,created_at,updated_at)
 VALUES('0dd40000-0000-4000-8000-000000000004','odd-oslo','0dd40000-0000-4000-8000-000000000003','2026-03-02','2026-03-20',now(),now());
INSERT INTO public.feed_update_comments(update_key,owner_id,user_id,body,created_at,updated_at)
 SELECT 'book:0dd40000-0000-4000-8000-000000000004:finished','odd-oslo','odd-oslo',body,at,at
 FROM (VALUES ('Now',now()::timestamp),('Far','10000-01-01')) c(body,at);
-- Workouts that began in one second. On Monday two of cardio, of which the second id came
-- first, and two at the same moment. On Tuesday one of cardio and one of strength, and on
-- Wednesday two of strength.
INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
 VALUES('odd-together','Together','odd-together@example.test',true,now(),now());
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
 SELECT 'odd-together','odd-together','odd-together','credential',password,now(),now() FROM public.account WHERE id='auth-parity';
INSERT INTO public.activities(id,user_id,source,sport,title,visibility,status,start_time,created_at,updated_at)
 SELECT ('0dd50000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,'odd-together','manual',sport,sport||' '||n,'private','active',at,now(),now()
 FROM (VALUES (4,'ride',timestamp '2026-05-11 18:00'),(3,'run','2026-05-11 18:00'),(2,'walk','2026-05-11 08:00:00.2'),(1,'run','2026-05-11 08:00:00.7'),
  (6,'strength','2026-05-12 08:00'),(5,'run','2026-05-12 08:00'),(8,'strength','2026-05-13 08:00'),(7,'strength','2026-05-13 08:00')) w(n,sport,at);
-- Three WHOOP cycles of one day began together. The first id is stored between the others,
-- so neither end of an index gives it by chance.
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('whoop','Whoop','fitness','oauth',now(),now()) ON CONFLICT(slug) DO NOTHING;
INSERT INTO public.integration_accounts(user_id,provider_slug,status,created_at,updated_at)
 VALUES('odd-together','whoop','connected',now(),now());
INSERT INTO public.whoop_cycles(id,user_id,external_id,start_time,end_time,timezone_offset,local_date,strain_state,recovery_state,recovery_score,created_at,updated_at)
 SELECT ('0dd60000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,'odd-together',n::text,'2026-05-12 05:00','2026-05-13 05:00','+00:00','2026-05-12','SCORED','SCORED',n*10,now(),now()
 FROM (VALUES(3),(1),(2)) c(n);
-- Two people in the middle of a workout. The first has older notes that are too long, with
-- a character of two units across the limit, and lifted eight exercises whose names differ
-- only in case. Nothing can read what the second one has done so far.
INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
 SELECT id,id,id||'@example.test',true,now(),now() FROM unnest(ARRAY['odd-notes','odd-content']) id;
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
 SELECT n,n,n,'credential',a.password,now(),now() FROM unnest(ARRAY['odd-notes','odd-content']) n, public.account a WHERE a.id='auth-parity';
INSERT INTO public.activities(id,user_id,source,sport,title,visibility,status,start_time,created_at,updated_at) VALUES
 ('0dd70000-0000-4000-8000-000000000001','odd-notes','manual','strength','Now','private','active',now(),now(),now()),
 ('0dd70000-0000-4000-8000-000000000002','odd-content','manual','strength','Now','private','active',now(),now(),now()),
 ('0dd70000-0000-4000-8000-000000000003','odd-notes','manual','strength','Before','private','active','2026-05-11 08:00',now(),now());
INSERT INTO public.fitness_live_workouts(user_id,title,notes,started_at,activity_id,document,updated_at) VALUES
 ('odd-notes','Now',repeat('n',3999)||'💪 and more',now(),'0dd70000-0000-4000-8000-000000000001','{"exercises":[]}',now()),
 ('odd-content','Now',NULL,now(),'0dd70000-0000-4000-8000-000000000002','{"exercises":"none"}',now());
INSERT INTO public.exercises(id,user_id,source,external_id,name,tracking_type,created_at,updated_at)
 VALUES('0dd70000-0000-4000-8000-000000000004','odd-notes','custom','curl','Curl','weight_reps',now(),now());
INSERT INTO public.activity_sets(activity_id,order_index,exercise_name,exercise_id,reps,weight_kg)
 SELECT '0dd70000-0000-4000-8000-000000000003',n,overlay('samecurl' PLACING upper(substr('samecurl',n,1)) FROM n FOR 1),'0dd70000-0000-4000-8000-000000000004',5,20+n
 FROM generate_series(1,8) n;
