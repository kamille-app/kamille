SET TIME ZONE 'UTC';
DO $test$
BEGIN
  ASSERT EXISTS(SELECT FROM public.kamille_api_mail_jobs WHERE user_id='digest-probe' AND claimed AND outcome @> '{"sent":false,"empty":true,"period":"monthly"}');
  ASSERT EXISTS(SELECT FROM public.screen_titles t JOIN public.watch_entries w ON w.title_id=t.id
    WHERE w.user_id='probe' AND t.tmdb_id=72221 AND t.title='Keep' AND t.overview IS NULL AND t.blanked_at IS NOT NULL);
  ASSERT NOT EXISTS(SELECT FROM public.kamille_api_social_effects WHERE actor_id='social-probe');
  ASSERT (SELECT count(*)=1 FROM public.notifications WHERE actor_id='social-probe' AND user_id='social-viewer' AND kind='followRequests');
  ASSERT (SELECT count(*)=1 AND bool_and(request_hash='keep') FROM public.api_idempotency_keys);
  ASSERT (SELECT count(*)=2 AND count(*) FILTER(WHERE kind='task' AND key='t99')=1 AND
     count(*) FILTER(WHERE kind='all_comments' AND key='')=1 FROM public.task_sync_log);
  ASSERT (SELECT count(*)=2 AND count(*) FILTER(WHERE status='running')=1 AND
     count(*) FILTER(WHERE started_at>now()-interval '40 days 1 hour')=1 FROM public.integration_sync_runs
    WHERE account_id='00000000-0000-4000-8000-000000000001');
  ASSERT EXISTS(SELECT FROM public.integration_sync_runs WHERE account_id='00000000-0000-4000-8000-000000000178'
    AND status='error' AND trigger='scheduled' AND error='Hevy sync failed');
  ASSERT EXISTS(SELECT FROM public.app_problems WHERE service='worker' AND name='hevy-poll' AND count=1);
  ASSERT (SELECT count(*)=1 AND bool_and(id='test1') FROM public.oauth_clients);
  ASSERT (SELECT count(*)=1 AND bool_and(id='test1') FROM public.verification);
  ASSERT (SELECT array_agg(id ORDER BY id)=ARRAY['badge','test0']::text[] FROM public.session);
  ASSERT (SELECT count(*)=1 AND bool_and(playlist_id='list1') FROM public.spotify_playlist_updates);
  ASSERT (SELECT count(*)=1 FROM public.feed_update_likes);
  ASSERT EXISTS (SELECT FROM public.feed_update_likes l JOIN public.spotify_playlist_updates p
                 ON l.update_key='spotify-playlist:' || p.id::text);
  ASSERT NOT EXISTS (SELECT FROM public.spotify_list_entries);
  ASSERT EXISTS (SELECT FROM public.integration_sync_state WHERE last_full_sync_at IS NULL);
  ASSERT NOT has_function_privilege('public','public.kamille_worker_prune(text)','EXECUTE');
END;
$test$;
SET ROLE km_test_worker;
DO $test$
BEGIN
  BEGIN
    PERFORM public.kamille_worker_prune('user');
    RAISE EXCEPTION 'unexpected success' USING ERRCODE='22000';
  EXCEPTION WHEN raise_exception THEN
    ASSERT SQLERRM='unknown maintenance rule';
  END;
  BEGIN
    PERFORM * FROM public.session;
    RAISE EXCEPTION 'unexpected table access';
  EXCEPTION WHEN insufficient_privilege THEN NULL;
  END;
END;
$test$;
RESET ROLE;
DO $test$
BEGIN
 ASSERT (SELECT count(*)=2 AND count(user_id)=1 AND count(erase_after)=1 FROM public.apple_health_connections);
 ASSERT (SELECT count(*)=402 FROM public.apple_health_streams);
 ASSERT (SELECT count(*)=10002 FROM public.apple_health_samples);
 ASSERT NOT has_function_privilege('public','public.kamille_worker_erase_health()','EXECUTE');
END;
$test$;
-- A failed delete rolls back that batch and defers only that connection.
CREATE FUNCTION pg_temp.reject_erase() RETURNS trigger LANGUAGE plpgsql AS $fn$
BEGIN
 RAISE EXCEPTION 'simulated failure';
