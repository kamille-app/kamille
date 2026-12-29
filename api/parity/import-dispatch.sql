-- No provider calls. Model two clients confirming the same preview and
-- the worker losing its Redis acknowledgement after the job was added.
BEGIN;
INSERT INTO public."user"(id,name,email,created_at,updated_at)
 VALUES ('import-test','Reader','dispatch@example.invalid',now(),now());
INSERT INTO public.reading_imports(id,user_id,status,source,progress,rows,created_at,updated_at)
 VALUES('41700000-0000-4000-8000-000000000001','import-test','preview','storygraph','{"cursor":0,"total":1}',
 '[{"rowNumber":1,"kind":"unmatched","title":"One","author":"Writer","rating":3.5,"review":"private","privateNotes":"private"}]',now(),now());
INSERT INTO public.watching_imports(id,user_id,status,counts,created_at,updated_at)
 VALUES('41700000-0000-4000-8000-000000000002','import-test','preview','{}',now(),now());
INSERT INTO public.screen_titles(id,kind,tmdb_id,title,episode_count,credits,fetched_at,created_at,updated_at)
 VALUES('41700000-0000-4000-8000-000000000003','tv',717171,'Show',9,'[{"name":" Director "}]',now(),now(),now());
INSERT INTO public.watching_import_films(import_id,key,position,payload,decision,match_state,watches)
 VALUES('41700000-0000-4000-8000-000000000002','show',1,
 '{"name":"Show","logs":[{"source":"diary","rating":9,"review":"private"}]}','not_found','done',1);
SET LOCAL ROLE kamille_api_writer;
DO $w$
DECLARE
 b uuid:='41700000-0000-4000-8000-000000000001';
 f uuid:='41700000-0000-4000-8000-000000000002';
 u text:='import-test';
 r jsonb;
BEGIN
 ASSERT public.kamille_api_import_command('other',gen_random_uuid(),'goodreads-discard',b,'{}')->>'code'='not_found';
 r:=public.kamille_api_import_command(u,gen_random_uuid(),'goodreads-match',b,'{"rowNumber":1,"hardcoverBookId":12}');
 ASSERT r#>>'{row,kind}'='new' AND r#>>'{row,rating}'='3.5' AND r::text NOT LIKE '%private%';
 ASSERT public.kamille_api_import_command(u,gen_random_uuid(),'goodreads-confirm',b,'{}')->>'code'='connect';
 ASSERT public.kamille_api_import_page('other',gen_random_uuid(),'letterboxd-films',f,'{}')->>'code'='not_found';
 ASSERT public.kamille_api_import_page('other',gen_random_uuid(),'goodreads-open',b,'{}')->>'code'='not_found';
 r:=public.kamille_api_import_page(u,gen_random_uuid(),'goodreads-open',b,'{}');
 ASSERT r#>>'{preview,rows,0,hasReview}'='true' AND r::text NOT LIKE '%private%' AND r#>>'{preview,counts,total}'='1';
 r:=public.kamille_api_import_page(u,gen_random_uuid(),'letterboxd-match',f,
     '{"key":"show","choice":"title","titleId":"41700000-0000-4000-8000-000000000003"}');
 ASSERT r#>>'{film,candidates,0,episodeCount}'='9' AND r#>>'{film,candidates,0,director}'='Director';
 r:=public.kamille_api_import_page(u,gen_random_uuid(),'letterboxd-films',f,'{}');
 ASSERT r->>'importableWatches'='1' AND r#>>'{needs,0,hasReview}'='true' AND r::text NOT LIKE '%private%';
 r:=public.kamille_api_import_page(u,gen_random_uuid(),'letterboxd-films',f,'{"section":"needs","after":1}');
 ASSERT r->'needs'='[]' AND r->>'needsCount'='1';
 r:=public.kamille_api_import_page(u,gen_random_uuid(),'letterboxd-list',NULL,'{}');
 ASSERT r#>>'{import,progress,total}'='1';
 FOR i IN 1..2 LOOP
   ASSERT public.kamille_api_import_command(u,gen_random_uuid(),'goodreads-confirm',b,'{"catalog":true}')->>'status'='running';
   ASSERT public.kamille_api_import_command(u,gen_random_uuid(),'letterboxd-confirm',f,'{}')->>'status'='running';
 END LOOP;
 ASSERT public.kamille_api_import_command(u,gen_random_uuid(),'letterboxd-discard',f,'{}')->>'code'='running';
 ASSERT NOT has_table_privilege('public.kamille_import_dispatch','SELECT,DELETE,UPDATE,INSERT');
END;
$w$;
RESET ROLE;
DO $count$
BEGIN
 ASSERT (SELECT count(*) FROM public.kamille_import_dispatch WHERE actor='import-test')=2;
END;
$count$;
SET LOCAL ROLE km_test_worker;
DO $delivery$
DECLARE
 t jsonb;
