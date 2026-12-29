BEGIN;
INSERT INTO public."user"(id,name,email,created_at,updated_at) VALUES
 ('report_a','A','report-a@example.invalid',now(),now()),('report_b','B','report-b@example.invalid',now(),now()),('report_c','C','report-c@example.invalid',now(),now());
SET LOCAL ROLE kamille_api_writer;
DO $w$
DECLARE
 a text:='report_a';
 k uuid:=gen_random_uuid();
 h text:=repeat('b',64);
 id uuid:=gen_random_uuid();
 d jsonb:='{"kind":"person","targetId":"report_b","reason":"spam","note":null,"alsoBlock":true}';
 r jsonb;
BEGIN
 r:=public.kamille_api_app_report(a,gen_random_uuid(),id,d,k,h,NULL);
 ASSERT r->>'status'='201' AND r->'answer'=jsonb_build_object('id',id,'alreadyReported',false,'isBlocked',true),r;
 r:=public.kamille_api_app_report(a,gen_random_uuid(),id,d,k,h,5);
 ASSERT r->>'replayed'='true',r;
 r:=public.kamille_api_app_report(a,gen_random_uuid(),gen_random_uuid(),d,gen_random_uuid(),h,NULL);
 ASSERT r->>'status'='200' AND r->'answer'->>'id'=id::text,r;
 r:=public.kamille_api_app_report(a,gen_random_uuid(),id,d||'{"targetId":"report_c"}',gen_random_uuid(),h,NULL);
 ASSERT r->>'code'='id_taken',r;
END $w$;
RESET ROLE;
DO $assert$
BEGIN
 ASSERT (SELECT count(*) FROM public.user_reports WHERE reporter_id='report_a')=1;
 ASSERT NOT EXISTS(SELECT FROM public.user_blocks WHERE blocker_id='report_a' AND blocked_id='report_c');
END $assert$;
ROLLBACK;