END;
$fn$;
CREATE TRIGGER reject_erase BEFORE DELETE ON public.apple_health_samples
 FOR EACH ROW EXECUTE FUNCTION pg_temp.reject_erase();
UPDATE public.apple_health_connections SET erase_after=null WHERE user_id IS NULL;
DO $test$
BEGIN
 ASSERT (SELECT failed FROM public.kamille_worker_erase_health());
 ASSERT (SELECT erase_failures=1 AND erase_after=now()+interval '1 minute'
         FROM public.apple_health_connections WHERE user_id IS NULL);
 ASSERT NOT EXISTS (SELECT FROM public.kamille_worker_erase_health());
 ASSERT (SELECT count(*)=10002 FROM public.apple_health_samples);
END;
$test$;
-- No external weather queries. Test the schedule's read and write boundaries
-- after the peer has stopped, using only synthetic rounded locations.
-- One transaction, so that every step has the same day.
BEGIN;
INSERT INTO public.weather_locations(user_id,effective_from,name,latitude_tenths,longitude_tenths,created_at,updated_at)
 VALUES ('probe',current_date-1,'Old',1,1,now(),now()),('probe',current_date,'Current',20,0,now(),now());
SET ROLE km_test_worker;
DO $test$
DECLARE d jsonb;
BEGIN
 ASSERT (SELECT count(*)=1 AND bool_and(due AND lat=20 AND lon=0 AND yesterday=current_date-1)
         FROM public.kamille_worker_weather_plan());
 d:=jsonb_build_object('lat',20,'lon',0,'at',now(),'start',current_date-1,'offset',0,'days',
        jsonb_build_array(jsonb_build_object('day',current_date-1,'high',15),
          jsonb_build_object('day',current_date,'high',10),
          jsonb_build_object('day',current_date+7,'high',99)));
 PERFORM public.kamille_worker_weather_store(d);
 ASSERT (SELECT NOT due FROM public.kamille_worker_weather_plan());
 PERFORM public.kamille_worker_weather_store(jsonb_set(d,'{days,0,high}','99'));
 BEGIN
   PERFORM public.kamille_worker_weather_store(jsonb_set(d,'{lat}','123'));
   RAISE EXCEPTION 'accepted unrelated location';
 EXCEPTION WHEN invalid_parameter_value THEN NULL;
 END;
END;
$test$;
RESET ROLE;
DO $test$
BEGIN
 ASSERT (SELECT count(*)=2 AND bool_and(final=(date<current_date)) AND max(temperature_max_c)=15 FROM public.weather_days);
END;
$test$;
COMMIT;
DO $test$
BEGIN
 ASSERT (SELECT count(*)=1 AND bool_and(key='keep') FROM public.usage_counters);
 ASSERT (SELECT count(*)=1 AND bool_and(dedupe_key='keep') FROM public.notification_emails);
 ASSERT (SELECT count(*)=3 AND bool_and(reason='upload_abandoned' AND not_before=created_at+interval '15 minutes') FROM public.storage_erasures WHERE reason='upload_abandoned');
 ASSERT (SELECT array_agg(key ORDER BY key)=ARRAY['attached','corrupt','later','new','new.webp'] FROM public.storage_files WHERE deleted_at IS NULL AND filename NOT LIKE 'cover-%');
 ASSERT (SELECT array_agg(b.hardcover_book_id ORDER BY b.hardcover_book_id)=ARRAY[1,3,4,5]
   AND bool_and(f.user_id='probe' AND f.is_public AND f.status='verified' AND f.deleted_at IS NULL
     AND f.filename='cover-'||left(encode(sha256(convert_to(b.cover_source_url,'UTF8')),'hex'),32)
     AND (SELECT count(*) FROM public.storage_file_variants v WHERE v.file_id=f.id)=2)
   FROM public.books b JOIN public.storage_files f ON f.id=b.cover_file_id WHERE b.hardcover_book_id<>999);
 ASSERT EXISTS(SELECT FROM public.books b JOIN public.storage_files f ON f.id=b.cover_file_id
   WHERE b.hardcover_book_id=999 AND f.user_id IS NULL AND f.source='system' AND f.is_public AND f.status='verified'
     AND f.key LIKE 'catalog/books/%.jpg' AND (SELECT count(*) FROM public.storage_file_variants WHERE file_id=f.id)=2);
 ASSERT EXISTS(SELECT FROM public.media_catalog_progress WHERE stream='covers' AND turn=1 AND spent=1 AND status='ok');
 ASSERT NOT EXISTS(SELECT FROM public.storage_erasures WHERE keys[1] LIKE 'users/probe/integration/%jpg');
 ASSERT EXISTS(SELECT FROM public.books WHERE hardcover_book_id=101 AND title='Book' AND authors=ARRAY['Alice']
    AND page_count=200 AND subtitle='A subtitle' AND cover_source_url='https://example.invalid/cover-101'
    AND details_fetched_at='2026-01-03'::timestamp);
 ASSERT NOT EXISTS(SELECT FROM public.books WHERE hardcover_book_id=102);
 ASSERT EXISTS(SELECT FROM public.books WHERE hardcover_book_id=1 AND title='Updated' AND cover_file_id IS NOT NULL);
 ASSERT (SELECT status='expired' FROM public.nutrition_meal_photo_uploads);