BEGIN
 t:=public.kamille_worker_import_dispatch(false,true,NULL);
 ASSERT t->>'job'='letterboxd-import' AND t#>>'{data,generation}'='1';
 ASSERT public.kamille_worker_import_dispatch(false,true,NULL) IS NULL;
 ASSERT public.kamille_worker_import_dispatch(false,true,gen_random_uuid())='{"removed":false}';
 ASSERT public.kamille_worker_import_dispatch(false,true,(t->>'lease')::uuid)='{"removed":true}';
 t:=public.kamille_worker_import_dispatch(true,false,NULL);
 ASSERT t->>'job'='goodreads-import' AND t->'data'='{"userId":"import-test","importId":"41700000-0000-4000-8000-000000000001"}';
 PERFORM set_config('test.original',t::text,true);
END;
$delivery$;
RESET ROLE;
UPDATE public.kamille_import_dispatch SET available_at=now() WHERE actor='import-test';
SET LOCAL ROLE km_test_worker;
DO $retry$
DECLARE
 first_attempt jsonb:=current_setting('test.original')::jsonb;
 retry jsonb:=public.kamille_worker_import_dispatch(true,false,NULL);
BEGIN
 ASSERT retry->'id'=first_attempt->'id' AND retry->'lease'<>first_attempt->'lease';
 ASSERT public.kamille_worker_import_dispatch(true,false,(first_attempt->>'lease')::uuid)='{"removed":false}';
 ASSERT public.kamille_worker_import_dispatch(true,false,(retry->>'lease')::uuid)='{"removed":true}';
END;
$retry$;
RESET ROLE;
INSERT INTO public."user"(id,name,email,created_at,updated_at)
 VALUES ('upload-test','Reader','staged@example.invalid',now(),now());
SET LOCAL ROLE kamille_api_writer;
DO $staged$
DECLARE
 id uuid:=gen_random_uuid();
 info jsonb:='{"bucket":"test","region":"local","httpBase":"https://example.invalid/test/","cdnBase":null,"day":"2026/12/23","sizeBytes":100}';
 first_claim jsonb;
 next_claim jsonb;
BEGIN
 PERFORM public.kamille_api_media_upload('upload-test',gen_random_uuid(),id,'goodreads',info);
 ASSERT public.kamille_api_import_upload('import-test',gen_random_uuid(),'goodreads',id,'claim',info)->>'code'='not_found';
 ASSERT public.kamille_api_import_upload('upload-test',gen_random_uuid(),'letterboxd',id,'claim',info)->>'code'='not_found';
 first_claim:=public.kamille_api_import_upload('upload-test',gen_random_uuid(),'goodreads',id,'claim',info);
 ASSERT first_claim->>'size'='100';
 ASSERT public.kamille_api_import_upload('upload-test',gen_random_uuid(),'goodreads',id,'claim',info)->>'code'='in_progress';
 PERFORM public.kamille_api_import_upload('upload-test',gen_random_uuid(),'goodreads',id,'release',first_claim);
 next_claim:=public.kamille_api_import_upload('upload-test',gen_random_uuid(),'goodreads',id,'claim',info);
 ASSERT public.kamille_api_import_upload('upload-test',gen_random_uuid(),'goodreads',id,'reject',first_claim)->>'code'='in_progress';
 ASSERT public.kamille_api_import_upload('upload-test',gen_random_uuid(),'goodreads',id,'save',
   next_claim||'{"parsed":{"source":"storygraph","fileBytes":100,"rows":[]}}'::jsonb)->>'id'=id::text;
 ASSERT public.kamille_api_import_upload('upload-test',gen_random_uuid(),'goodreads',id,'claim',info)->>'code'='used';
 id:=gen_random_uuid();
 PERFORM public.kamille_api_media_upload('upload-test',gen_random_uuid(),id,'letterboxd',info);
 first_claim:=public.kamille_api_import_upload('upload-test',gen_random_uuid(),'letterboxd',id,'claim',info);
 PERFORM public.kamille_api_import_upload('upload-test',gen_random_uuid(),'letterboxd',id,'reject',first_claim);
 ASSERT public.kamille_api_import_upload('upload-test',gen_random_uuid(),'letterboxd',id,'claim',info)->>'code'='rejected';
END;
$staged$;
RESET ROLE;
DO $saved$
BEGIN
 ASSERT (SELECT count(*)=2 FROM public.storage_erasures e JOIN public.storage_files f ON f.id=e.file_id
  WHERE f.user_id='upload-test' AND f.deleted_at IS NOT NULL AND e.reason=f.deleted_reason AND e.keys=ARRAY[f.key]);
 ASSERT (SELECT count(*)=1 FROM public.kamille_import_dispatch WHERE actor='upload-test' AND job='goodreads-match');
END;
$saved$;
ROLLBACK;
