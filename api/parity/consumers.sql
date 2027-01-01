-- Prepared work for the rehearsal of every background job. Only in a fresh copy
-- of the disposable database. The encrypted token is the public fixture of
-- integration_key.rs and never leaves the machine.
SET TIME ZONE 'UTC';
BEGIN;
INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
 SELECT n,CASE n WHEN 'fan' THEN 'Fan' WHEN 'friend' THEN 'Friend' ELSE 'Fixture' END,n||'@example.invalid',n='digest' OR n LIKE 'summary-%',now(),now()
 FROM unnest(ARRAY['owner','phone','friend','fan','digest','summary-1','summary-2','synced','polled-1','polled-2','polled-3','polled-4']) n;
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 SELECT p,p,'fixture','oauth',now(),now()
 FROM unnest(ARRAY['hevy','todoist','hardcover','github','whoop','strava','spotify','google-calendar']) p
 ON CONFLICT (slug) DO NOTHING;

-- One account whose four connections do real work.
INSERT INTO public.integration_accounts(user_id,provider_slug,external_account_id,status,created_at,updated_at)
 VALUES('owner','hevy',NULL,'connected',now(),now()),('owner','todoist','300','connected',now(),now()),
  ('owner','hardcover','29','connected',now(),now()),('owner','github',NULL,'connected',now(),now());
INSERT INTO public.integration_credentials(account_id,kind,access_token_enc,access_token_iv,expires_at,created_at,updated_at)
 SELECT id,CASE provider_slug WHEN 'hevy' THEN 'api_key' ELSE 'oauth' END,
  'vEwOaMN0Yssxzxs1VyZT0zmJYm8QZ8KTM5vIjl1L','Pd7i4iMz4P+4kM+L',now()+interval '1 hour',now(),now()
 FROM public.integration_accounts WHERE user_id='owner';
INSERT INTO public.integration_sync_state(account_id,created_at,updated_at)
 SELECT id,now(),now() FROM public.integration_accounts WHERE user_id='owner' AND provider_slug IN ('hevy','hardcover');
INSERT INTO public.exercises(id,user_id,source,external_id,name,tracking_type,created_at,updated_at)
 VALUES('00000000-0000-4000-8000-000000000099','owner','custom','userbench','Bench','weight_reps',now(),now());
INSERT INTO public.activities(id,user_id,source,sport,title,start_time,end_time,visibility,created_at,updated_at)
 VALUES('00000000-0000-4000-8000-000000000001','owner','manual','strength','Lift','2026-01-02 01:00','2026-01-02 01:15','private',now(),now());
INSERT INTO public.activity_sets(activity_id,order_index,exercise_name,exercise_id,weight_kg,reps)
 VALUES('00000000-0000-4000-8000-000000000001',0,'Bench','00000000-0000-4000-8000-000000000099',10,5);
INSERT INTO public.hevy_workout_exports(user_id,activity_id) VALUES('owner','00000000-0000-4000-8000-000000000001');
INSERT INTO public.task_projects(user_id,name,created_at,updated_at) VALUES('owner','First',now(),now());
INSERT INTO public.books(hardcover_book_id,title,created_at,updated_at)
 VALUES(99,'First',now(),now()),(101,'Second',now(),now());
INSERT INTO public.reading_entries(user_id,book_id,status,visibility,added_at,created_at,updated_at)
 SELECT 'owner',id,'read','private','2026-01-02',now(),now() FROM public.books WHERE hardcover_book_id=99;

-- A different number of accounts for every poll that ends without a credential,
-- so that its counts tell which poll ran.
INSERT INTO public.integration_accounts(user_id,provider_slug,status,created_at,updated_at)
 SELECT 'polled-'||n,p,'connected',now(),now()
 FROM (VALUES('spotify',1),('whoop',2),('strava',3),('google-calendar',4)) x(p,accounts)
 CROSS JOIN generate_series(1,4) n WHERE n<=accounts;
INSERT INTO public.integration_sync_state(account_id,created_at,updated_at)
 SELECT id,now(),now() FROM public.integration_accounts WHERE user_id LIKE 'polled-%';
INSERT INTO public.account_feature_flags(user_id,flag,enabled_at)
 SELECT id,'google_calendar',now() FROM public."user" WHERE id LIKE 'polled-%' OR id='synced';