END;
$test$;
DO $test$
BEGIN
 ASSERT EXISTS(SELECT FROM public.storage_erasures WHERE keys=ARRAY['expire','expire-small']);
END;
$test$;
DO $test$
BEGIN
 ASSERT (SELECT count(*)=1 AND bool_and(answer->>0='fresh') FROM public.kamille_api_operations), 'only the fresh operation stays';
 ASSERT NOT EXISTS(SELECT FROM public.kamille_api_effects), 'no effect waits';
 ASSERT EXISTS(SELECT FROM public.kamille_api_fitness_effects WHERE action='hevy' AND status='done' AND lease IS NULL), 'the Hevy export is done';
 ASSERT (SELECT count(*)=2 FROM public.kamille_api_fitness_effects WHERE action='link' AND status='done' AND lease IS NULL), 'both exercise links are done';
 ASSERT (SELECT count(*)=400 FROM public.activity_sets s JOIN public.exercises e ON e.id=s.exercise_id
         WHERE e.user_id='probe' AND e.external_id='auto:lunge plus' AND e.name='Lunge Plus'), '400 sets have the new exercise';
 ASSERT EXISTS(SELECT FROM public.activity_sets WHERE order_index=1 AND exercise_id='00000000-0000-4000-8000-000000000177'), 'the bench set has the exercise of Hevy';
 ASSERT EXISTS(SELECT FROM public.fitness_routine_items WHERE routine_id='00000000-0000-4000-8000-000000000179' AND exercise_id='00000000-0000-4000-8000-000000000177'), 'the routine has the exercise of Hevy';
 ASSERT EXISTS(SELECT FROM public.fitness_routine_items WHERE routine_id='00000000-0000-4000-8000-000000000180' AND exercise_id IS NULL), 'the routine of another account has none';
END;
$test$;
-- An operation stays for two minutes. In one transaction the time stands still.
BEGIN;
INSERT INTO public.kamille_api_operations(id,created_at)
 VALUES('00000000-0000-4000-8000-000000000097',now()-interval '2 minutes'),
  ('00000000-0000-4000-8000-000000000098',now()-interval '2 minutes 1 microsecond');
SET ROLE km_test_worker;
DO $test$
BEGIN
 ASSERT public.kamille_worker_expire_operations()=1, 'one operation is too old';
END;
$test$;
RESET ROLE;
DO $test$
BEGIN
 ASSERT (SELECT array_agg(right(id::text,2) ORDER BY id)=ARRAY['97','99'] FROM public.kamille_api_operations), 'the newer ones stay';
END;
$test$;
ROLLBACK;
BEGIN;
INSERT INTO public.kamille_api_effects(user_id,action,generation)
 VALUES('probe','badge','00000000-0000-4000-8000-000000000097');
SET ROLE km_test_push;
DO $test$
BEGIN
 ASSERT (SELECT count(*)=1 FROM public.kamille_worker_badges());
 -- A lost enqueue leaves the unacknowledged row leased.
 ASSERT NOT EXISTS(SELECT FROM public.kamille_worker_badges());
 ASSERT NOT has_function_privilege('public.kamille_worker_expire_operations()','EXECUTE');
