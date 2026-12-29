BEGIN;
INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
 VALUES ('spotify-test','Fixture','spotify@example.invalid',true,now(),now());
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('spotify','Spotify','music','oauth',now(),now()) ON CONFLICT DO NOTHING;
INSERT INTO public.kamille_api_provider_jobs(id,user_id,provider,operation,cipher,nonce)
 SELECT gen_random_uuid(),'spotify-test','spotify','link','ticket','iv';
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE t jsonb:=public.kamille_worker_spotify_claim_link();
 d jsonb:='{"profile":"old","access":"a","refresh":"r","nonce":"n","iv":"i","seconds":60}';
BEGIN
 ASSERT NOT has_function_privilege('public.kamille_spotify_clear(uuid)','EXECUTE');
 ASSERT public.kamille_worker_spotify_link((t->>'id')::uuid,d);
 ASSERT NOT public.kamille_worker_spotify_link((t->>'id')::uuid,d);
END $test$;
RESET ROLE;
DELETE FROM public.kamille_api_provider_jobs WHERE user_id='spotify-test';
INSERT INTO public.kamille_api_provider_jobs(id,user_id,provider,operation,cipher,nonce)
 SELECT gen_random_uuid(),'spotify-test','spotify','link','ticket','iv';
SELECT set_config('test.spotify',id::text,true) FROM public.integration_accounts WHERE user_id='spotify-test';
WITH u AS (
 INSERT INTO public.spotify_playlist_updates(account_id,first_read_at,expires_at,playlist_id,day)
 VALUES(current_setting('test.spotify')::uuid,now(),now()+interval '1 day','p','2026-09-01') RETURNING id
)
INSERT INTO public.feed_update_likes(update_key,owner_id,user_id,created_at)
 SELECT 'spotify-playlist:'||id,'spotify-test','spotify-test',now() FROM u;
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE ref uuid:=current_setting('test.spotify')::uuid; g jsonb;
 t jsonb:=public.kamille_worker_spotify_claim_link();
 d jsonb:='{"profile":"new","access":"a","refresh":"r","nonce":"n","iv":"i","seconds":60}';
 p jsonb:='{"days":1,"cursor":{"after":30},"items":[{"kind":"track","id":"a","enc":"cipher","iv":"iv"}],"plays":[{"at":30,"id":"a","source":"party"}]}';
 l jsonb:='{"entries":[{"id":"a","list":"track","range":"short_term","position":0}]}';
BEGIN
 g:=public.kamille_worker_spotify(ref,'start','{}');
 ASSERT g->>'run' IS NOT NULL;
 ASSERT public.kamille_worker_spotify(ref,'start','{}') IS NULL;
 ASSERT public.kamille_worker_spotify(ref,'plays',p||g||jsonb_build_object('credential',gen_random_uuid())) IS NULL;
 ASSERT public.kamille_worker_spotify(ref,'plays',p||g)='1';
 ASSERT public.kamille_worker_spotify(ref,'plays',p||g||'{"days":30}')='0';
 ASSERT public.kamille_worker_spotify(ref,'lists',l||g)#>>'{0,added}'='1';
 ASSERT public.kamille_worker_spotify(ref,'lists',l||g)#>>'{0,added}'='0';
 ASSERT public.kamille_worker_spotify(ref,'missing',g||'{"skip":[]}')='[]';
 PERFORM set_config('test.g',g::text,true);
END $test$;
DO $test$
DECLARE ref uuid:=current_setting('test.spotify')::uuid; g jsonb:=current_setting('test.g')::jsonb;
 p jsonb:='{"playlist":"p","snapshot":"original","offset":0,"done":true,"entries":[{"kind":"track","id":"a","at":123}]}';
BEGIN
 ASSERT public.kamille_worker_spotify(ref,'page',p||g)='{}';
 ASSERT public.kamille_worker_spotify(ref,'page',p||g||'{"snapshot":"new","done":false}')='{}';
END $test$;
RESET ROLE;
DO $test$
BEGIN
 ASSERT (SELECT count(*)=1 FROM public.spotify_playlist_tracks WHERE account_id=current_setting('test.spotify')::uuid AND NOT staged);
 ASSERT (SELECT snapshot_id='original' AND staged_offset=1 FROM public.spotify_playlist_reads WHERE account_id=current_setting('test.spotify')::uuid);
END $test$;
INSERT INTO public.spotify_feed_settings(account_id,enabled_at,spotify_user_id) VALUES(current_setting('test.spotify')::uuid,now()-interval '1 day','me');
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE ref uuid:=current_setting('test.spotify')::uuid; g jsonb:=current_setting('test.g')::jsonb; info jsonb;
 p jsonb:='{"playlist":"p","snapshot":"new","offset":1,"done":true,"entries":[{"kind":"track","id":"b","at":124}]}';
BEGIN
 ASSERT public.kamille_worker_spotify(ref,'page',p||g)->>'added'='1';
 info:=public.kamille_worker_spotify(ref,'info',g);
 PERFORM set_config('test.info',info::text,true);
 ASSERT public.kamille_worker_spotify(ref,'refuse',p||g)='{}';
END $test$;
RESET ROLE;
UPDATE public.spotify_feed_settings SET enabled_at=now() WHERE account_id=current_setting('test.spotify')::uuid;
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE ref uuid:=current_setting('test.spotify')::uuid; g jsonb:=current_setting('test.g')::jsonb; info jsonb:=current_setting('test.info')::jsonb;
BEGIN
 ASSERT public.kamille_worker_spotify(ref,'feed',g||info||'{"playlist":"p","public":true,"snapshot":"stale"}')='{}';
END $test$;
RESET ROLE;
DO $test$
BEGIN
 ASSERT NOT EXISTS (SELECT FROM public.spotify_playlist_tracks WHERE account_id=current_setting('test.spotify')::uuid);
 ASSERT NOT EXISTS (SELECT FROM public.spotify_playlist_snapshots WHERE account_id=current_setting('test.spotify')::uuid);
END $test$;
SET LOCAL ROLE km_test_worker;
RESET ROLE;
DO $test$
BEGIN
 ASSERT (SELECT expires_at-first_read_at=interval '1 day' FROM public.spotify_items WHERE account_id=current_setting('test.spotify')::uuid);
 ASSERT (SELECT playlist_id='party' FROM public.spotify_play_sources WHERE account_id=current_setting('test.spotify')::uuid);
END $test$;
SELECT set_config('test.link',id::text,true) FROM public.kamille_api_provider_jobs WHERE user_id='spotify-test' AND outcome IS NULL;
SET LOCAL ROLE km_test_worker;
DO $test$
BEGIN
 ASSERT public.kamille_worker_spotify_link(current_setting('test.link')::uuid,'{"profile":"new","access":"a","refresh":"r","nonce":"n","iv":"i","seconds":60}');
 ASSERT public.kamille_worker_spotify(current_setting('test.spotify')::uuid,'read',current_setting('test.g')::jsonb) IS NULL;
END $test$;
RESET ROLE;
DO $test$
DECLARE ref uuid:=current_setting('test.spotify')::uuid;
BEGIN
 ASSERT NOT EXISTS(SELECT FROM public.spotify_items WHERE account_id=ref);
 ASSERT NOT EXISTS(SELECT FROM public.feed_update_likes WHERE owner_id='spotify-test');
 ASSERT EXISTS(SELECT FROM public.integration_accounts WHERE user_id='spotify-test' AND external_account_id='new' AND id<>ref);
END $test$;
ROLLBACK;
