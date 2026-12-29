BEGIN;
INSERT INTO public."user"(id,name,email,created_at,updated_at) VALUES ('app-reader','Reader','app-reader@example.invalid',now(),now());
INSERT INTO public.books(id,hardcover_book_id,title,page_count,created_at,updated_at)
 VALUES('51700000-0000-4000-8000-000000000001',916572,'Example',201,now(),now());
SET LOCAL ROLE kamille_api_writer;
DO $w$
DECLARE
 k uuid:=gen_random_uuid();
 a text:='app-reader';
 h text:=repeat('a',64);
 r jsonb;
BEGIN
 r:=public.kamille_api_set_book_status(a,gen_random_uuid(),916572,'51700000-0000-4000-8000-000000000001','currently_reading',NULL,current_date,NULL,gen_random_uuid(),h);
 ASSERT r->>'status'='201',r;
 r:=public.kamille_api_app_reading('other',gen_random_uuid(),916572,'edit','{"review":"other"}',k,h);
 ASSERT r->>'code'='not_found',r;
 r:=public.kamille_api_app_reading(a,gen_random_uuid(),916572,'edit','{"review":"hello","privateNotes":"personal","rating":3.5,"owned":true}',k,h);
 ASSERT r->>'replayed'='false',r;
 r:=public.kamille_api_app_reading(a,gen_random_uuid(),916572,'edit','{"review":"hello","privateNotes":"personal","rating":3.5,"owned":true}',k,h);
 ASSERT r->>'replayed'='true',r;
 r:=public.kamille_api_app_reading(a,gen_random_uuid(),916572,'progress','{"unit":"percent","value":50,"expectedVersion":22}',gen_random_uuid(),h);
 ASSERT r->>'code'='version_conflict',r;
 r:=public.kamille_api_app_reading(a,gen_random_uuid(),916572,'progress','{"unit":"percent","value":50}',gen_random_uuid(),h);
 ASSERT r->>'replayed'='false',r;
 ASSERT public.kamille_api_media_job(a,gen_random_uuid(),'hardcover-push','{}');
END $w$;
RESET ROLE;
DO $check$
BEGIN
 ASSERT EXISTS(SELECT FROM public.reading_entries WHERE user_id='app-reader' AND version=2 AND rating=3.5 AND owned AND review='hello' AND private_notes='personal');
 ASSERT EXISTS(SELECT FROM public.reading_sessions WHERE user_id='app-reader' AND version=2 AND progress_percent=50 AND progress_pages=101 AND progress_seconds IS NULL);
END $check$;
ROLLBACK;