END;
$test$;
RESET ROLE;
UPDATE public.kamille_api_effects SET available_at=now()-interval '1 second' WHERE action='badge';
DO $test$
BEGIN
 ASSERT (SELECT count(*)=1 FROM public.kamille_worker_badges());
 UPDATE public.kamille_api_effects SET generation=gen_random_uuid(),available_at=now() WHERE action='badge';
 PERFORM public.kamille_worker_ack_badge('probe','00000000-0000-4000-8000-000000000097');
 ASSERT (SELECT count(*)=1 FROM public.kamille_worker_badges());
END;
$test$;
ROLLBACK;
DO $test$
BEGIN
 ASSERT NOT EXISTS(SELECT FROM public.storage_file_variants WHERE key='gone-small');
 ASSERT (SELECT size_bytes=32 AND content_type='image/webp' FROM public.storage_files WHERE key='new.webp');
 ASSERT (SELECT count(*)=2 AND bool_and(variant IN ('small','medium') AND v.size_bytes IN (8,16))
    FROM public.storage_file_variants v JOIN public.storage_files f ON v.file_id=f.id WHERE f.key='new.webp');
 ASSERT EXISTS(SELECT FROM public.storage_erasures WHERE keys=ARRAY['old','previous-medium'] AND not_before=created_at+interval '15 minutes');
 ASSERT EXISTS(SELECT FROM public.storage_erasures WHERE keys=ARRAY['drop.webp','drop.webp.small.webp','drop.webp.medium.webp']);
 ASSERT (SELECT count(*)=3 FROM public.storage_file_variants v JOIN public.storage_files f ON v.file_id=f.id WHERE f.key='later');
 ASSERT (SELECT count(*)=3 AND bool_and(attempts=1 AND not_before=updated_at+interval '5 minutes')
         FROM public.storage_erasures WHERE keys[1] IN ('attached','mismatch','retry'));
END;
$test$;
BEGIN;
INSERT INTO public.integration_sync_runs(account_id,started_at,finished_at,status,trigger,stats,created_at,updated_at)
 VALUES('00000000-0000-4000-8000-000000000091',now()-interval '7 minutes',now()-interval '6 minutes','error','open','{"retryAfterSeconds":600}',now(),now());
INSERT INTO public.kamille_api_effects(user_id,action,generation)
 VALUES('probe','todoist-hook',gen_random_uuid()),('probe','todoist-open',gen_random_uuid());
SET ROLE km_test_worker;
DO $test$
BEGIN
 ASSERT (SELECT count(*)=2 AND bool_and(eligible=(kind='todoist-hook')) FROM public.kamille_worker_dispatch());
 ASSERT NOT EXISTS(SELECT FROM public.kamille_worker_dispatch());
 ASSERT NOT has_table_privilege('public.integration_accounts','SELECT');
END;
$test$;
RESET ROLE;
UPDATE public.integration_accounts SET deleted_at=now() WHERE provider_slug='todoist';
UPDATE public.kamille_api_effects SET available_at=now();
DO $test$
BEGIN
 ASSERT (SELECT count(*)=2 AND bool_and(NOT eligible) FROM public.kamille_worker_dispatch());
END;
$test$;
ROLLBACK;
DO $test$
BEGIN
 ASSERT EXISTS(SELECT FROM public.app_problems WHERE kind='job_failed' AND service='worker' AND name='unknown' AND count=1);
END;
$test$;
BEGIN;
SET ROLE km_test_push;
SELECT public.kamille_worker_failed('push-alert');
SELECT public.kamille_worker_failed('push-alert');
SELECT public.kamille_worker_failed('token@example.invalid');
RESET ROLE;
DO $test$
BEGIN
 ASSERT (SELECT sum(count)=2 FROM public.app_problems WHERE name='push-alert' AND service='worker');
 ASSERT NOT EXISTS(SELECT FROM public.app_problems WHERE name LIKE '%@%');
 ASSERT (SELECT sum(count)=2 FROM public.app_problems WHERE name='unknown' AND service='worker');
END;
$test$;
ROLLBACK;
BEGIN;
UPDATE public."user" SET account_type='admin',email_verified=false WHERE id='probe';
SET ROLE km_test_worker;
SELECT public.kamille_worker_failed('storage-erasure');
DO $t$
BEGIN
 ASSERT cardinality(public.kamille_worker_claim_alert('storage-erasure'))=0;
