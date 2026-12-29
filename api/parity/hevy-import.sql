BEGIN;
SET LOCAL TIME ZONE 'UTC';
UPDATE public.hevy_workout_exports SET posted_start='2026-01-02 01:00',posted_end='2026-01-02 01:15',posted_title='Lift',post_attempted_at='2026-01-02 01:16'
 WHERE activity_id='00000000-0000-4000-8000-000000000001';
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE ref uuid; g jsonb; w jsonb:='{"id":"new","start_time":"2026-01-02T01:00:00Z","end_time":"2026-01-02T01:15:00Z",
 "title":"Lift","exercises":[{"title":"Press","sets":[{"type":"warmup","weight_kg":25,"reps":5}]}]}';
BEGIN
 SELECT * INTO STRICT ref FROM public.kamille_worker_hevy_targets();
 g:=public.kamille_worker_hevy_sync(ref,'start','{}');
 ASSERT g->>'user'='h';
 ASSERT public.kamille_worker_hevy_sync(ref,'start','{}') IS NULL;
 ASSERT public.kamille_worker_hevy_sync(ref,'workouts',g||jsonb_build_object('value',w))='"export"';
 w:=w||'{"id":"older","start_time":"2026-01-01T01:00:00Z","end_time":"2026-01-01T01:15:00Z"}';
 ASSERT public.kamille_worker_hevy_sync(ref,'workouts',g||jsonb_build_object('value',w))='"inserted"';
 ASSERT public.kamille_worker_hevy_sync(ref,'workouts',g||jsonb_build_object('value',w))='"skipped"';
 ASSERT public.kamille_worker_hevy_sync(ref,'routines',g||jsonb_build_object('value',w))='"inserted"';
 ASSERT public.kamille_worker_hevy_sync(ref,'routines',g||jsonb_build_object('value',w))='"skipped"';
 w:=w||'{"title":"Lift 2"}';
 ASSERT public.kamille_worker_hevy_sync(ref,'routines',g||jsonb_build_object('value',w))='"updated"';
 ASSERT public.kamille_worker_hevy_sync(ref,'routine_folders',g||'{"value":{"id":1,"title":"A"}}')='{}';
 ASSERT public.kamille_worker_hevy_sync(ref,'folders_done',g||'{"value":["1"]}')='{}';
 ASSERT public.kamille_worker_hevy_sync(ref,'templates',g||'{"value":[{"id":"tt","name":"Squat","type":"weight_reps","primary":"quadriceps","secondary":[]}]}')='{}';
 ASSERT public.kamille_worker_hevy_sync(ref,'templates_done',g||'{"value":["tt"]}')='0';
 ASSERT public.kamille_worker_hevy_sync(ref,'save_body',g||'{"value":{"body":{"date":"2026-01-02","weight_kg":70},"items":[{"name":"Weight","kind":"weight","unit":"kg","value":70}]}}')='true';
 ASSERT public.kamille_worker_hevy_sync(ref,'measurements',g)#>>'{entries,2026-01-02,items,0,name}'='Weight';
 PERFORM set_config('probe.measurement',(public.kamille_worker_hevy_sync(ref,'measurements',g)#>'{entries,2026-01-02}')::text,true);
 PERFORM set_config('probe.grant',g::text,true);
 PERFORM set_config('probe.workout',w::text,true);
END $test$;
RESET ROLE;
UPDATE public.fitness_progress_entries SET updated_at=now()+interval '5 minutes' WHERE user_id='h';
UPDATE public.activities SET visibility='private' WHERE external_id='older';
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE g jsonb:=current_setting('probe.grant')::jsonb; ref uuid:=(g->>'account')::uuid;
BEGIN
 ASSERT public.kamille_worker_hevy_sync(ref,'workouts',g||jsonb_build_object('value',current_setting('probe.workout')::jsonb))='"updated"';
 ASSERT public.kamille_worker_hevy_sync(ref,'save_body',g||jsonb_build_object('value',
   current_setting('probe.measurement')::jsonb||'{"body":{"date":"2026-01-02","weight_kg":74}}'))='false';
 ASSERT public.kamille_worker_hevy_sync(ref,'finish',g||'{"value":{"failed":0,"changed":1,"passed":["new"],"cursor":{}}}')='{}';
 ASSERT public.kamille_worker_hevy_sync(ref,'workouts',g) IS NULL;
 PERFORM set_config('probe.grant',public.kamille_worker_hevy_sync(ref,'start','{}')::text,true);
END $test$;
RESET ROLE;
UPDATE public.integration_credentials SET access_token_iv='other' WHERE kind='api_key';
DO $test$
DECLARE g jsonb:=current_setting('probe.grant')::jsonb;
BEGIN
 ASSERT public.kamille_worker_hevy_sync((g->>'account')::uuid,'check',g) IS NULL;
 ASSERT NOT EXISTS(SELECT FROM public.activities WHERE external_id='new');
 ASSERT EXISTS(SELECT FROM public.hevy_workout_exports WHERE hevy_workout_id='new' AND import_passed_at IS NOT NULL);
 ASSERT EXISTS(SELECT FROM public.activities a JOIN public.activity_sets s ON s.activity_id=a.id WHERE a.external_id='older'
   AND a.visibility='private' AND s.set_type='warmup' AND a.title='Lift 2');
 ASSERT (SELECT count(*)=1 FROM public.fitness_routine_sets WHERE reps=5);
END $test$;
INSERT INTO public.kamille_api_provider_jobs(id,user_id,provider,operation,cipher,nonce)
 VALUES(gen_random_uuid(),'h','hevy','link','ticket','nonce');
SET LOCAL ROLE km_test_worker;
DO $test$
DECLARE j jsonb;
BEGIN
 j:=public.kamille_worker_hevy_claim_link();
 ASSERT j->>'user'='h' AND j->>'nonce'='nonce';
 ASSERT public.kamille_worker_hevy_claim_link() IS NULL;
 ASSERT public.kamille_worker_hevy_link((j->>'id')::uuid,'{"result":"ok","access":"new","iv":"new-iv"}');
 ASSERT NOT public.kamille_worker_hevy_link((j->>'id')::uuid,'{"result":"ok","access":"bad","iv":"bad"}');
END $test$;
RESET ROLE;
DO $test$
BEGIN
 ASSERT EXISTS(SELECT FROM public.integration_credentials c JOIN public.integration_sync_state s ON s.account_id=c.account_id
    WHERE c.kind='api_key' AND c.access_token_enc='new' AND c.access_token_iv='new-iv' AND s.cursor IS NULL);
 ASSERT EXISTS(SELECT FROM public.kamille_api_provider_jobs WHERE user_id='h' AND cipher IS NULL AND nonce IS NULL AND outcome='{"result":"ok"}');
END $test$;
ROLLBACK;
