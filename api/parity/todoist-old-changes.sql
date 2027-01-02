-- Connected accounts for the test of changes that waited too long.
SET timezone TO 'UTC';
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('todoist','Todoist','tasks','oauth',now(),now()) ON CONFLICT DO NOTHING;
INSERT INTO public."user"(id,name,email,created_at,updated_at)
 SELECT id,'Fixture',id||'@example.invalid',now(),now() FROM unnest(ARRAY['td-late','td-early','td-newer','td-same']) id;
WITH a AS (INSERT INTO public.integration_accounts(user_id,provider_slug,external_account_id,status,created_at,updated_at)
 SELECT id,'todoist','300','connected',now(),now() FROM unnest(ARRAY['td-late','td-early','td-newer','td-same']) id RETURNING id)
INSERT INTO public.integration_credentials(account_id,kind,access_token_enc,access_token_iv,expires_at,created_at,updated_at)
 SELECT id,'oauth','vEwOaMN0Yssxzxs1VyZT0zmJYm8QZ8KTM5vIjl1L','Pd7i4iMz4P+4kM+L',now()+interval '1 day',now(),now() FROM a;
