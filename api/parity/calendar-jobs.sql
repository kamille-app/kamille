BEGIN;
SET LOCAL TIME ZONE 'UTC';
INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
 VALUES ('cal','Test','cal@example.invalid',true,now(),now()),('other','Test','other@example.invalid',true,now(),now());
INSERT INTO public.account_feature_flags(user_id,flag,enabled_at) VALUES ('cal','google_calendar',now());
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES ('google-calendar','Google Calendar','calendar','oauth',now(),now()) ON CONFLICT (slug) DO NOTHING;
INSERT INTO public.integration_accounts(id,user_id,provider_slug,status,created_at,updated_at)
 VALUES ('00000000-0000-4000-8000-000000000001','cal','google-calendar','connected',now(),now()),
        ('00000000-0000-4000-8000-000000000002','other','google-calendar','connected',now(),now());
INSERT INTO public.integration_credentials(account_id,kind,refresh_token_enc,refresh_token_iv,created_at,updated_at)
 SELECT id,'oauth','old','iv',now(),now() FROM public.integration_accounts;
INSERT INTO public.integration_sync_state(account_id,created_at,updated_at)
 SELECT id,now(),now() FROM public.integration_accounts;
INSERT INTO public.calendar_sources(account_id,user_id,google_calendar_id,name,access_role,is_primary,selected,created_at,updated_at)
 SELECT id,user_id,'main','Original','owner',true,true,now(),now() FROM public.integration_accounts;
INSERT INTO public.kamille_api_sync_jobs(account_id,generation,reason)
 SELECT id,gen_random_uuid(),'manual' FROM public.integration_accounts WHERE user_id='cal';
