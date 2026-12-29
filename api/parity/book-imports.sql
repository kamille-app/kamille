BEGIN;
INSERT INTO public."user"(id,name,email,created_at,updated_at) VALUES('book-fixture','Reader','reader@example.invalid',now(),now());
INSERT INTO public.books(hardcover_book_id,title,details_fetched_at,isbn_13,default_edition_id,created_at,updated_at)
 VALUES(71,'Bench',now(),'9781234567890',51,now(),now()),(72,'Other',now(),'9781234567891',52,now(),now()),
 (73,'Third',now(),'9781234567891',53,now(),now());
INSERT INTO public.reading_imports(id,user_id,status,source,progress,rows,created_at,updated_at) VALUES
 ('00000000-0000-4000-8000-000000000285','book-fixture','preview','storygraph','{"cursor":0,"total":5}',
 '{"unmatched":[{"rowNumber":1,"title":"Bench","isbn13":"9781234567890","privateNotes":"note","review":"review","rating":3.5,"dateStarted":"2026-02-01","exclusiveShelf":"paused"},
 {"rowNumber":2,"title":"Again","isbn13":"9781234567890","exclusiveShelf":"read"},
 {"rowNumber":3,"title":"Other","isbn13":"9781234567891","exclusiveShelf":"read","dateStarted":"2026-01-02","dateRead":"2026-01-06"},
 {"rowNumber":4,"title":"Bad","invalidReason":"invalid"},{"rowNumber":5,"title":"Unknown","exclusiveShelf":"to-read"}]}',now(),now());
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE ref uuid:='00000000-0000-4000-8000-000000000285'; d jsonb;
BEGIN
 ASSERT public.kamille_worker_books_next('other',ref,true) IS NULL;
 d:=public.kamille_worker_books_next('book-fixture',ref,true);
 ASSERT jsonb_array_length(d->'items')=5 AND d->'cached'='{"9781234567890":71}';
 ASSERT NOT (d->'items'->0 ? 'privateNotes');
 ASSERT NOT public.kamille_worker_books_match('book-fixture',ref,0,'[[1,71],[2,71],[3,72]]');
 ASSERT public.kamille_worker_books_next('book-fixture',ref,true) IS NULL;
END $test$;
RESET ROLE;
DO $test$
BEGIN
 ASSERT (SELECT rows#>>'{0,kind}'='new' AND rows#>>'{1,kind}'='already' AND rows#>>'{3,kind}'='invalid'
   AND rows#>>'{4,kind}'='unmatched' FROM public.reading_imports WHERE user_id='book-fixture');
END $test$;
UPDATE public.reading_imports SET status='running' WHERE user_id='book-fixture';
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE ref uuid:='00000000-0000-4000-8000-000000000285'; d jsonb;
BEGIN
 ASSERT public.kamille_worker_books_next('book-fixture',ref,false)->'items'='[]';
 ASSERT public.kamille_worker_books_apply('book-fixture',ref,1,'{"op":"import"}',false) IS NULL;
 d:=public.kamille_worker_books_apply('book-fixture',ref,0,'{"op":"import"}',true);
 ASSERT d->>'state'='done' AND d->>'covers'='true';
 ASSERT public.kamille_worker_books_apply('book-fixture',ref,0,'{"op":"import"}',true) IS NULL;
END $test$;
RESET ROLE;
DO $test$
BEGIN
 ASSERT (SELECT summary @> '{"imported":2,"already":1,"unmatched":1,"invalid":1,"cursor":5}' AND rows IS NULL FROM public.reading_imports WHERE user_id='book-fixture');
 ASSERT (SELECT count(*)=2 AND bool_and(import_source='storygraph' AND visibility='private') FROM public.reading_entries WHERE user_id='book-fixture');
 ASSERT EXISTS(SELECT FROM public.reading_entries WHERE user_id='book-fixture' AND status='paused' AND private_notes='note' AND review='review' AND rating=3.5);
 ASSERT EXISTS(SELECT FROM public.reading_sessions WHERE user_id='book-fixture' AND started_on='2026-02-01' AND finished_on IS NULL AND edition_id=51);
 ASSERT EXISTS(SELECT FROM public.reading_sessions WHERE user_id='book-fixture' AND started_on='2026-01-02' AND finished_on='2026-01-06' AND edition_id=52);
 ASSERT (SELECT count(*)=1 AND bool_and(data->>'source'='storygraph') FROM public.notifications WHERE user_id='book-fixture');
END $test$;
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('hardcover','Fixture','reading','oauth',now(),now()) ON CONFLICT DO NOTHING;
WITH a AS (INSERT INTO public.integration_accounts(user_id,provider_slug,status,created_at,updated_at)
 VALUES('book-fixture','hardcover','connected',now(),now()) RETURNING id)
INSERT INTO public.integration_credentials(account_id,kind,access_token_iv,created_at,updated_at)
 SELECT id,'oauth','old',now(),now() FROM a;
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE d jsonb;
BEGIN
 d:=public.kamille_worker_hardcover_access('book-fixture','read','{}');
 ASSERT d->>'renew'='true';
 ASSERT public.kamille_worker_hardcover_access('book-fixture','renew',
 jsonb_build_object('id',d->'id','old','old','iv','new','access','test','refresh','test','nonce','test','seconds',3600))='true';
 ASSERT public.kamille_worker_hardcover_access('book-fixture','lost',jsonb_build_object('id',d->'id','old','old')) IS NULL;
 ASSERT public.kamille_worker_hardcover_access('book-fixture','read','{}')->>'renew'='false';
 ASSERT public.kamille_worker_hardcover_access('book-fixture','lost',jsonb_build_object('id',d->'id','old','new'))='true';
 ASSERT public.kamille_worker_hardcover_access('book-fixture','read','{}') IS NULL;
END $test$;
ROLLBACK;
