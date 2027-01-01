-- The listener has exited. Verify generation-safe acknowledgments against the
-- actual worker functions, including a replacement arriving during delivery.
BEGIN;
SET LOCAL plpgsql.check_asserts = on;
DO $effects$
DECLARE
 first uuid;
 second uuid;
 shelf_actor text;
 job uuid := gen_random_uuid();
BEGIN
 SELECT version INTO STRICT first FROM public.kamille_worker_badges() WHERE recipient='auth-parity';
 ASSERT NOT EXISTS (SELECT FROM public.kamille_worker_badges());
 PERFORM public.kamille_api_enqueue('auth-parity',gen_random_uuid(),'badge');
 PERFORM public.kamille_worker_ack_badge('auth-parity',first);
 SELECT version INTO STRICT second FROM public.kamille_worker_badges() WHERE recipient='auth-parity';
 ASSERT first<>second;
 PERFORM public.kamille_worker_ack_badge('auth-parity',second);
 ASSERT NOT EXISTS (SELECT FROM kamille_api_effects WHERE action='badge' AND user_id='auth-parity');
 ASSERT (SELECT count(*)=1 FROM public.kamille_worker_dispatch()
          WHERE actor='auth-linked' AND kind='todoist-hook' AND eligible);
 ASSERT NOT EXISTS (SELECT FROM public.kamille_worker_dispatch() WHERE kind='todoist-hook');
 SELECT public.kamille_worker_shelf_request()->>'actor' INTO shelf_actor;
 ASSERT shelf_actor='auth-parity';
 ASSERT public.kamille_worker_shelf_request() IS NULL;

 -- One without the server, one each on the web's and the app's routes, and the one that
 -- direct/social_answers.rs deletes in the app.
 ASSERT (SELECT count(*)=4 FROM kamille_auth.erasures WHERE outcome='deleted');
 -- An already revoked session must invalidate a queued erasure proof.
 INSERT INTO public.session(id,user_id,token,created_at,updated_at,expires_at)
 VALUES ('closing-test','auth-parity','closing-test-token',now(),now(),now()+interval '1 hour');
 INSERT INTO kamille_auth.erasures(id,user_id,session_id,binding)
 VALUES (job,'auth-parity','closing-test',kamille_auth.erasure_binding('auth-parity','closing-test',job));
 DELETE FROM public.session WHERE id='closing-test';
 ASSERT kamille_auth.erase_account(job,'claim')='stale';
 ASSERT EXISTS(SELECT FROM public."user" WHERE id='auth-parity');
END $effects$;
ROLLBACK;
