\ir ../grants/auth.sql
-- Account creation has to work without these defaults.
ALTER TABLE public.user_social_settings
  ALTER COLUMN created_at DROP DEFAULT, ALTER COLUMN updated_at DROP DEFAULT;
CREATE ROLE kamille_parity_auth LOGIN PASSWORD :'password' IN ROLE kamille_auth_service;

INSERT INTO public."user"(id, name, email, email_verified, created_at, updated_at)
VALUES ('auth-parity', 'Auth Parity', 'auth-parity@example.test', true, now(), now());
INSERT INTO public.account(id, user_id, account_id, provider_id, password, created_at, updated_at)
VALUES ('auth-parity', 'auth-parity', 'auth-parity', 'credential', :'hash', now(), now());
INSERT INTO public.session(id, user_id, token, expires_at, created_at, updated_at)
VALUES ('auth-parity-expired', 'auth-parity', 'expiredParityToken',
        (now() AT TIME ZONE 'UTC') - interval '1 hour', now(), now());

INSERT INTO public."user"(id, name, email, email_verified, created_at, updated_at)
VALUES ('auth-provider', 'Former provider', 'auth-email-parity+provider@example.com', true, now(), now());
INSERT INTO public.account(id, user_id, account_id, provider_id, created_at, updated_at)
VALUES ('auth-provider', 'auth-provider', 'prior-id', 'google', now(), now());
