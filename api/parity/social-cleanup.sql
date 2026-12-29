-- Run only on the disposable worker cluster.
BEGIN;
SET LOCAL TIME ZONE 'UTC';
INSERT INTO public."user"(id,name,email,created_at,updated_at)
SELECT 'pair-'||n,'Test','pair-'||n||'@example.invalid',now(),now() FROM generate_series(1,4) n;
INSERT INTO public.notifications(user_id,actor_id,kind,created_at,dedupe_key)
VALUES ('pair-1','pair-2','followRequests',now(),'request:pair-2'),
       ('pair-2','pair-1','followRequests',now(),'request:pair-1'),
       ('pair-2','pair-3','followRequests',now(),'request:pair-3');
INSERT INTO public.kamille_api_social_effects(actor_id,recipient_id,event)
VALUES ('pair-1','pair-2','{"kind":"likes"}'),
       ('pair-2','pair-1','{"kind":"friend","effect":"decline"}'),
       ('pair-3','pair-4','{"kind":"report","target":"person","private":"never-return"}'),
       ('pair-1','pair-4','{"kind":"report","target":"person"}');
SET LOCAL ROLE km_test_worker;
DO $$
BEGIN
 IF public.kamille_worker_social_cleanup()<>2 THEN RAISE EXCEPTION 'order'; END IF;
 IF public.kamille_worker_social_cleanup()<>0 THEN RAISE EXCEPTION 'overtook an earlier effect'; END IF;
END $$;
RESET ROLE;
DO $$
BEGIN
 IF NOT EXISTS(SELECT FROM public.app_problems WHERE kind='user_report' AND name='person reported'
               AND error_type='Report' AND service='web' AND count=2 AND alerted_at IS NULL)
  THEN RAISE EXCEPTION 'report rollup'; END IF;
 DELETE FROM public.kamille_api_social_effects WHERE actor_id='pair-1' AND recipient_id='pair-2';
END $$;
SET LOCAL ROLE km_test_worker;
SELECT public.kamille_worker_social_cleanup();
RESET ROLE;
DO $$
BEGIN
 IF (SELECT count(*) FROM public.notifications WHERE user_id LIKE 'pair-%')<>2 OR
    EXISTS(SELECT FROM public.notifications WHERE user_id='pair-2' AND actor_id='pair-1') OR
    (SELECT array_agg(user_id) FROM public.kamille_api_effects WHERE user_id LIKE 'pair-%' AND action='badge')
       IS DISTINCT FROM ARRAY['pair-2']
  THEN RAISE EXCEPTION 'decline direction'; END IF;
END $$;
INSERT INTO public.kamille_api_social_effects(actor_id,recipient_id,event)
VALUES ('pair-2','pair-1','{"kind":"block","action":"add","changed":true}');
SET LOCAL ROLE km_test_worker;
SELECT public.kamille_worker_social_cleanup();
RESET ROLE;
DO $$
BEGIN
 IF (SELECT count(*) FROM public.notifications WHERE user_id LIKE 'pair-%')<>1 OR
    NOT EXISTS(SELECT FROM public.notifications WHERE user_id='pair-2' AND actor_id='pair-3') OR
    (SELECT count(*) FROM public.kamille_api_effects WHERE user_id LIKE 'pair-%' AND action='badge')<>2 OR
    EXISTS(SELECT FROM public.kamille_api_social_effects WHERE actor_id LIKE 'pair-%')
  THEN RAISE EXCEPTION 'block cleanup'; END IF;
END $$;
UPDATE public."user" SET email_verified=true WHERE id='pair-2';
INSERT INTO public.session(id,token,user_id,expires_at,created_at,updated_at)
 VALUES('pair','pair','pair-2',now()+interval '1 hour',now(),now());
INSERT INTO public.push_devices(id,user_id,session_id,token,environment)
 VALUES ('00000000-0000-4000-8000-000000000098','pair-2','pair',repeat('b',64),'production');
INSERT INTO public.feed_update_likes(update_key,owner_id,user_id,created_at)
 VALUES ('book:123','pair-2','pair-1',now()),('book:456','pair-2','pair-1',now());
INSERT INTO public.follow_requests(follower_id,followed_id) VALUES ('pair-1','pair-2');
INSERT INTO public.kamille_api_social_effects(actor_id,recipient_id,event)
SELECT follower_id,followed_id,jsonb_build_object('kind','friend','effect',jsonb_build_object('requestId',id,'email',true))
 FROM public.follow_requests WHERE follower_id='pair-1';
