BEGIN;
INSERT INTO public."user"(id,name,email,created_at,updated_at)
 VALUES('whoop-fixture','Test','fitness@example.invalid',now(),now());
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('whoop','Whoop','fitness','oauth',now(),now()) ON CONFLICT DO NOTHING;
INSERT INTO public.integration_accounts(id,user_id,provider_slug,status,created_at,updated_at)
 VALUES('00000000-0000-4000-8000-000000000290','whoop-fixture','whoop','connected',now(),now());
INSERT INTO public.integration_credentials(account_id,kind,access_token_iv,created_at,updated_at)
 VALUES('00000000-0000-4000-8000-000000000290','oauth','old',now(),now());
SET LOCAL ROLE km_test_worker;
DO $fixture$
DECLARE a uuid:='00000000-0000-4000-8000-000000000290'; d jsonb; p jsonb; stats jsonb;
BEGIN
 ASSERT EXISTS(SELECT FROM public.kamille_worker_whoop_targets() WHERE ref=a AND mark IS NULL);
 d:=public.kamille_worker_whoop(a,'start','{}');
 ASSERT d->>'run' IS NOT NULL;
 ASSERT public.kamille_worker_whoop(a,'start','{}') IS NULL;
 ASSERT public.kamille_worker_whoop(a,'read',d)->>'iv'='old';
 ASSERT public.kamille_worker_whoop(a,'renew',d||'{"old":"old","refresh":"test","iv":"new","seconds":3600}'::jsonb) IS NOT NULL;
 ASSERT public.kamille_worker_whoop(a,'read',d)->>'iv'='new';
 p:='{"days":[{"external_id":"day","start_time":"2026-05-04T04:00:00Z","timezone_offset":"-04:00",
  "local_date":"2026-05-04","strain_state":"SCORED","sleep_state":"SCORED","sleep_external_id":"sleep",
  "naps":[],"workouts":[{"id":"one"}]}],"body":{"items":[{"kind":"weight","name":"Weight","value":70,"unit":"kg"}]},
  "skipped":0,"next":{"backfillComplete":true}}';
 stats:=public.kamille_worker_whoop(a,'save',d||p);
 ASSERT stats->>'inserted'='2';
 ASSERT public.kamille_worker_whoop(a,'save',d||p) IS NULL;
 d:=public.kamille_worker_whoop(a,'start','{}');
 ASSERT public.kamille_worker_whoop(a,'ranges',d||'{"start":"2026-04-01T00:00:00Z"}'::jsonb)#>>'{0,external_id}'='day';
 p:=p||'{"days":[{"external_id":"day","recovery_score":70,"naps":[],"workouts":[{"id":"two"}]}]}'::jsonb;
 ASSERT public.kamille_worker_whoop(a,'save',d||p) @> '{"updated":1,"inserted":0}';
 d:=public.kamille_worker_whoop(a,'start','{}');
 ASSERT public.kamille_worker_whoop(a,'save',d||p) @> '{"updated":0,"skipped":2}';
 d:=public.kamille_worker_whoop(a,'start','{}');
 ASSERT public.kamille_worker_whoop(a,'save',d||'{"credential":null}'::jsonb||p) IS NULL;
 ASSERT public.kamille_worker_whoop(a,'erase','{"mark":"newer"}') IS NULL;
 d:=public.kamille_worker_whoop(a,'start','{}');
 ASSERT public.kamille_worker_whoop(a,'error',d||'{"code":"failure"}'::jsonb) IS NOT NULL;
 ASSERT public.kamille_worker_poll_problem('whoop',ARRAY[(d->>'run')::uuid],false);
 ASSERT NOT public.kamille_worker_poll_problem('whoop',ARRAY[(d->>'run')::uuid],false);
END $fixture$;
RESET ROLE;
DO $fixture$
BEGIN
 ASSERT (SELECT recovery_score=70 AND sleep_external_id='sleep' AND jsonb_array_length(workouts)=2
   FROM public.whoop_cycles WHERE user_id='whoop-fixture');
 ASSERT (SELECT count(*)=1 FROM public.fitness_progress_entries WHERE user_id='whoop-fixture');
