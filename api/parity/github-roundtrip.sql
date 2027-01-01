INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
 VALUES ('gh','Fixture','gh@example.invalid',true,now(),now());
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('github','GitHub','productivity','oauth',now(),now()) ON CONFLICT (slug) DO NOTHING;
INSERT INTO public.integration_accounts(user_id,provider_slug,status,created_at,updated_at)
 VALUES('gh','github','connected',now(),now());
-- Synthetic WebCrypto fixture from integration_key.rs, never sent beyond loopback.
INSERT INTO public.integration_credentials(account_id,kind,access_token_enc,access_token_iv,
 refresh_token_enc,refresh_token_iv,created_at,updated_at)
 SELECT id,'oauth','vEwOaMN0Yssxzxs1VyZT0zmJYm8QZ8KTM5vIjl1L','Pd7i4iMz4P+4kM+L',
 'vEwOaMN0Yssxzxs1VyZT0zmJYm8QZ8KTM5vIjl1L','Pd7i4iMz4P+4kM+L',now(),now()
 FROM public.integration_accounts WHERE user_id='gh';
INSERT INTO public.kamille_api_sync_jobs(account_id,generation,reason)
 SELECT id,gen_random_uuid(),'manual' FROM public.integration_accounts WHERE user_id='gh';
-- A second person, for a history of two pages.
INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
 VALUES ('gh-history','Fixture','history@example.invalid',true,now(),now());
WITH a AS (INSERT INTO public.integration_accounts(user_id,provider_slug,status,created_at,updated_at)
 VALUES('gh-history','github','connected',now(),now()) RETURNING id)
INSERT INTO public.integration_credentials(account_id,kind,access_token_enc,access_token_iv,
 refresh_token_enc,refresh_token_iv,created_at,updated_at)
 SELECT a.id,'oauth',c.access_token_enc,c.access_token_iv,c.refresh_token_enc,c.refresh_token_iv,now(),now()
 FROM a CROSS JOIN public.integration_credentials c;
-- The test also looks at what people see. The worker itself has no right to.
GRANT SELECT ON public.kamille_api_github_counts,public.kamille_api_sync_history TO km_test_worker;
