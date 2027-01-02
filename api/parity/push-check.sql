SET TIME ZONE 'UTC';
BEGIN;
-- The badge counts these. The workers left one when they could not reach GitHub.
DELETE FROM public.notifications WHERE user_id='probe';
INSERT INTO public."user"(id,name,email,created_at,updated_at)
 VALUES ('other','Someone','other@example.invalid',now(),now());
INSERT INTO public.session(id,token,user_id,expires_at,created_at,updated_at)
 VALUES ('phone','phone','probe',now()+interval '1 hour',now(),now());
INSERT INTO public.push_devices(id,user_id,session_id,token,environment)
 VALUES ('00000000-0000-4000-8000-000000000010','probe','phone',repeat('a',64),'development');
INSERT INTO public.follow_requests(id,follower_id,followed_id)
 VALUES ('00000000-0000-4000-8000-000000000011','other','probe');
INSERT INTO public.notifications(id,user_id,kind,actor_id,data,created_at)
 VALUES ('00000000-0000-4000-8000-000000000012','probe','followRequests','other',
         '{"followRequestId":"00000000-0000-4000-8000-000000000011"}',now()),
        ('00000000-0000-4000-8000-000000000013','probe','syncFailures',null,'{"provider":"google-calendar"}',now()),
        ('00000000-0000-4000-8000-000000000014','other','syncFailures',null,'{"provider":"hevy"}',now()),
        ('00000000-0000-4000-8000-000000000015','probe','likes','other','{}',now()),
        ('00000000-0000-4000-8000-000000000016','probe','comments','other','{"commentId":"00000000-0000-4000-8000-000000000019"}',now()),
        ('00000000-0000-4000-8000-000000000017','probe','reconnectNeeded',null,'{"provider":"spotify"}',now());
CREATE FUNCTION pg_temp.message(i int) RETURNS jsonb LANGUAGE SQL AS $q$
 SELECT public.kamille_worker_push('00000000-0000-4000-8000-000000000010',
   ('00000000-0000-4000-8000-0000000000'||i)::uuid,(extract(epoch FROM now())*1000)::bigint);
$q$;
SET ROLE km_test_push;
DO $test$
BEGIN
 ASSERT pg_temp.message(12)->>'actor'='Someone';
 ASSERT pg_temp.message(NULL)->>'badge'='4';
 ASSERT pg_temp.message(13)->>'skipped'='gone';
 ASSERT pg_temp.message(14)->>'skipped'='gone';
 ASSERT pg_temp.message(15)->>'skipped'='taken_back';
 ASSERT pg_temp.message(16)->>'skipped'='taken_back';
 ASSERT pg_temp.message(17)->>'skipped'='taken_back';
 ASSERT public.kamille_worker_push('00000000-0000-4000-8000-000000000010',
    '00000000-0000-4000-8000-000000000012',0)->>'skipped'='too_old';
 ASSERT NOT has_table_privilege('public.push_devices','SELECT');
 ASSERT NOT has_function_privilege('public.kamille_worker_prune(text)','EXECUTE');
 ASSERT NOT public.kamille_worker_push_result('alert','Unregistered','00000000-0000-4000-8000-000000000010',repeat('a',64),now()-interval '1 day');
END;
$test$;
RESET ROLE;
DO $test$
BEGIN
 INSERT INTO public.user_blocks VALUES ('other','probe',now());
 ASSERT pg_temp.message(12)->>'skipped'='gone';
 ASSERT pg_temp.message(NULL)->>'badge'='1';
 DELETE FROM public.user_blocks;
 INSERT INTO public.user_preferences(user_id,preferences,created_at,updated_at)
    VALUES('probe','{"notifications":{"inApp":{"followRequests":false}}}',now(),now());
 ASSERT pg_temp.message(12)->>'skipped'='switched_off';
 DELETE FROM public.user_preferences WHERE user_id='probe';
 UPDATE public.follow_requests SET status='declined';
 ASSERT pg_temp.message(12)->>'skipped'='taken_back';
 UPDATE public.notifications SET read_at=now();
 ASSERT pg_temp.message(12)->>'skipped'='read';
 UPDATE public.session SET expires_at=now() WHERE id='phone';
 ASSERT pg_temp.message(NULL)->>'skipped'='no_device';
 ASSERT public.kamille_worker_push_result('alert','Unregistered','00000000-0000-4000-8000-000000000010',repeat('a',64),now());
 ASSERT NOT EXISTS(SELECT FROM public.push_devices WHERE session_id='phone');
 ASSERT EXISTS(SELECT FROM public.push_devices WHERE session_id='badge');
END;
$test$;
ROLLBACK;