END $fixture$;
-- A day is the one the person woke up on. The caller's date is not taken: an
-- older binary sends the one on which the cycle began.
DO $fixture$
DECLARE a uuid:='00000000-0000-4000-8000-000000000290'; d jsonb; step jsonb; r record;
 cycle jsonb:='{"start_time":"2026-05-06T04:35:00Z","timezone_offset":"-05:00","local_date":"2026-05-05","strain_state":"SCORED"}';
 sleep jsonb:='{"sleep_external_id":"s","sleep_state":"SCORED","sleep_end":"2026-05-06T13:10:00Z"}';
 score jsonb:='{"recovery_state":"SCORED","recovery_score":70,"skin_temp_c":33.5}';
BEGIN
 FOR step IN SELECT * FROM jsonb_array_elements(jsonb_build_array(
   -- It began at 23:35 and has no sleep yet: the next day, which the sleep keeps.
   jsonb_build_object('id','night','row',cycle,'day','2026-05-06','inserted',1,'updated',0),
   -- The sleep comes in on its own, and the cycle again without it.
   jsonb_build_object('id','night','row',sleep,'day','2026-05-06','inserted',0,'updated',1),
   jsonb_build_object('id','night','row',cycle,'day','2026-05-06','inserted',0,'updated',0),
   jsonb_build_object('id','night','row',cycle||sleep,'day','2026-05-06','inserted',0,'updated',0),
   jsonb_build_object('id','night','row',cycle||'{"timezone_offset":"+12:00"}','day','2026-05-07','inserted',0,'updated',1),
   jsonb_build_object('id','night','row',cycle||'{"timezone_offset":"-0500"}','day','2026-05-06','inserted',0,'updated',1),
   -- 19:00, and then a sleep that ended before midnight: back to its own day.
   jsonb_build_object('id','early','row',cycle||'{"start_time":"2026-05-11T00:00:00Z"}','day','2026-05-11','inserted',1,'updated',0),
   jsonb_build_object('id','early','row',sleep||'{"sleep_end":"2026-05-11T04:30:00Z"}','day','2026-05-10','inserted',0,'updated',1),
   -- 17:59, and then a sleep that ended after midnight: on to the next day.
   jsonb_build_object('id','late','row',cycle||'{"start_time":"2026-05-12T22:59:00Z"}','day','2026-05-12','inserted',1,'updated',0),
   jsonb_build_object('id','late','row',sleep||'{"sleep_end":"2026-05-13T06:00:00Z"}','day','2026-05-13','inserted',0,'updated',1),
   -- Blood oxygen after the first sync is stored, once. Without it in the row
   -- the last value stays, and an explicit null clears it, as with skin_temp_c.
   jsonb_build_object('id','late','row',score,'spo2',NULL,'skin',33.5,'inserted',0,'updated',1),
   jsonb_build_object('id','late','row',score||'{"spo2":96.5}','spo2',96.5,'skin',33.5,'inserted',0,'updated',1),
   jsonb_build_object('id','late','row',score||'{"spo2":96.5}','spo2',96.5,'skin',33.5,'inserted',0,'updated',0),
   jsonb_build_object('id','late','row',score,'spo2',96.5,'skin',33.5,'inserted',0,'updated',0),
   jsonb_build_object('id','late','row',cycle||'{"start_time":"2026-05-12T22:59:00Z"}'||sleep||'{"sleep_end":"2026-05-13T06:00:00Z"}',
     'day','2026-05-13','spo2',96.5,'skin',33.5,'inserted',0,'updated',0),
   jsonb_build_object('id','late','row',score||'{"spo2":null,"skin_temp_c":null}','spo2',NULL,'skin',NULL,'inserted',0,'updated',1)))
 LOOP
   d:=public.kamille_worker_whoop(a,'start','{}');
   ASSERT public.kamille_worker_whoop(a,'save',d||jsonb_build_object('days',
       jsonb_build_array(step->'row'||jsonb_build_object('external_id',step->'id','naps','[]'::jsonb,'workouts','[]'::jsonb)),
     'body','{"items":[]}'::jsonb,'skipped',0,'next','{"backfillComplete":true}'::jsonb))
     @> jsonb_build_object('inserted',step->'inserted','updated',step->'updated'),step::text;
   SELECT local_date,spo2,skin_temp_c INTO r FROM public.whoop_cycles WHERE user_id='whoop-fixture' AND external_id=step->>'id';
   ASSERT r.local_date=(step->>'day')::date OR NOT step ? 'day',step::text||r::text;
   ASSERT NOT step ? 'spo2' OR (r.spo2 IS NOT DISTINCT FROM (step->>'spo2')::numeric
     AND r.skin_temp_c IS NOT DISTINCT FROM (step->>'skin')::numeric),step::text||r::text;
 END LOOP;
