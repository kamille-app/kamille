BEGIN;
SET LOCAL TIME ZONE 'UTC';
SET LOCAL ROLE km_test_worker;
DO $$
BEGIN
 ASSERT public.kamille_worker_catalog_claim('covers',721)='"disabled"';
 ASSERT public.kamille_worker_catalog_claim('covers',10)='"idle"';
 ASSERT public.kamille_worker_catalog_claim('hardcover',1)='"idle"';
END $$;
RESET ROLE;
INSERT INTO public.media_catalog_seeds(kind,external_id,priority,snapshot)
 VALUES ('book','9780000000000',1,current_date),('book','1111111111',2,current_date);
SET LOCAL ROLE km_test_worker;
DO $$
DECLARE ticket jsonb;
BEGIN
 ticket:=public.kamille_worker_catalog_claim('hardcover',12);
 ASSERT ticket->'isbns'='["1111111111","9780000000000"]';
 ASSERT public.kamille_worker_catalog_claim('hardcover',12)='"waiting"';
 ASSERT NOT public.kamille_worker_catalog_finish('hardcover',0,0,0);
 ASSERT public.kamille_worker_catalog_books(ticket,'{"1111111111":{"id":123,"title":"Title","authors":[]},"9780000000000":{"id":123,"title":"Title","authors":[]}}',false)=1;
 ASSERT public.kamille_worker_catalog_finish('hardcover',1,0,2);
 ASSERT NOT public.kamille_worker_catalog_finish('hardcover',1,0,8);
END $$;
RESET ROLE;
DO $$
DECLARE ticket jsonb;
BEGIN
 ASSERT (SELECT count(*)=2 AND count(distinct book_id)=1 AND bool_and(processed_at IS NOT NULL) FROM public.media_catalog_seeds);
 UPDATE public.books SET details_fetched_at=NULL WHERE hardcover_book_id=123;
 UPDATE public.media_catalog_progress SET next_at=now()-interval '1 second';
 ticket:=public.kamille_worker_catalog_claim('hardcover',12);
 ASSERT ticket->'ids'='[123]';
 ASSERT (SELECT quota_spare=1 AND spent=2 AND next_at>=least(now()::timestamp+interval '119 minutes',(current_date+1)::timestamp) FROM public.media_catalog_progress);
 ASSERT public.kamille_worker_catalog_books(ticket,NULL,true)=0;
 ASSERT NOT EXISTS(SELECT FROM public.books WHERE catalog_attempted_at IS NOT NULL);
 ASSERT public.kamille_worker_catalog_finish('hardcover',2,1800,7);
 ASSERT (SELECT quota_spare=1 AND status='paused' FROM public.media_catalog_progress);
 UPDATE public.media_catalog_progress SET next_at=now()-interval '1 second';
 ticket:=public.kamille_worker_catalog_claim('hardcover',12);
 ASSERT public.kamille_worker_catalog_books(ticket,'{}',false)=0;
 ASSERT EXISTS(SELECT FROM public.books WHERE catalog_attempted_at IS NOT NULL);
 ASSERT public.kamille_worker_catalog_finish('hardcover',3,0,0);
 UPDATE public.media_catalog_progress SET next_at=now()-interval '1 second';
 ASSERT public.kamille_worker_catalog_claim('hardcover',12)='"waiting"';
 INSERT INTO public.media_catalog_seeds(kind,external_id,priority,snapshot) VALUES ('book','0000000001',100,current_date);
 FOR i IN 1..3 LOOP
   UPDATE public.media_catalog_progress SET day=current_date-1,quota_day=current_date-1,next_at=now()-interval '1 second';
   ticket:=public.kamille_worker_catalog_claim('hardcover',12);
   ASSERT ticket->'isbns'='["0000000001"]';
   ASSERT public.kamille_worker_catalog_books(ticket,NULL,false)=0;
   ASSERT public.kamille_worker_catalog_finish('hardcover',i+3,300,NULL);
   ASSERT (SELECT priority=-i AND (processed_at IS NOT NULL)=(i=3) FROM public.media_catalog_seeds WHERE external_id='0000000001');
 END LOOP;
END $$;
ROLLBACK;

BEGIN;
SET LOCAL TIME ZONE 'UTC';
INSERT INTO public.media_catalog_seeds(kind,external_id,priority,snapshot)
 VALUES ('movie','101',1,current_date),('tv','102',2,current_date);
DO $$
DECLARE ticket jsonb; ref uuid; film jsonb:='{"title":"Film","parts":[{"name":"A","id":1,"role":"actor","idx":0},{"name":"A","id":1,"role":"director","idx":1}]}';
BEGIN
 ticket:=public.kamille_worker_catalog_claim('tmdb',10);
 ASSERT ticket->>'kind'='movie';
 ASSERT public.kamille_worker_catalog_screen(ticket,film,'ok')=1;
 ASSERT public.kamille_worker_catalog_finish('tmdb',1,0,NULL);
 ASSERT (SELECT count(*)=2 FROM public.screen_movie_credits);
 SELECT id INTO STRICT ref FROM public.screen_titles WHERE tmdb_id=101;
 UPDATE public.media_catalog_progress SET next_at=now()-interval '1 minute';
 ticket:=public.kamille_worker_catalog_claim('tmdb',10);
 ASSERT ticket->>'kind'='tv';
 ASSERT public.kamille_worker_catalog_screen(ticket,'{"title":"TV","seasons":[{"season_number":1,"name":"First"}]}','ok')=1;
 ASSERT (SELECT name='First' FROM public.screen_seasons);
 ASSERT public.kamille_worker_catalog_finish('tmdb',2,0,NULL);
 UPDATE public.screen_titles SET fetched_at=now()-interval '170 days',refresh_attempted_at=NULL WHERE id=ref;
 UPDATE public.media_catalog_progress SET next_at=now()-interval '1 minute';
 ticket:=public.kamille_worker_catalog_claim('tmdb',10);
 ASSERT ticket->>'id'=ref::text;
 UPDATE public.screen_titles SET detail_fetched_at=now()+interval '1 hour',title='Fresh' WHERE id=ref;
 ASSERT public.kamille_worker_catalog_screen(ticket,film,'ok')=0;
 ASSERT public.kamille_worker_catalog_finish('tmdb',3,0,NULL);
 UPDATE public.screen_titles SET fetched_at=now()-interval '181 days',detail_fetched_at=NULL WHERE id=ref;
 UPDATE public.media_catalog_progress SET next_at=now()-interval '1 minute';
 ticket:=public.kamille_worker_catalog_claim('tmdb',10);
 ASSERT public.kamille_worker_catalog_screen(ticket,NULL,'failed')=0;
 ASSERT (SELECT blanked_at IS NOT NULL AND title='Fresh' AND tmdb_id=101 FROM public.screen_titles WHERE id=ref);
 ASSERT NOT EXISTS(SELECT FROM public.screen_movie_credits);
END $$;
ROLLBACK;