-- A day without entries closes without an email. The hour is past seven.
INSERT INTO public.user_preferences(user_id,preferences,created_at,updated_at)
 VALUES('digest',jsonb_build_object('timezone',CASE WHEN extract(hour FROM now()) BETWEEN 8 AND 20 THEN 'UTC' ELSE 'Etc/GMT-12' END,
  'notifications','{"summaries":{"daily":true}}'::jsonb),now(),now());

-- Two accounts with a day of their own yesterday. Their summaries are off until
-- the rehearsal turns them on. The days around it belong in no message.
INSERT INTO public.user_preferences(user_id,preferences,fitness_weight_unit,fitness_distance_unit,created_at,updated_at)
 SELECT 'summary-'||n,jsonb_set(p.preferences,'{notifications,summaries,daily}','false'),'kg','km',now(),now()
 FROM public.user_preferences p CROSS JOIN generate_series(1,2) n WHERE p.user_id='digest';
CREATE TEMP TABLE days ON COMMIT DROP AS
 SELECT p.user_id,right(p.user_id,1)::int AS n,p.preferences->>'timezone' AS zone,
  (now() AT TIME ZONE (p.preferences->>'timezone'))::date-1 AS yesterday
 FROM public.user_preferences p WHERE p.user_id LIKE 'summary-%';
INSERT INTO public.activities(user_id,source,sport,title,start_time,duration_sec,created_at,updated_at)
 SELECT user_id,'manual','strength',title||' '||n,((yesterday+ago)+time '12:00') AT TIME ZONE zone AT TIME ZONE 'UTC',n*1800,now(),now()
 FROM days CROSS JOIN (VALUES('Too early',-1),('Lift',0),('Too late',1)) x(title,ago);
INSERT INTO public.nutrition_log_entries(user_id,local_date,logged_hour,entry_kind,food_name,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,created_at,updated_at)
 SELECT user_id,yesterday+ago,12,'quick_add','Meal',n*kcal,n*20,n*50,n*10,n*5,now(),now()
 FROM days CROSS JOIN (VALUES(400,0),(250,0),(900,-1),(900,1)) x(kcal,ago);
WITH e AS (
 INSERT INTO public.fitness_progress_entries(user_id,recorded_at,origin,created_at,updated_at)
  SELECT user_id,(yesterday+time '08:00') AT TIME ZONE zone AT TIME ZONE 'UTC','kamille',now(),now() FROM days
 RETURNING id,user_id)
INSERT INTO public.fitness_progress_measurements(entry_id,name,kind,value,unit,created_at)
 SELECT id,'Weight','weight',70.5+right(user_id,1)::int,'kg',now() FROM e;

INSERT INTO public.session(id,token,user_id,expires_at,created_at,updated_at)
 VALUES('phone','phone','phone',now()+interval '1 hour',now(),now());
INSERT INTO public.push_devices(id,user_id,session_id,token,environment)
 VALUES('00000000-0000-4000-8000-000000000010','phone','phone',repeat('a',64),'production');
INSERT INTO public.follow_requests(id,follower_id,followed_id)
 VALUES('00000000-0000-4000-8000-000000000011','friend','phone');
INSERT INTO public.notifications(id,user_id,kind,actor_id,data,created_at)
 VALUES('00000000-0000-4000-8000-000000000012','phone','followRequests','friend',
  '{"followRequestId":"00000000-0000-4000-8000-000000000011"}',now());
-- Two friends, and a workout that one of them can see.
INSERT INTO public.follows(follower_id,followed_id,created_at,updated_at)
 VALUES('fan','phone',now(),now()),('phone','fan',now(),now());
INSERT INTO public.activities(id,user_id,source,sport,title,visibility,created_at,updated_at)
 VALUES('00000000-0000-4000-8000-000000000013','phone','manual','run','Run','followers',now(),now());

-- One import in each state that a job of its own moves on.
INSERT INTO public.reading_imports(id,user_id,status,progress,rows,created_at,updated_at)
 VALUES('00000000-0000-4000-8000-000000000021','owner','preview','{"cursor":0,"total":1}',
  '{"unmatched":[{"rowNumber":1,"title":"Bad","invalidReason":"invalid"}]}',now(),now()),
 ('00000000-0000-4000-8000-000000000022','digest','running','{"cursor":0,"total":0}','[]',now(),now());
INSERT INTO public.watching_imports(id,user_id,status,confirm_generation,counts,created_at,updated_at)
 VALUES('00000000-0000-4000-8000-000000000023','owner','matching',0,'{}',now(),now()),
 ('00000000-0000-4000-8000-000000000024','digest','running',1,'{}',now(),now());
COMMIT;
