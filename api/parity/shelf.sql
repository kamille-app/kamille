BEGIN;
INSERT INTO public."user"(id,name,email,created_at,updated_at)
 VALUES('shelf','Fixture','shelf@example.invalid',now(),now());
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('hardcover','Hardcover','books','oauth',now(),now()) ON CONFLICT DO NOTHING;
WITH a AS (INSERT INTO public.integration_accounts(user_id,provider_slug,status,external_account_id,created_at,updated_at)
 VALUES('shelf','hardcover','connected','29',now(),now()) RETURNING id),
s AS (INSERT INTO public.integration_sync_state(account_id,mode,created_at,updated_at) SELECT id,'manual',now(),now() FROM a)
INSERT INTO public.integration_credentials(account_id,kind,access_token_iv,access_token_enc,created_at,updated_at)
 SELECT id,'oauth','old','encrypted',now(),now() FROM a;
INSERT INTO public.books(hardcover_book_id,title,created_at,updated_at) VALUES(99,'Fixture',now(),now());
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE g jsonb; e jsonb; p jsonb; result jsonb; remote jsonb; local0 jsonb;
BEGIN
 ASSERT NOT has_function_privilege('public.kamille_shelf_rows(text,text)','EXECUTE');
 ASSERT public.kamille_worker_shelf('shelf','start','{"trigger":"push"}') IS NULL;
 g:=public.kamille_worker_shelf('shelf','start','{"trigger":"manual"}');
 ASSERT g->>'user'='29';
 ASSERT public.kamille_worker_shelf('shelf','start','{"trigger":"manual"}')='{"busy":true}';
 ASSERT public.kamille_worker_shelf('shelf','local',g||jsonb_build_object('credential',gen_random_uuid())) IS NULL;
 ASSERT public.kamille_worker_shelf('other','local',g) IS NULL;
 remote:='{"status":"read","rating":4.5,"reviewHasSpoilers":false,"owned":false,"visibility":"private","addedOn":"2026-08-08"}';
 e:=g||'{"kind":"entry","book":99,"remote":"14","aliases":["99"]}'||jsonb_build_object('state',remote,'before',remote);
 result:=public.kamille_worker_shelf('shelf','save',e);
 ASSERT result IS NOT NULL;
 p:=g||'{"kind":"session","remote":"123","state":{"progressPages":12},"before":{"progressPages":12}}'||jsonb_build_object('parent',result);
 ASSERT public.kamille_worker_shelf('shelf','save',p) IS NOT NULL;
 local0:=public.kamille_worker_shelf('shelf','local',e);
 ASSERT local0#>>'{entry,state,rating}'='4.5';
 ASSERT local0#>>'{sessions,0,state,progressPages}'='12';
 ASSERT public.kamille_worker_shelf('shelf','outbox',e)='[]';
 ASSERT public.kamille_worker_shelf('shelf','prune',g||'{"ids":[]}')='{"empty":true}';
 ASSERT public.kamille_worker_shelf('shelf','finish',g||'{"cursor":{"complete":true},"full":true,"count":2,"failed":0}')='{}';
 ASSERT public.kamille_worker_shelf('shelf','save',p) IS NULL;
END $test$;
RESET ROLE;
UPDATE public.reading_entries SET version=version+1,review='Local' WHERE user_id='shelf';
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE g jsonb:=public.kamille_worker_shelf('shelf','start','{"trigger":"push"}'); row0 jsonb; d jsonb;
BEGIN
 ASSERT g->>'user'='29';
 row0:=public.kamille_worker_shelf('shelf','outbox',g||'{"kind":"entry"}')->0;
 ASSERT row0#>>'{state,review}'='Local';
 ASSERT public.kamille_worker_shelf('shelf','prune',g||'{"ids":["19"],"reads":{}}')='{"entries":0,"sessions":1}';
 d:=g||row0||'{"kind":"entry","expected":"14"}';
 ASSERT public.kamille_worker_shelf('shelf','check',d);
 ASSERT public.kamille_worker_shelf('shelf','ack',d||'{"version":1}') IS NULL;
 ASSERT public.kamille_worker_shelf('shelf','ack',d||jsonb_build_object('before',row0->'state')) IS NOT NULL;
 ASSERT public.kamille_worker_shelf('shelf','outbox',d)='[]';
END $test$;
ROLLBACK;