END;
$t$;
RESET ROLE;
UPDATE public."user" SET email_verified=true WHERE id='probe';
SET ROLE km_test_worker;
DO $t$
BEGIN
 ASSERT public.kamille_worker_claim_alert('storage-erasure')=ARRAY['probe@example.invalid'];
 ASSERT cardinality(public.kamille_worker_claim_alert('storage-erasure'))=0;
 ASSERT cardinality(public.kamille_worker_claim_alert('no-such-job'))=0;
 ASSERT NOT has_table_privilege('public.user','SELECT');
END;
$t$;
RESET ROLE;
INSERT INTO public.app_problems(kind,service,name,error_type,hour,first_seen,last_seen,alerted_at)
 SELECT 'job_failed','worker','other-'||n,'Error',date_trunc('hour',now()),now(),now(),now()
 FROM generate_series(1,10) n;
SET ROLE km_test_push;
SELECT public.kamille_worker_failed('push-badge');
DO $t$
BEGIN
 ASSERT cardinality(public.kamille_worker_claim_alert('push-badge'))=0;
END;
$t$;
RESET ROLE;
ROLLBACK;

BEGIN;
DO $$
DECLARE k uuid:='00000000-0000-0000-0000-00000000006f';
BEGIN
 ASSERT (SELECT notified_for=scheduled_for FROM nutrition_check_ins WHERE id=k);
 ASSERT (SELECT count(*)=1 FROM notifications WHERE user_id='probe' AND kind='checkInReady' AND data->>'checkInId'=k::text);
 ASSERT NOT public.kamille_worker_announce('probe',k,'2026-01-04');
 ASSERT (SELECT address IS NULL FROM public.kamille_worker_check_alert('probe',k,'2026-01-04','email'));
 UPDATE public."user" SET email_verified=true WHERE id='probe';
 ASSERT (SELECT address='probe@example.invalid' FROM public.kamille_worker_check_alert('probe',k,'2026-01-04','email'));
 UPDATE user_preferences SET preferences=preferences||'{"notifications":{"checkInReady":false}}'::jsonb WHERE user_id='probe';
 ASSERT (SELECT address IS NULL FROM public.kamille_worker_check_alert('probe',k,'2026-01-04','email'));
 ASSERT (SELECT address IS NULL AND cardinality(devices)=1 FROM public.kamille_worker_check_alert('probe',k,'2026-01-04','push'));
 ASSERT NOT EXISTS(SELECT FROM public.kamille_worker_check_alert('probe',k,'2026-01-11','push'));
 UPDATE nutrition_check_ins SET scheduled_for='2026-01-11';
 ASSERT NOT public.kamille_worker_announce('other',k,'2026-01-11');
 ASSERT NOT public.kamille_worker_announce('probe',k,'2026-01-04');
 DELETE FROM notifications WHERE user_id='probe';
 UPDATE user_preferences SET preferences=preferences||'{"notifications":{"inApp":{"checkInReady":false}}}'::jsonb WHERE user_id='probe';
 UPDATE nutrition_log_entries SET local_date=current_date-8;
 ASSERT (SELECT NOT due FROM public.kamille_worker_check_ins() WHERE recipient='probe');
 UPDATE nutrition_log_entries SET local_date=current_date;
 ASSERT (SELECT due FROM public.kamille_worker_check_ins() WHERE recipient='probe');
 ASSERT public.kamille_worker_announce('probe',k,'2026-01-11');
 ASSERT NOT EXISTS(SELECT FROM notifications WHERE user_id='probe');
END
$$;
ROLLBACK;
DELETE FROM public.user_preferences WHERE user_id='probe';
DELETE FROM public.notifications WHERE user_id='probe' AND kind='checkInReady';

BEGIN;
DO $$
DECLARE
 k uuid:='00000000-0000-4000-8000-000000000092';
 old uuid:=gen_random_uuid();
