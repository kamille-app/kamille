BEGIN;
INSERT INTO public."user"(id,name,email,created_at,updated_at)
 VALUES ('library-test','Fixture','library@example.invalid',now(),now());
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('hardcover','Hardcover','books','oauth',now(),now()),('todoist','Todoist','tasks','oauth',now(),now()) ON CONFLICT DO NOTHING;
INSERT INTO public.integration_accounts(user_id,provider_slug,external_account_id,status,created_at,updated_at)
 SELECT 'library-test',p,'1','connected',now(),now() FROM unnest(ARRAY['todoist','hardcover']) p;
INSERT INTO public.integration_sync_state(account_id,cursor,created_at,updated_at)
 SELECT id,'{"pendingPush":{"x":12},"since":"old"}',now(),now() FROM public.integration_accounts WHERE user_id='library-test';
INSERT INTO public.integration_sync_runs(account_id,started_at,status,created_at,updated_at)
 SELECT id,now(),'running',now(),now() FROM public.integration_accounts WHERE user_id='library-test';
INSERT INTO public.reading_links(user_id,kind,local_id,remote_id,local_version,synced_at,created_at)
 VALUES('library-test','entry',gen_random_uuid(),'4',1,now(),now());
INSERT INTO public.kamille_api_provider_jobs(id,user_id,provider,operation,cipher,nonce)
 SELECT gen_random_uuid(),'library-test',p,'link','packet','once' FROM unnest(ARRAY['todoist','hardcover']) p;
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE t jsonb; d jsonb;
BEGIN
 FOR i IN 1..2 LOOP
   t:=public.kamille_worker_library_ticket();
   ASSERT t->>'cipher'='packet';
   d:='{"access":"encrypted","iv":"iv","seconds":3600,"type":"Bearer","scope":"one,two three","profile":"1"}';
   IF t->>'provider'='hardcover' THEN d:=d||'{"refresh":"encrypted","nonce":"iv","profile":"2"}'; END IF;
   ASSERT public.kamille_worker_library_connect((t->>'id')::uuid,d);
   ASSERT NOT public.kamille_worker_library_connect((t->>'id')::uuid,d);
 END LOOP;
 ASSERT public.kamille_worker_library_ticket() IS NULL;
END $test$;
RESET ROLE;
DO $test$
BEGIN
 ASSERT NOT EXISTS (SELECT FROM public.reading_links WHERE user_id='library-test');
 ASSERT NOT EXISTS(SELECT FROM public.integration_sync_runs r JOIN public.integration_accounts a ON a.id=r.account_id
   WHERE a.user_id='library-test' AND r.status='running');
 ASSERT (SELECT count(*)=2 FROM public.integration_accounts a JOIN public.kamille_api_sync_jobs j ON j.account_id=a.id
   WHERE a.user_id='library-test' AND a.scopes=ARRAY['one','two','three']);
 ASSERT (SELECT cursor='{"pendingPush":{"x":12}}' FROM public.integration_sync_state s JOIN public.integration_accounts a ON a.id=s.account_id
   WHERE a.user_id='library-test' AND a.provider_slug='todoist');
 ASSERT (SELECT cursor IS NULL FROM public.integration_sync_state s JOIN public.integration_accounts a ON a.id=s.account_id
   WHERE a.user_id='library-test' AND a.provider_slug='hardcover');
END $test$;
DELETE FROM public.kamille_api_provider_jobs WHERE user_id='library-test';
INSERT INTO public.kamille_api_provider_jobs(id,user_id,provider,operation) VALUES(gen_random_uuid(),'library-test','todoist','unlink');
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE t jsonb:=public.kamille_worker_library_ticket();
BEGIN
 ASSERT t#>>'{revoke,cipher}'='encrypted';
 ASSERT NOT public.kamille_worker_library_connect((t->>'id')::uuid,'{}');
END $test$;
RESET ROLE;
DO $test$
BEGIN
 ASSERT (SELECT a.status='revoked' AND c.id IS NULL AND s.id IS NULL FROM public.integration_accounts a
   LEFT JOIN public.integration_credentials c ON c.account_id=a.id LEFT JOIN public.integration_sync_state s ON s.account_id=a.id
   WHERE a.user_id='library-test' AND a.provider_slug='todoist');
 ASSERT NOT EXISTS(SELECT FROM public.kamille_api_provider_jobs WHERE user_id='library-test' AND outcome->>'result' IS DISTINCT FROM 'ok');
END $test$;
INSERT INTO public.todoist_links(user_id,kind,local_id,remote_id,local_version,synced_at,created_at)
 VALUES('library-test','task',gen_random_uuid(),'5',1,now(),now());
DELETE FROM public.kamille_api_provider_jobs WHERE user_id='library-test';
INSERT INTO public.kamille_api_provider_jobs(id,user_id,provider,operation,cipher,nonce)
 VALUES(gen_random_uuid(),'library-test','todoist','link','packet','nonce');
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE t jsonb:=public.kamille_worker_library_ticket();
BEGIN
 ASSERT public.kamille_worker_library_connect((t->>'id')::uuid,'{"access":"a","iv":"n","seconds":3600,"profile":"2"}');
END $test$;
RESET ROLE;
DO $test$
BEGIN
 ASSERT NOT EXISTS (SELECT FROM public.todoist_links WHERE user_id='library-test');
 ASSERT EXISTS (SELECT FROM public.task_sync_log WHERE user_id='library-test' AND kind='all_comments');
END $test$;
ROLLBACK;
