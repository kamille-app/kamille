BEGIN;
SET LOCAL TIME ZONE 'UTC';
INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
 VALUES ('strava-test','Fixture','strava@example.invalid',true,now(),now());
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('strava','Strava','fitness','oauth',now(),now()) ON CONFLICT DO NOTHING;
INSERT INTO public.integration_accounts(user_id,provider_slug,status,created_at,updated_at)
 VALUES('strava-test','strava','connected',now(),now());
INSERT INTO public.integration_credentials(account_id,kind,access_token_enc,access_token_iv,created_at,updated_at)
 SELECT id,'oauth','test','iv',now(),now() FROM public.integration_accounts WHERE user_id='strava-test';
SELECT set_config('test.strava',id::text,true) FROM public.integration_accounts WHERE user_id='strava-test';
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE ref uuid:=current_setting('test.strava')::uuid; g jsonb; page jsonb:='{"recent":true,"items":[{"id":12,"start_date":"2026-01-02T00:00:00Z",
 "elapsed_time":720,"type":"TrailRun","distance":1000.8,"total_elevation_gain":30,"name":"Run"}]}';
BEGIN
 ASSERT NOT has_function_privilege('public.kamille_strava_activity(text,jsonb,boolean,boolean)','EXECUTE');
 g:=public.kamille_worker_strava(ref,'start','{}');
 ASSERT g->>'run' IS NOT NULL;
 ASSERT public.kamille_worker_strava(ref,'start','{}') IS NULL;
 ASSERT public.kamille_worker_strava(ref,'page',page||g||jsonb_build_object('run',gen_random_uuid())) IS NULL;
 ASSERT public.kamille_worker_strava(ref,'page',page||g)='["inserted"]';
 ASSERT public.kamille_worker_strava(ref,'page',page||g)='["skipped"]';
 ASSERT public.kamille_worker_strava(ref,'pending',g||'{"skip":[],"retry":[]}')='["12"]';
 ASSERT public.kamille_worker_strava(ref,'known',g||'{"id":"12"}') ? 'streams';
 PERFORM set_config('test.grant',g::text,true);
 PERFORM set_config('test.detail',((page#>'{items,0}')||'{"visibility":"everyone","streams":{"altitude":{"data":[10,20]}}}')::text,true);
END $test$;
RESET ROLE;
UPDATE public.activities SET visibility='private',hidden_by_admin_at=now() WHERE user_id='strava-test';
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE ref uuid:=current_setting('test.strava')::uuid; g jsonb:=current_setting('test.grant')::jsonb||'{"id":"12"}';
 w jsonb:=current_setting('test.detail')::jsonb;
BEGIN
 ASSERT public.kamille_worker_strava(ref,'detail',g||jsonb_build_object('detail',w))='"updated"';
 ASSERT public.kamille_worker_strava(ref,'detail',g||jsonb_build_object('detail',w-'streams'))='"updated"';
 ASSERT public.kamille_worker_strava(ref,'known',g)#>>'{streams,altitude,data,1}'='20';
 DECLARE p jsonb:=g||'{"photo":"new-1","position":0,"url":"https://example.invalid/image.jpg","meta":{"bucket":"test","mime":"image/jpeg","region":"test","httpBase":"https://example.invalid/","size":2000}}';
 reserved jsonb;
 BEGIN
   reserved:=public.kamille_worker_strava(ref,'photo_reserve',p);
   ASSERT reserved ? 'token';
   ASSERT public.kamille_worker_strava(ref,'photo_save',p||reserved||'{"variants":{"small":150}}') ? 'imported';
   ASSERT public.kamille_worker_strava(ref,'photo_check',p) ? 'stored';
 END;
 ASSERT public.kamille_worker_strava(ref,'comments',g||'{"items":[{"id":34,"text":"test"}]}')='{}';
 ASSERT public.kamille_worker_strava(ref,'kudos',g||'{"items":{"21":{"id":21}}}')='{}';
 ASSERT public.kamille_worker_strava(ref,'pending',g||'{"skip":[],"retry":[]}')='[]';
 ASSERT public.kamille_worker_strava(ref,'pending',g||'{"skip":[],"retry":["12"]}')='["12"]';
 ASSERT public.kamille_worker_strava(ref,'progress',g||'{"cursor":{"details":{"12":{"tries":1}}},"changed":["12"],"summary":{"v":1},
   "stats":{"inserted":1,"updated":0,"detailsFailed":0}}')='{}';
END $test$;
RESET ROLE;
DO $test$ BEGIN
 ASSERT (SELECT NOT is_public AND cdn_url IS NULL AND status='verified' FROM public.storage_files WHERE user_id='strava-test');
 ASSERT (SELECT visibility='private' AND sport='run' AND distance_m=1001 FROM public.activities WHERE user_id='strava-test');
 ASSERT (SELECT cursor#>>'{details,12,tries}'='1' FROM public.integration_sync_state WHERE account_id=current_setting('test.strava')::uuid);
END $test$;
INSERT INTO public.kamille_api_fitness_effects(id,user_id,action,activity_id,expires_at)
 SELECT gen_random_uuid(),user_id,'strava',id,now()+interval '20 seconds' FROM public.activities WHERE user_id='strava-test';
SET LOCAL ROLE km_test_worker;
DO $verify$
DECLARE t jsonb:=public.kamille_worker_strava_refresh('{}'); ref uuid:=(t->>'account')::uuid;
BEGIN
 ASSERT t->>'id'='12';
 ASSERT public.kamille_worker_strava_refresh('{}') IS NULL;
 ASSERT public.kamille_worker_strava(ref,'known',t||jsonb_build_object('lease',gen_random_uuid())) IS NULL;
 ASSERT public.kamille_worker_strava(ref,'known',t) ? 'streams';
 ASSERT public.kamille_worker_strava(ref,'note',t||'{"complete":true}')='{}';
 ASSERT public.kamille_worker_strava(ref,'gallery',t||'{"photos":["strava-12-next.jpg"]}')='{}';
 ASSERT public.kamille_worker_strava_refresh(t||'{"done":true,"imported":1,"failed":0}')='true';
 ASSERT public.kamille_worker_strava(ref,'known',t) IS NULL;
END $verify$;
RESET ROLE;
DO $verify$ BEGIN
 ASSERT EXISTS(SELECT FROM public.storage_erasures e JOIN public.storage_files f ON f.id=e.file_id
   WHERE f.user_id='strava-test' AND reason='strava_photo_replaced' AND cardinality(keys)=2);
END $verify$;
UPDATE public.integration_accounts SET status='revoked' WHERE user_id='strava-test';
SET LOCAL ROLE km_test_worker;
DO $test$ BEGIN
 ASSERT public.kamille_worker_strava(current_setting('test.strava')::uuid,'read',current_setting('test.grant')::jsonb) IS NULL;
END $test$;
RESET ROLE;
UPDATE public.integration_accounts SET status='connected',external_account_id='80' WHERE user_id='strava-test';
INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
 VALUES ('strava-other','Fixture','strava-other@example.invalid',true,now(),now());
INSERT INTO public.kamille_api_provider_jobs(id,user_id,provider,operation,cipher,nonce)
 VALUES(gen_random_uuid(),'strava-other','strava','link','ticket','iv');
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE ticket jsonb:=public.kamille_worker_strava_claim_link();
 d jsonb:='{"profile":"80","access":"a","iv":"n","refresh":"r","nonce":"rn","seconds":600}';
BEGIN
 ASSERT ticket->>'user'='strava-other';
 ASSERT public.kamille_worker_strava_link((ticket->>'id')::uuid,d) IS NOT NULL;
 ASSERT public.kamille_worker_strava_link((ticket->>'id')::uuid,d) IS NULL;
 ASSERT NOT public.kamille_worker_strava_may_revoke('80');
END $test$;
RESET ROLE;
DO $test$ BEGIN
 ASSERT EXISTS(SELECT FROM public.kamille_api_provider_jobs WHERE user_id='strava-other' AND outcome->>'result'='strava-in-use');
 ASSERT NOT EXISTS(SELECT FROM public.integration_accounts WHERE user_id='strava-other');
END $test$;
INSERT INTO public.kamille_api_provider_jobs(id,user_id,provider,operation,cipher,nonce)
 VALUES(gen_random_uuid(),'strava-test','strava','link','ticket','iv');
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE ticket jsonb:=public.kamille_worker_strava_claim_link();
 d jsonb:='{"profile":"81","access":"a","iv":"n","refresh":"r","nonce":"rn","seconds":600}';
BEGIN
 ASSERT public.kamille_worker_strava_link((ticket->>'id')::uuid,d)->>'athlete'='80';
 ASSERT public.kamille_worker_strava_may_revoke('80');
 ASSERT NOT public.kamille_worker_strava_may_revoke('81');
END $test$;
RESET ROLE;
DO $test$ BEGIN
 ASSERT NOT EXISTS(SELECT FROM public.activities WHERE user_id='strava-test');
 ASSERT NOT EXISTS(SELECT FROM public.strava_activity_kudos WHERE user_id='strava-test');
 ASSERT NOT EXISTS(SELECT FROM public.strava_activity_comments WHERE user_id='strava-test');
END $test$;
INSERT INTO public.kamille_api_provider_jobs(id,user_id,provider,operation)
 VALUES(gen_random_uuid(),'strava-test','strava','unlink');
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE ticket jsonb:=public.kamille_worker_strava_claim_link();
BEGIN
 ASSERT public.kamille_worker_strava_link((ticket->>'id')::uuid,'{}')->>'athlete'='81';
 ASSERT public.kamille_worker_strava_may_revoke('81');
END $test$;
RESET ROLE;
DO $test$ BEGIN
 ASSERT NOT EXISTS(SELECT FROM public.integration_credentials WHERE account_id=current_setting('test.strava')::uuid);
 ASSERT EXISTS(SELECT FROM public.kamille_api_provider_jobs WHERE user_id='strava-test' AND operation='unlink'
                AND outcome='{"result":"ok","activities":0,"files":0}');
END $test$;
UPDATE public.integration_accounts SET status='connected',external_account_id='83',
 settings=jsonb_build_object('stravaRevocationReported',now()-interval '2 days') WHERE user_id='strava-test';
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE ref uuid:=current_setting('test.strava')::uuid; t jsonb;
BEGIN
 ASSERT EXISTS(SELECT FROM public.kamille_worker_strava_reports() x WHERE x=ref);
 t:=public.kamille_worker_strava_report(ref,'probe','{}');
 ASSERT public.kamille_worker_strava_report(ref,'refused',t||'{"original":"another"}') IS NULL;
 ASSERT public.kamille_worker_strava_report(ref,'refused',t)->>'warn'='true';
 ASSERT public.kamille_worker_strava_report(ref,'warned',t)='{}';
 ASSERT public.kamille_worker_strava_report(ref,'refused',t)='{}';
END $test$;
RESET ROLE;
DO $test$ BEGIN
 ASSERT EXISTS(SELECT FROM public.integration_accounts WHERE user_id='strava-test' AND status='error' AND settings ? 'stravaRevocationWarned');
END $test$;
UPDATE public.integration_accounts SET settings=settings||jsonb_build_object('stravaRevocationWarned',now()-interval '7 days') WHERE user_id='strava-test';
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE ref uuid:=current_setting('test.strava')::uuid;
BEGIN
 ASSERT public.kamille_worker_strava_report(ref,'refused',public.kamille_worker_strava_report(ref,'probe','{}'))='{}';
END $test$;
RESET ROLE;
DO $test$ BEGIN
 ASSERT EXISTS(SELECT FROM public.integration_accounts WHERE user_id='strava-test' AND status='revoked' AND external_account_id IS NULL);
END $test$;
ROLLBACK;
