BEGIN;
INSERT INTO public."user"(id,name,email,created_at,updated_at) VALUES
 ('app-watch','Viewer','viewer@example.invalid',now(),now()),
 ('app-other','Other','other-viewer@example.invalid',now(),now());
INSERT INTO public.screen_titles(id,kind,tmdb_id,title,fetched_at,detail_fetched_at,created_at,updated_at)
 VALUES ('51700000-0000-4000-8000-000000000010','tv',916572,'Example',now(),now(),now(),now());
SET LOCAL ROLE kamille_api_writer;
DO $w$
DECLARE
 a text:='app-watch';
 k uuid:=gen_random_uuid();
 h text:=repeat('b',64);
 t uuid:='51700000-0000-4000-8000-000000000010';
 l uuid:='51700000-0000-4000-8000-000000000011';
 r jsonb;
BEGIN
 r:=public.kamille_api_app_watching(a,gen_random_uuid(),'probe',NULL,'{}',k,h);
 ASSERT r='{}',r;
 r:=public.kamille_api_mobile_watching(a,gen_random_uuid(),'add',t,'{"status":"watching"}',k,h);
 ASSERT r->>'status'='201',r;
 r:=public.kamille_api_app_watching(a,gen_random_uuid(),'probe',NULL,'{}',k,h);
 ASSERT r->>'replayed'='true' AND r->'result'->>'id'=t::text,r;
 r:=public.kamille_api_app_watching(a,gen_random_uuid(),'probe',NULL,'{}',k,repeat('c',64));
 ASSERT r->>'code'='idempotency_key_reused',r;
 r:=public.kamille_api_app_watching('app-other',gen_random_uuid(),'probe',NULL,'{}',k,h);
 ASSERT r='{}',r;
 r:=public.kamille_api_mobile_watching(a,gen_random_uuid(),'log',t,jsonb_build_object('id',l,'watchedOn',null,'review',null,'tags','[]'::jsonb),gen_random_uuid(),h);
 ASSERT r->>'status'='201',r;
 k:=gen_random_uuid();
 r:=public.kamille_api_app_watching('app-other',gen_random_uuid(),'subject',l,'{"seasonNumber":3}',k,h);
 ASSERT r->>'code'='not_found',r;
 r:=public.kamille_api_app_watching(a,gen_random_uuid(),'subject',l,'{"seasonNumber":3,"expectedVersion":9}',k,h);
 ASSERT r->>'code'='unexecuted',r;
 r:=public.kamille_api_app_watching(a,gen_random_uuid(),'subject',l,'{"seasonNumber":3,"expectedVersion":1}',k,h);
 ASSERT r->>'replayed'='false',r;
 r:=public.kamille_api_app_watching(a,gen_random_uuid(),'subject',l,'{"seasonNumber":3,"expectedVersion":1}',k,h);
 ASSERT r->>'replayed'='true',r;
END $w$;
RESET ROLE;
DO $check$
BEGIN
 ASSERT EXISTS(SELECT FROM public.watch_logs WHERE user_id='app-watch' AND version=2 AND log_target='season' AND season_number=3 AND watched_on IS NULL);
END $check$;
ROLLBACK;
