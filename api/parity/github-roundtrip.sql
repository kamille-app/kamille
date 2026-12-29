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
