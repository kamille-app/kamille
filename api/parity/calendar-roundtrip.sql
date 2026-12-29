BEGIN;
SET LOCAL TIME ZONE 'UTC';
INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
 VALUES ('cal','Test','cal@example.invalid',true,now(),now()),('other','Test','other@example.invalid',true,now(),now());
INSERT INTO public.account_feature_flags(user_id,flag,enabled_at) VALUES ('cal','google_calendar',now());
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES ('google-calendar','Google Calendar','calendar','oauth',now(),now()) ON CONFLICT (slug) DO NOTHING;
INSERT INTO public.integration_accounts(id,user_id,provider_slug,status,created_at,updated_at)
 VALUES ('00000000-0000-4000-8000-000000000001','cal','google-calendar','connected',now(),now()),
        ('00000000-0000-4000-8000-000000000002','other','google-calendar','connected',now(),now());
INSERT INTO public.integration_credentials(account_id,kind,refresh_token_enc,refresh_token_iv,created_at,updated_at)
 SELECT id,'oauth','old','iv',now(),now() FROM public.integration_accounts;
INSERT INTO public.integration_sync_state(account_id,created_at,updated_at)
 SELECT id,now(),now() FROM public.integration_accounts;
INSERT INTO public.calendar_sources(account_id,user_id,google_calendar_id,name,access_role,is_primary,selected,created_at,updated_at)
 SELECT id,user_id,'main','Original','owner',true,true,now(),now() FROM public.integration_accounts;
UPDATE public.integration_credentials SET
 access_token_enc='vEwOaMN0Yssxzxs1VyZT0zmJYm8QZ8KTM5vIjl1L',access_token_iv='Pd7i4iMz4P+4kM+L',
 refresh_token_enc='vEwOaMN0Yssxzxs1VyZT0zmJYm8QZ8KTM5vIjl1L',refresh_token_iv='Pd7i4iMz4P+4kM+L',
 expires_at=now()+interval '1 hour';
COMMIT;
