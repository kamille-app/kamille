BEGIN;
INSERT INTO public."user"(id,name,email,created_at,updated_at) VALUES
 ('rel_a','A','rel-a@example.invalid',now(),now()),('rel_b','B','rel-b@example.invalid',now(),now());
SET LOCAL ROLE kamille_api_writer;
DO $w$
DECLARE
 a text:='rel_a';
 b text:='rel_b';
 k uuid:=gen_random_uuid();
 h text:=repeat('a',64);
 r jsonb;
BEGIN
 r:=public.kamille_api_app_relationship(a,gen_random_uuid(),b,'accept',gen_random_uuid(),h,NULL);
 ASSERT r->>'code'='missing_request',r;
 r:=public.kamille_api_app_relationship(a,gen_random_uuid(),b,'add',k,h,NULL);
 ASSERT r='{"answer":{"relationship":"request_sent"},"replayed":false}',r;
 r:=public.kamille_api_app_relationship(b,gen_random_uuid(),a,'accept',gen_random_uuid(),h,NULL);
 ASSERT r->'answer'->>'relationship'='friends',r;
 r:=public.kamille_api_app_relationship(a,gen_random_uuid(),b,'add',k,h,NULL);
 ASSERT r='{"answer":{"relationship":"friends"},"replayed":true}',r;
 r:=public.kamille_api_app_relationship(b,gen_random_uuid(),a,'accept',gen_random_uuid(),h,NULL);
 ASSERT r->'answer'->>'relationship'='friends',r;
 k:=gen_random_uuid();
 r:=public.kamille_api_app_relationship(a,gen_random_uuid(),b,'block',k,h,8);
 ASSERT r->>'code'='limit',r;
 r:=public.kamille_api_app_relationship(a,gen_random_uuid(),b,'block',k,h,NULL);
 ASSERT r='{"answer":{"isBlocked":true},"replayed":false}',r;
 r:=public.kamille_api_app_relationship(a,gen_random_uuid(),b,'block',k,h,8);
 ASSERT r='{"answer":{"isBlocked":true},"replayed":true}',r;
 BEGIN
  PERFORM public.kamille_api_app_relationship(b,gen_random_uuid(),a,'add',gen_random_uuid(),h,NULL);
  RAISE EXCEPTION 'Block failed';
 EXCEPTION WHEN SQLSTATE 'K0004' THEN NULL;
 END;
 r:=public.kamille_api_app_relationship(a,gen_random_uuid(),b,'unblock',gen_random_uuid(),h,NULL);
 ASSERT r->'answer'->>'isBlocked'='false',r;
END $w$;
RESET ROLE;
DO $assert$
BEGIN
 ASSERT NOT EXISTS(SELECT FROM public.follows WHERE follower_id IN ('rel_a','rel_b'));
 ASSERT (SELECT count(*) FROM public.kamille_api_social_effects WHERE actor_id IN ('rel_a','rel_b') AND event->>'kind'='friend')=2;
END $assert$;
ROLLBACK;