END $fixture$;
UPDATE public.integration_accounts SET status='revoked',settings='{"whoopErasurePending":"fresh"}',updated_at=now()-interval '20 minutes'
 WHERE user_id='whoop-fixture';
SET LOCAL ROLE km_test_worker;
DO $fixture$
DECLARE a uuid:='00000000-0000-4000-8000-000000000290';
BEGIN
 ASSERT EXISTS(SELECT FROM public.kamille_worker_whoop_targets() WHERE ref=a AND mark='fresh');
 ASSERT public.kamille_worker_whoop(a,'erase','{"mark":"old"}') IS NULL;
 ASSERT public.kamille_worker_whoop(a,'erase','{"mark":"fresh"}')='true';
END $fixture$;
RESET ROLE;
UPDATE public.integration_accounts SET external_account_id='old',status='connected' WHERE user_id='whoop-fixture';
INSERT INTO public.kamille_api_provider_jobs(id,user_id,provider,operation,cipher,nonce)
 VALUES(gen_random_uuid(),'whoop-fixture','whoop','link','ticket','iv');
SET LOCAL ROLE km_test_worker;
DO $fixture$
DECLARE j jsonb; data jsonb:='{"profile":"new","access":"new","iv":"n","refresh":"r","nonce":"rn","seconds":600,"scope":"offline"}';
BEGIN
 j:=public.kamille_worker_whoop_claim_link();
 ASSERT j->>'cipher'='ticket';
 ASSERT public.kamille_worker_whoop_claim_link() IS NULL;
 ASSERT public.kamille_worker_whoop_link((j->>'id')::uuid,data) IS NOT NULL;
 ASSERT public.kamille_worker_whoop_link((j->>'id')::uuid,data) IS NULL;
END $fixture$;
RESET ROLE;
DO $fixture$
BEGIN
 ASSERT NOT EXISTS(SELECT FROM public.whoop_cycles WHERE user_id='whoop-fixture');
 ASSERT NOT EXISTS(SELECT FROM public.fitness_progress_entries WHERE user_id='whoop-fixture');
 ASSERT EXISTS(SELECT FROM public.kamille_api_provider_jobs WHERE user_id='whoop-fixture' AND cipher IS NULL AND nonce IS NULL AND outcome->>'result'='ok');
END $fixture$;
INSERT INTO public.kamille_api_sync_jobs(account_id,generation,reason)
 SELECT id,gen_random_uuid(),'manual' FROM public.integration_accounts WHERE user_id='whoop-fixture';
INSERT INTO public.kamille_api_provider_jobs(id,user_id,provider,operation)
 VALUES(gen_random_uuid(),'whoop-fixture','whoop','unlink');
SET LOCAL ROLE km_test_worker;
DO $fixture$
DECLARE j jsonb; d jsonb; req jsonb;
BEGIN
 req:=public.kamille_worker_whoop_request();
 ASSERT req#>>'{grant,run}' IS NOT NULL;
 ASSERT public.kamille_worker_whoop_request() IS NULL;
 j:=public.kamille_worker_whoop_claim_link();
 d:=public.kamille_worker_whoop_link((j->>'id')::uuid,'null');
 ASSERT d->>'mark' IS NOT NULL;
 ASSERT public.kamille_worker_whoop((req->>'account')::uuid,'save',req->'grant') IS NULL;
 ASSERT public.kamille_worker_whoop((d->>'account')::uuid,'erase',d)='true';
END $fixture$;
ROLLBACK;
