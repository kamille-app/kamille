INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
 VALUES ('h','Fixture','h@example.invalid',true,now(),now());
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('hevy','Hevy','fitness','api_key',now(),now()) ON CONFLICT (slug) DO NOTHING;
INSERT INTO public.integration_accounts(user_id,provider_slug,status,created_at,updated_at)
 VALUES('h','hevy','connected',now(),now());
INSERT INTO public.integration_credentials(account_id,kind,access_token_enc,access_token_iv,created_at,updated_at)
 SELECT id,'api_key','test','iv',now(),now() FROM public.integration_accounts WHERE user_id='h';
INSERT INTO public.integration_sync_state(account_id,mode,cursor,created_at,updated_at)
 SELECT id,'manual','{"exerciseTemplatesSyncedAt":"2026-01-01"}',now(),now() FROM public.integration_accounts WHERE user_id='h';
INSERT INTO public.activities(id,user_id,source,sport,title,start_time,end_time,visibility,created_at,updated_at)
 SELECT ('00000000-0000-4000-8000-00000000000'||i)::uuid,'h','manual','strength','Lift','2026-01-02 01:00:00.900','2026-01-02 01:15:00','private',now(),now() FROM generate_series(1,4) i;
INSERT INTO public.hevy_workout_exports(user_id,activity_id)
 SELECT user_id,id FROM public.activities WHERE user_id='h';
INSERT INTO public.exercises(id,user_id,source,external_id,name,tracking_type,created_at,updated_at)
 VALUES('00000000-0000-4000-8000-000000000099','h','custom','userbench','Bench','weight_reps',now(),now());
INSERT INTO public.activity_sets(activity_id,order_index,exercise_name,exercise_id,weight_kg,reps)
 SELECT id,0,'Bench','00000000-0000-4000-8000-000000000099',10,5 FROM public.activities WHERE user_id='h';
BEGIN;
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE aid uuid:='00000000-0000-4000-8000-000000000001'; t uuid:=gen_random_uuid(); d jsonb;
BEGIN
 ASSERT public.kamille_worker_hevy_export('other',aid,t,'claim','{}') IS NULL;
 d:=public.kamille_worker_hevy_export('h',aid,t,'claim','{}');
 ASSERT d->>'user'='h';
 ASSERT public.kamille_worker_hevy_export('h',aid,gen_random_uuid(),'claim','{}') IS NULL;
 ASSERT public.kamille_worker_hevy_export('h',aid,t,'put',d||'{"rev":2}')='false';
 ASSERT public.kamille_worker_hevy_export('h',aid,t,'post',d||'{"iv":"rotated"}') IS NULL;
 ASSERT public.kamille_worker_hevy_export('h',aid,t,'finish',d||'{"remote":"stale"}') IS NULL;
END $test$;
ROLLBACK;

-- Simulate an edit in flight. Preserve the accepted copy for the next PUT.
BEGIN;
SET LOCAL ROLE km_test_worker;
SELECT public.kamille_worker_hevy_export('h','00000000-0000-4000-8000-000000000001','00000000-0000-4000-8000-000000000008','claim','{}') IS NOT NULL;
RESET ROLE;
UPDATE public.hevy_workout_exports SET revision=2 WHERE user_id='h';
SET LOCAL ROLE km_test_worker;
DO $test$
BEGIN
 ASSERT public.kamille_worker_hevy_export('h','00000000-0000-4000-8000-000000000001','00000000-0000-4000-8000-000000000008',
   'finish','{"rev":1,"remote":"posted"}')='true';
END $test$;
RESET ROLE;
DO $test$
BEGIN
 ASSERT EXISTS(SELECT FROM public.hevy_workout_exports WHERE hevy_workout_id='posted' AND sent_revision=1 AND revision=2 AND status='pending');
END $test$;
ROLLBACK;
