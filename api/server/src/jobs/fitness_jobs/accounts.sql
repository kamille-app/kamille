-- Two people who both have Hevy and Strava, of whom only the first one is connected.
-- `#a1` is the id of a row and `@-1d` a time, see names.rs.
INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
 VALUES('me','Me','me@example.test',true,'@-90d','@-90d'),('other','Other','other@example.test',false,'@-90d','@-90d');
INSERT INTO integration_accounts(id,user_id,provider_slug,external_account_id,status,created_at,updated_at) VALUES
 ('#a1','me','hevy',NULL,'connected','@-20d','@-1d'),
 ('#a2','me','strava','7','connected','@-20d','@-1d'),
 ('#a101','other','hevy',NULL,'error','@-20d','@-1d'),
 ('#a102','other','strava','8','error','@-20d','@-1d');
-- The test fills in the tokens.
INSERT INTO integration_credentials(id,account_id,kind,expires_at,created_at,updated_at)
 SELECT overlay(id::text PLACING 'c' FROM 1 FOR 1)::uuid,id,
  CASE provider_slug WHEN 'hevy' THEN 'api_key' ELSE 'oauth' END,
  CASE provider_slug WHEN 'strava' THEN '@+1d'::timestamp END,'@-20d','@-1d'
 FROM integration_accounts WHERE user_id IN ('me','other');
INSERT INTO integration_sync_state(id,account_id,created_at,updated_at)
 SELECT overlay(id::text PLACING '9' FROM 1 FOR 1)::uuid,id,'@-20d','@-1d'
 FROM integration_accounts WHERE user_id IN ('me','other');