INSERT INTO public.kamille_api_provider_jobs(id,user_id,provider,operation)
 VALUES(gen_random_uuid(),'cal','google-calendar','calendar'),
       (gen_random_uuid(),'other','google-calendar','link');
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE ref uuid; rid uuid; ans jsonb; sid uuid; page jsonb;
BEGIN
 ASSERT (SELECT count(*)=1 FROM public.kamille_worker_calendar_targets());
 ASSERT public.kamille_worker_calendar_start('00000000-0000-4000-8000-000000000002') IS NULL;
 SELECT * INTO ref FROM public.kamille_worker_calendar_targets();
 ans:=public.kamille_worker_calendar_request();
 ASSERT ans->>'account'=ref::text AND ans->>'answer' IS NOT NULL;
 rid:=(ans#>>'{grant,run}')::uuid;
 ASSERT public.kamille_worker_calendar_step(ref,rid,'old','error','{"code":"failed"}')='{}'::jsonb;
 PERFORM public.kamille_worker_calendar_answer((ans->>'answer')::uuid,false);
 PERFORM public.kamille_worker_calendar_answer((ans->>'answer')::uuid,true);
 ans:=public.kamille_worker_calendar_request();
 ASSERT ans->>'account'=ref::text AND ans->>'answer' IS NULL;
 rid:=(ans#>>'{grant,run}')::uuid;
 ASSERT public.kamille_worker_calendar_step(ref,rid,'old','error','{"code":"failed"}')->>'to'='cal@example.invalid';
 ASSERT public.kamille_worker_calendar_request() IS NULL;
 rid:=(public.kamille_worker_calendar_start(ref)->>'run')::uuid;
 ASSERT rid IS NOT NULL AND public.kamille_worker_calendar_start(ref) IS NULL;
 PERFORM public.kamille_worker_calendar_step(ref,rid,'old','token','{"access":"enc","iv":"iv","refresh":"new","nonce":"iv2","type":"Bearer","seconds":3600}');
 ans:=public.kamille_worker_calendar_step(ref,rid,'new','sources','[{"google_calendar_id":"main","name":"New","is_primary":true,"access_role":"owner"},{"google_calendar_id":"work","name":"Work","is_primary":false,"access_role":"reader"}]');
 ASSERT ans='{"added":1,"updated":1,"removed":0}'::jsonb;
 sid:=(public.kamille_worker_calendar_step(ref,rid,'new','next','{"done":[]}')->>'id')::uuid;
 ASSERT sid IS NOT NULL;
 page:=jsonb_build_object('source',sid,'events','[{"google_event_id":"foo","title":"First","start_date":"2026-12-01","end_date":"2026-12-02","all_day":true,"status":"confirmed","busy":true}]'::jsonb);
 ASSERT public.kamille_worker_calendar_step(ref,rid,'new','events',page)->>'inserted'='1';
 ASSERT public.kamille_worker_calendar_step(ref,rid,'new','events',page)->>'skipped'='1';
 ASSERT public.kamille_worker_calendar_step(ref,rid,'new','events',jsonb_set(page,'{events,0,title}','"Second"'))->>'updated'='1';
 ASSERT public.kamille_worker_calendar_step(ref,rid,'new','events',jsonb_set(page,'{events}','[]'))->>'removed'='1';
 ASSERT public.kamille_worker_calendar_step(ref,rid,'new','next',jsonb_build_object('done',jsonb_build_array(sid),'summary','{}'::jsonb,'stats','{"failedCalendars":0}'::jsonb,'changes',3))='{}'::jsonb;
 ASSERT public.kamille_worker_calendar_step(ref,rid,'new','events',page) IS NULL;
 rid:=(public.kamille_worker_calendar_start(ref)->>'run')::uuid;
 ASSERT public.kamille_worker_calendar_step(ref,rid,'old','error','{"code":"auth"}') IS NULL;
 rid:=(public.kamille_worker_calendar_start(ref)->>'run')::uuid;
 ASSERT public.kamille_worker_calendar_step(ref,rid,'new','error','{"code":"rate"}')='{}'::jsonb;
 rid:=(public.kamille_worker_calendar_start(ref)->>'run')::uuid;
 ASSERT public.kamille_worker_calendar_step(ref,rid,'new','error','{"code":"failed"}')->>'to'='cal@example.invalid';
 rid:=(public.kamille_worker_calendar_start(ref)->>'run')::uuid;
 ASSERT public.kamille_worker_calendar_step(ref,rid,'new','error','{"code":"failed"}')='{}'::jsonb;
 rid:=(public.kamille_worker_calendar_start(ref)->>'run')::uuid;
 PERFORM public.kamille_worker_calendar_step(ref,rid,'new','error','{"code":"auth"}');
 ASSERT public.kamille_worker_calendar_problem(ARRAY[rid],false);
 ASSERT NOT public.kamille_worker_calendar_problem(ARRAY[rid],false);
 ASSERT public.kamille_worker_calendar_start(ref) IS NULL;
END $test$;
RESET ROLE;
DO $test$
BEGIN
 ASSERT EXISTS(SELECT FROM public.kamille_api_provider_jobs WHERE user_id='cal' AND outcome->>'result'='failed');
 ASSERT EXISTS(SELECT FROM public.kamille_api_provider_jobs WHERE user_id='other' AND NOT claimed);
 ASSERT NOT EXISTS(SELECT FROM public.kamille_api_sync_jobs);
 ASSERT (SELECT count(*)=2 AND bool_and(user_id='cal' AND data='{"provider":"google-calendar"}'::jsonb) FROM public.notifications);
 ASSERT (SELECT count(*)=1 FROM public.calendar_sources WHERE user_id='other' AND name='Original');
 ASSERT (SELECT count(*)=1 FROM public.integration_sync_runs WHERE status='ok' AND change_count=3);
END $test$;
-- A revoked grant must not leak the old primary calendar's events.
DELETE FROM public.kamille_api_provider_jobs WHERE user_id='cal';
INSERT INTO public.kamille_api_provider_jobs(id,user_id,provider,operation,cipher,nonce)
 VALUES(gen_random_uuid(),'cal','google-calendar','link','sealed','iv');
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE task jsonb; next_run jsonb; stored jsonb;
BEGIN
 task:=public.kamille_worker_calendar_claim_link();
 ASSERT task->>'user'='cal' AND task->>'cipher'='sealed' AND public.kamille_worker_calendar_claim_link() IS NULL;
 stored:='{"access":"encrypted","iv":"iv","refresh":"refresh","nonce":"nonce","type":"Bearer","seconds":3600,
  "scopes":["fixture"],"sources":[{"google_calendar_id":"new","name":"Replaced","access_role":"owner","is_primary":true}]}';
 next_run:=public.kamille_worker_calendar_link((task->>'id')::uuid,'ok',stored);
 ASSERT next_run#>>'{grant,run}' IS NOT NULL;
 ASSERT public.kamille_worker_calendar_link((task->>'id')::uuid,'ok',stored) IS NULL;
END $test$;
RESET ROLE;
DO $test$
BEGIN
 ASSERT (SELECT count(*)=1 AND bool_and(selected AND name='Replaced') FROM public.calendar_sources WHERE user_id='cal');
 ASSERT EXISTS(SELECT FROM public.kamille_api_provider_jobs WHERE user_id='cal' AND outcome->>'result'='ok' AND cipher IS NULL AND nonce IS NULL);
END $test$;
INSERT INTO public.kamille_api_provider_jobs(id,user_id,provider,operation) VALUES(gen_random_uuid(),'cal','google-calendar','unlink');
SET LOCAL ROLE km_test_worker;
SELECT public.kamille_worker_calendar_link((public.kamille_worker_calendar_claim_link()->>'id')::uuid,'ok','{}');
RESET ROLE;
DO $test$
BEGIN
 ASSERT NOT EXISTS(SELECT FROM public.calendar_sources WHERE user_id='cal');
 ASSERT NOT EXISTS(SELECT FROM public.integration_credentials c JOIN public.integration_accounts a ON a.id=c.account_id WHERE a.user_id='cal');
 ASSERT EXISTS(SELECT FROM public.integration_accounts WHERE user_id='cal' AND status='revoked' AND external_account_id IS NULL);
 ASSERT NOT EXISTS(SELECT FROM public.integration_sync_runs WHERE status='running');
 ASSERT NOT EXISTS(SELECT FROM public.notifications WHERE kind='reconnectNeeded');
END $test$;
ROLLBACK;
