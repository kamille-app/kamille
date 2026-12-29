BEGIN;
INSERT INTO public."user"(id,name,email,created_at,updated_at) VALUES ('app-import','Reader','app-import@example.invalid',now(),now());
SET LOCAL ROLE kamille_api_writer;
DO $test$
DECLARE
 actor text:='app-import';
 source text;
 id uuid;
 k uuid;
 h text:=repeat('f',64);
 r jsonb;
 first_put jsonb;
 info jsonb:='{"bucket":"test","region":"local","httpBase":"https://example.invalid/test/","cdnBase":null,"day":"2026/12/23","sizeBytes":100}';
BEGIN
 FOREACH source IN ARRAY ARRAY['goodreads','letterboxd'] LOOP
 id:=gen_random_uuid();
 k:=gen_random_uuid();
 first_put:=public.kamille_api_app_import(actor,gen_random_uuid(),source,'upload',id,info,k,h);
 ASSERT first_put->>'replayed'='false' AND first_put->>'key' IS NOT NULL,first_put;
 r:=public.kamille_api_app_import(actor,gen_random_uuid(),source,'upload',gen_random_uuid(),info,k,h);
 ASSERT r=first_put||'{"replayed":true}'::jsonb,r;
 ASSERT public.kamille_api_app_import(actor,gen_random_uuid(),source,'upload',gen_random_uuid(),info,k,repeat('b',64))->>'code'='idempotency_key_reused';
 k:=gen_random_uuid();
 ASSERT public.kamille_api_app_import(actor,gen_random_uuid(),source,'prepare',id,'{}',k,h)->>'parse'='true';
 r:=public.kamille_api_import_upload(actor,gen_random_uuid(),source,id,'claim',info);
 r:=r||jsonb_build_object('parsed',CASE WHEN source='goodreads' THEN '{"source":"storygraph","fileBytes":100,"rows":[]}'::jsonb
 ELSE '{"fileName":"films.zip","fileBytes":100,"films":[],"counts":{"watches":0,"watchedWithoutDate":0,"ratings":0,"reviews":0,"unusedReviews":0,"likes":0,"watchlist":0,"favourites":0,"ignoredFiles":0,"unreadableRows":0,"truncatedReviews":0}}'::jsonb END);
 r:=public.kamille_api_app_import(actor,gen_random_uuid(),source,'save',id,r,k,h);
 ASSERT r->>'status'='201' AND r#>>'{result,id}'=id::text,r;
 ASSERT public.kamille_api_app_import(actor,gen_random_uuid(),source,'prepare',id,'{}',k,h)->>'replayed'='true';
 ASSERT public.kamille_api_app_import(actor,gen_random_uuid(),source,'prepare',id,'{}',gen_random_uuid(),h)->>'status'='201';
 ASSERT public.kamille_api_app_import(actor,gen_random_uuid(),source,'prepare',gen_random_uuid(),'{}',gen_random_uuid(),h)->>'code'='import_running';
 END LOOP;
END;
$test$;
RESET ROLE;
DO $check$
BEGIN
 ASSERT (SELECT count(*)=2 FROM public.kamille_import_dispatch WHERE actor='app-import');
 ASSERT (SELECT count(*)=2 FROM public.storage_erasures e JOIN public.storage_files f ON f.id=e.file_id WHERE f.user_id='app-import');
END;
$check$;
ROLLBACK;
