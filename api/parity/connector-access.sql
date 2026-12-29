BEGIN;
SET LOCAL TIME ZONE 'UTC';
INSERT INTO public."user"(id,name,email,created_at,updated_at) VALUES ('muse-access','Alice','alice@example.invalid',now(),now());
INSERT INTO public.oauth_clients(id,name,redirect_uris,token_endpoint_auth_method,created_at)
 VALUES('muse-access','Synthetic','[]','none',now());
INSERT INTO public.oauth_grants(id,user_id,client_id,scopes,refresh_token_hash,created_at)
 VALUES ('a0000000-1111-4123-9000-111111111111','muse-access','muse-access','read','test-muse-access',now());
INSERT INTO public.muse_connector_tokens(user_id,token_hash,created_at,expires_at,grant_id,scopes)
 VALUES('muse-access',repeat('a',64),now(),NULL,NULL,NULL),
 ('muse-access',repeat('b',64),now()-interval '91 days',NULL,NULL,NULL),
 ('muse-access',repeat('c',64),now(),now()+interval '1 hour','a0000000-1111-4123-9000-111111111111','read'),
 ('muse-access',repeat('d',64),now(),now()+interval '1 hour','a0000000-1111-4123-9000-111111111111','read write'),
 ('muse-access',repeat('e',64),now(),now()-interval '1 hour','a0000000-1111-4123-9000-111111111111','read');
SET LOCAL ROLE kamille_api_writer;
DO $test$
DECLARE a jsonb;
BEGIN
 ASSERT NOT has_column_privilege(current_user,'public.muse_connector_tokens','token_hash','SELECT');
 a:=public.kamille_api_connector_access(repeat('a',64),false);
 ASSERT a='{"user":"muse-access","write":true,"bowel":false,"profile":null}';
 ASSERT public.kamille_api_connector_access(repeat('b',64),true) IS NULL;
 a:=public.kamille_api_connector_access(repeat('c',64),true);
 ASSERT a->>'write'='false' AND a->'profile'='{"username":null,"displayName":"Alice","friends":0,"profileVisibility":"private","distanceUnit":"km","weightUnit":"kg"}';
 ASSERT public.kamille_api_connector_access(repeat('d',64),true) IS NULL;
 ASSERT public.kamille_api_connector_access(repeat('e',64),true) IS NULL;
 ASSERT public.kamille_api_connector_access(repeat('f',64),true) IS NULL;
END;
$test$;
RESET ROLE;
UPDATE public.oauth_grants SET revoked_at=now() WHERE user_id='muse-access';
INSERT INTO public.account_feature_flags(user_id,flag,enabled_at) VALUES ('muse-access','bowel_movement_tracking',now());
DO $$ BEGIN
 ASSERT (SELECT revoked_at IS NOT NULL FROM public.muse_connector_tokens WHERE token_hash=repeat('b',64));
 ASSERT (SELECT last_used_at IS NOT NULL FROM public.muse_connector_tokens WHERE token_hash=repeat('a',64));
 ASSERT (SELECT last_active_at IS NOT NULL FROM public."user" WHERE id='muse-access');
END $$;
SET LOCAL ROLE kamille_api_writer;
DO $$ BEGIN
 ASSERT public.kamille_api_connector_access(repeat('c',64),true) IS NULL;
 ASSERT public.kamille_api_connector_access(repeat('a',64),true)->>'bowel'='true';
END $$;
ROLLBACK;