INSERT INTO public.kamille_api_social_effects(actor_id,recipient_id,event) VALUES
 ('pair-2','pair-1','{"kind":"friend","effect":"accept"}'),
 ('pair-1','pair-2','{"kind":"likes","updateKey":"book:123"}'),
 ('pair-1','pair-2','{"kind":"likes","updateKey":"book:123"}');
SET LOCAL ROLE km_test_worker;
DO $$
DECLARE item jsonb;
BEGIN
 item:=public.kamille_worker_social_alert(true);
 ASSERT item#>>'{mail,kind}'='followRequests' AND jsonb_array_length(item->'devices')=1;
 item:=public.kamille_worker_social_alert(true);
 ASSERT item->'mail'='null'::jsonb AND item->>'notice' IS NOT NULL;
 item:=public.kamille_worker_social_alert(true);
 ASSERT item#>>'{mail,kind}'='likes' AND item#>>'{mail,to}'='pair-2@example.invalid';
 item:=public.kamille_worker_social_alert(true);
 ASSERT item->'mail'='null'::jsonb AND item->'devices'='[]'::jsonb;
 ASSERT public.kamille_worker_social_alert(true) IS NULL;
END $$;
RESET ROLE;
INSERT INTO public.feed_update_comments(update_key,owner_id,user_id,body,created_at,updated_at)
 VALUES('book:123','pair-2','pair-1','Message',now(),now());
INSERT INTO public.kamille_api_social_effects(actor_id,recipient_id,event)
 SELECT user_id,owner_id,jsonb_build_object('kind','comments','updateKey',update_key,'commentId',id)
 FROM public.feed_update_comments WHERE owner_id='pair-2';
DO $$
DECLARE item jsonb;
BEGIN
 ASSERT NOT EXISTS(SELECT FROM public.notifications WHERE actor_id='pair-1' AND kind='followRequests');
 ASSERT (SELECT remaining FROM public.push_budgets WHERE user_id='pair-2') BETWEEN 18 AND 18.5;
 UPDATE public.push_budgets SET remaining=0 WHERE user_id='pair-2';
 item:=public.kamille_worker_social_alert(true);
 ASSERT item#>>'{mail,comment}'='Message' AND item->'devices'='[]'::jsonb AND item->>'notice' IS NOT NULL;
 INSERT INTO public.kamille_api_social_effects(actor_id,recipient_id,event)
 VALUES ('pair-1','pair-2','{"kind":"likes","updateKey":"book:removed"}');
 ASSERT public.kamille_worker_social_alert(true)='{}'::jsonb;
 FOR n IN 1..10 LOOP
   INSERT INTO public.feed_update_likes(update_key,owner_id,user_id,created_at)
    VALUES ('book:test'||n,'pair-2','pair-1',now());
   INSERT INTO public.kamille_api_social_effects(actor_id,recipient_id,event)
    VALUES ('pair-1','pair-2',jsonb_build_object('kind','likes','updateKey','book:test'||n));
   item:=public.kamille_worker_social_alert(false);
   ASSERT item->>'notice' IS NOT NULL AND (item->'mail'='null'::jsonb)=(n=10);
 END LOOP;
 ASSERT (SELECT count(*)=10 FROM public.notification_emails WHERE actor_id='pair-1' AND kind='likes' AND sent);
 INSERT INTO public.user_preferences(user_id,preferences,created_at,updated_at)
 VALUES ('pair-2','{"notifications":{"inApp":{"likes":false},"likes":false}}',now(),now());
 INSERT INTO public.kamille_api_social_effects(actor_id,recipient_id,event) VALUES
 ('pair-1','pair-2','{"kind":"likes","updateKey":"book:456"}');
 item:=public.kamille_worker_social_alert(true);
 ASSERT item->'mail'='null'::jsonb AND item->>'notice' IS NULL;
 INSERT INTO public.user_blocks(blocker_id,blocked_id,created_at) VALUES ('pair-2','pair-1',now());
 INSERT INTO public.kamille_api_social_effects(actor_id,recipient_id,event) VALUES
 ('pair-1','pair-2','{"kind":"friend","effect":"accept"}');
 ASSERT public.kamille_worker_social_alert(true)='{}'::jsonb;
END $$;
ROLLBACK;