BEGIN
 ASSERT NOT EXISTS(SELECT FROM kamille_api_media_jobs WHERE action='hardcover-push');
 ASSERT NOT EXISTS(SELECT FROM kamille_api_sync_jobs WHERE reason='setup');
 ASSERT NOT EXISTS(SELECT FROM kamille_api_media_jobs WHERE action IN ('refresh-images','refresh-shows'));
 -- The Hardcover pump consumes the manual job, but cannot run without credentials.
 ASSERT NOT EXISTS(SELECT FROM kamille_api_sync_jobs WHERE reason='manual' AND account_id='00000000-0000-4000-8000-000000000093');
 ASSERT NOT EXISTS(SELECT FROM integration_sync_runs WHERE account_id='00000000-0000-4000-8000-000000000093');
 INSERT INTO kamille_api_sync_jobs(account_id,generation,reason) VALUES(k,old,'setup');
 ASSERT (SELECT count(*)=1 FROM kamille_worker_dispatch() WHERE kind='github-sync');
 UPDATE kamille_api_sync_jobs SET generation=gen_random_uuid() WHERE account_id=k;
 PERFORM kamille_worker_dispatched('probe','github-sync',old,k);
 ASSERT EXISTS(SELECT FROM kamille_api_sync_jobs WHERE account_id=k);
 UPDATE integration_accounts SET deleted_at=now() WHERE provider_slug='hardcover';
 INSERT INTO kamille_api_media_jobs(id,user_id,action,payload) VALUES(gen_random_uuid(),'probe','hardcover-push','{}');
 ASSERT (SELECT NOT eligible FROM kamille_worker_dispatch() WHERE kind='hardcover-push');
END
$$;
ROLLBACK;

BEGIN;
INSERT INTO public.kamille_api_fitness_effects(id,user_id,action,expires_at)
 VALUES('00000000-0000-4000-8000-000000000199','probe','link',now()+interval '1 minute');
INSERT INTO public.activity_sets(id,activity_id,order_index,exercise_name)
 VALUES('00000000-0000-4000-8000-000000000198','00000000-0000-4000-8000-000000000090',402,'Edited');
SET ROLE km_test_worker;
DO $links$
DECLARE j record; assignment jsonb;
BEGIN
 SELECT * INTO STRICT j FROM public.kamille_worker_link_claim();
 ASSERT NOT EXISTS(SELECT FROM public.kamille_worker_link_claim());
 ASSERT NOT has_table_privilege('public.activity_sets','UPDATE');
 assignment:=jsonb_build_object('kind','set','id','00000000-0000-4000-8000-000000000198',
  'parent','00000000-0000-4000-8000-000000000090','title','Edited','exercise','b106674c-11a1-5234-b070-3f51c2f58799');
 BEGIN
   PERFORM public.kamille_worker_link_apply(j.job,gen_random_uuid(),'[]');
   RAISE EXCEPTION 'accepted stale token';
 EXCEPTION WHEN raise_exception THEN
   IF SQLERRM <> 'stale exercise link' THEN RAISE; END IF;
 END;
 ASSERT public.kamille_worker_link_apply(j.job,j.token,jsonb_build_array(assignment))=0;
 assignment:=assignment || '{"exercise":"00000000-0000-4000-8000-000000000177","title":"Old title"}'::jsonb;
 ASSERT public.kamille_worker_link_apply(j.job,j.token,jsonb_build_array(assignment))=0;
 ASSERT public.kamille_worker_link_apply(j.job,j.token,jsonb_build_array(assignment || '{"title":"Edited"}'::jsonb))=1;
 ASSERT public.kamille_worker_link_apply(j.job,j.token,jsonb_build_array(assignment || '{"title":"Edited"}'::jsonb))=0;
END $links$;
RESET ROLE;
ROLLBACK;
DO $films$
BEGIN
 ASSERT (SELECT count(*)=26 FROM public.watch_logs WHERE user_id='import-fixture');
 ASSERT (SELECT status='done' AND summary->>'added'='26' FROM public.watching_imports WHERE user_id='import-fixture');
 ASSERT (SELECT status='preview' AND tmdb_searches=0 FROM public.watching_imports WHERE user_id='match-fixture');
 ASSERT (SELECT count(*)=26 AND bool_and(decision='matched') FROM public.watching_import_films WHERE import_id='00000000-0000-4000-8000-000000000201');
END $films$;
DO $books$
BEGIN
 ASSERT (SELECT status='preview' AND jsonb_array_length(rows)=201 AND rows#>>'{0,kind}'='new'
    AND rows#>>'{200,kind}'='already' FROM public.reading_imports WHERE user_id='match-fixture');
 ASSERT (SELECT status='done' AND summary @> '{"cursor":251,"unmatched":251}' FROM public.reading_imports WHERE user_id='import-fixture');
END $books$;
