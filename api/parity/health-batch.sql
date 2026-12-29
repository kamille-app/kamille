BEGIN;
INSERT INTO public."user"(id,name,email,created_at,updated_at) VALUES ('health-fixture','Test','health@example.invalid',now(),now());
CREATE ROLE km_health_writer;
GRANT EXECUTE ON FUNCTION public.kamille_api_health_batch(text,uuid,uuid,jsonb) TO km_health_writer;
INSERT INTO public.apple_health_connections(user_id,public_id) VALUES('health-fixture','00000000-0000-0000-0000-000000000001');
SET LOCAL ROLE km_health_writer;
DO $$
DECLARE u text:='health-fixture'; c uuid:='00000000-0000-0000-0000-000000000001';
 s jsonb:='{"streams":[{"identity_json":"alpha","kind":"quantity","type":"Test","source":{}}],
 "samples":[{"uuid":"00000000-0000-0000-0000-000000000002","stream":0,"start_at":"2026-01-01T00:00:00Z","value":33,"series":[[0,2,33],[2,1,30]]}],"deleted":[]}';
BEGIN
 ASSERT NOT has_table_privilege('public.apple_health_samples','SELECT');
 ASSERT public.kamille_api_health_batch('other',gen_random_uuid(),c,s)->>'code'='not_connected';
 ASSERT public.kamille_api_health_batch(u,gen_random_uuid(),gen_random_uuid(),s)->>'code'='connection_changed';
 ASSERT public.kamille_api_health_batch(u,gen_random_uuid(),c,s)='{"added":1,"replaced":0,"unchanged":0,"deleted":0}';
 ASSERT public.kamille_api_health_batch(u,gen_random_uuid(),c,s)->>'unchanged'='1';
 s:=jsonb_set(s,'{streams,0,identity_json}','"beta"');
 ASSERT public.kamille_api_health_batch(u,gen_random_uuid(),c,s)->>'replaced'='1';
END $$;
RESET ROLE;
DO $$
BEGIN
 ASSERT (SELECT count(*)=1 AND sum(sample_count)=1 AND sum(bytes)=250+4+2+170+48 FROM public.apple_health_streams WHERE connection_id=(SELECT id FROM public.apple_health_connections WHERE user_id='health-fixture'));
 UPDATE public.apple_health_streams SET bytes=2147483648 WHERE connection_id=(SELECT id FROM public.apple_health_connections WHERE user_id='health-fixture');
END $$;
SET LOCAL ROLE km_health_writer;
DO $$
DECLARE u text:='health-fixture'; c uuid:='00000000-0000-0000-0000-000000000001';
 s jsonb:='{"streams":[{"identity_json":"beta","kind":"quantity","type":"Test","source":{}}],
 "samples":[{"uuid":"00000000-0000-0000-0000-000000000003","stream":0,"start_at":"2026-01-01T00:00:00Z"}],"deleted":[]}';
BEGIN
 ASSERT public.kamille_api_health_batch(u,gen_random_uuid(),c,s)->>'code'='storage_full';
 s:=jsonb_set(s,'{deleted}','["00000000-0000-0000-0000-000000000003","00000000-0000-0000-0000-000000000002"]');
 ASSERT public.kamille_api_health_batch(u,gen_random_uuid(),c,s||'{"samples":[]}')->>'deleted'='1';
 ASSERT public.kamille_api_health_batch(u,gen_random_uuid(),c,s)='{"added":1,"replaced":0,"unchanged":0,"deleted":1}';
END $$;
RESET ROLE;
DO $$
BEGIN
 ASSERT NOT EXISTS(SELECT FROM public.apple_health_streams WHERE connection_id=(SELECT id FROM public.apple_health_connections WHERE user_id='health-fixture'));
END $$;
ROLLBACK;
