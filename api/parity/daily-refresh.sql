BEGIN;
SET LOCAL TIME ZONE 'UTC';
INSERT INTO public."user"(id,name,email,created_at,updated_at) VALUES ('viewer','Test','viewer@example.invalid',now(),now()),('viewer2','Test','viewer2@example.invalid',now(),now());
INSERT INTO public.reading_imports(user_id,source,status,progress,created_at,updated_at)
 SELECT 'viewer',source,'running','{}',now()-interval '2 hours',now()-interval '1 hour' FROM (VALUES ('storygraph'),('goodreads')) AS v(source);
INSERT INTO public.watching_imports(user_id,status,counts,created_at,status_entered_at,progressed_at,updated_at)
 SELECT CASE WHEN stamp=now() THEN 'viewer2' ELSE 'viewer' END,'matching','{}',now()-interval '1 hour',now()-interval '1 hour',stamp,stamp FROM (VALUES (now()-interval '40 minutes'),(now())) AS v(stamp);
INSERT INTO public.screen_titles(kind,tmdb_id,title,fetched_at,created_at,updated_at)
 SELECT 'tv',i,'Keep',now()-interval '183 days',now(),now() FROM generate_series(1,2) i;
INSERT INTO public.watch_entries(user_id,title_id,kind,status,created_at,updated_at)
 SELECT 'viewer',id,kind,'watching',now(),now() FROM public.screen_titles WHERE tmdb_id=1;
INSERT INTO public.screen_seasons(title_id,season_number,fetched_at,episodes_fetched_at)
 SELECT id,1,fetched_at,fetched_at FROM public.screen_titles;
INSERT INTO public.kamille_api_media_jobs(id,user_id,action,payload,available_at)
 SELECT gen_random_uuid(),'viewer','refresh-shows',jsonb_build_object('titleIds',jsonb_agg(id ORDER BY tmdb_id DESC)),now()-interval '1 minute'
 FROM public.screen_titles;
INSERT INTO public.kamille_api_media_jobs(id,user_id,action,payload,expires_at)
 VALUES(gen_random_uuid(),'viewer','search-books','{}',now()+interval '30 seconds'),
       (gen_random_uuid(),'viewer','goodreads-match','{}',now()+interval '30 seconds'),
       (gen_random_uuid(),'viewer','hardcover-push','{}',NULL);
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE first jsonb; second jsonb;
BEGIN
 first:=public.kamille_worker_watch_claim();
 ASSERT first->'ticket'='null'::jsonb;
 ASSERT public.kamille_worker_watch_claim() IS NULL;
 ASSERT NOT public.kamille_worker_watch_ack((first->>'job')::uuid,gen_random_uuid());
 ASSERT public.kamille_worker_watch_ack((first->>'job')::uuid,(first->>'lease')::uuid);
 second:=public.kamille_worker_watch_claim();
 ASSERT second#>>'{ticket,tmdb}'='1' AND second#>>'{ticket,detail}'='true';
 ASSERT public.kamille_worker_follow_seasons((second#>>'{ticket,id}')::uuid,now()::timestamp)=ARRAY[1];
 ASSERT NOT public.kamille_worker_watch_ack((first->>'job')::uuid,(first->>'lease')::uuid);
 ASSERT public.kamille_worker_watch_ack((second->>'job')::uuid,(second->>'lease')::uuid);
 ASSERT public.kamille_worker_watch_claim() IS NULL;
END $test$;
SELECT public.kamille_worker_expired_imports(true);
SELECT public.kamille_worker_expired_imports(true);
DO $$
DECLARE data jsonb; ticket jsonb; ref uuid; stamp timestamp;
BEGIN
 data:=public.kamille_worker_screen_sweep();
 ASSERT data->>'deleted'='1' AND jsonb_array_length(data->'titles')=1;
 ticket:=data->'titles'->0;
 ref:=(ticket->>'id')::uuid; stamp:=(ticket->>'stamp')::timestamp;
 ASSERT public.kamille_worker_catalog_screen(ticket,'{"title":"Refreshed","seasons":[{"season_number":1}]}','ok')=1;
 ASSERT public.kamille_worker_seasons(ref,stamp)=ARRAY[1];
 ASSERT public.kamille_worker_season(ref,1,stamp,'{"season_number":1,"episodes":[{"episode_number":1,"name":"Pilot"}]}');
 ASSERT NOT public.kamille_worker_season(ref,1,stamp-interval '1 second',NULL);
 PERFORM public.kamille_worker_tmdb_images('https://image.tmdb.org/t/p/','["w500"]','[]',stamp);
END $$;
RESET ROLE;
DO $$
BEGIN
 ASSERT (SELECT count(*)=3 AND bool_and(lease IS NULL) FROM public.kamille_api_media_jobs);
 ASSERT (SELECT count(*)=2 FROM public.reading_imports WHERE status='failed');
 ASSERT (SELECT count(*)=1 FROM public.watching_imports WHERE status='matching');
 ASSERT (SELECT count(*)=3 FROM public.notifications WHERE kind='importFinished');
 ASSERT EXISTS(SELECT FROM public.screen_episodes WHERE name='Pilot');
 ASSERT EXISTS(SELECT FROM public.tmdb_configuration WHERE id='images');
END $$;
ROLLBACK;
