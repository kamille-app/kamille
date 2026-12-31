-- One account for each case of the token refresh tests. Every token has expired.
SET timezone TO 'UTC';
CREATE ROLE km_refresh_writer LOGIN PASSWORD :'password' IN ROLE kamille_api_writer;
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('todoist','Todoist','tasks','oauth',now(),now()) ON CONFLICT DO NOTHING;
CREATE TEMP TABLE people AS
 SELECT unnest(ARRAY['job','slow-a','slow-b','other','shared','failed','waiting','overtaken','left',
  'claimed-1','claimed-2','claimed-3','unclaimed-1','unclaimed-2','moved-1','moved-2','newer-1','newer-2',
  'crashed-1','crashed-2','busy','closed-1','closed-2']) AS id;
INSERT INTO public."user"(id,name,email,created_at,updated_at)
 SELECT id,'Fixture',id||'@refresh.example.invalid',now(),now() FROM people;
WITH a AS (INSERT INTO public.integration_accounts(user_id,provider_slug,external_account_id,status,created_at,updated_at)
 SELECT id,'todoist',id,'connected',now(),now() FROM people RETURNING id)
INSERT INTO public.integration_credentials(account_id,kind,access_token_enc,access_token_iv,refresh_token_enc,refresh_token_iv,
 expires_at,created_at,updated_at)
 SELECT id,'oauth','vEwOaMN0Yssxzxs1VyZT0zmJYm8QZ8KTM5vIjl1L','Pd7i4iMz4P+4kM+L',
  'vEwOaMN0Yssxzxs1VyZT0zmJYm8QZ8KTM5vIjl1L','Pd7i4iMz4P+4kM+L',now()-interval '1 hour',now(),now() FROM a;
