-- An account that nobody has used. ci.sh runs `kamille demo-seed` on it, and
-- demo.rs looks at the pages and then deletes it. No other test uses it.
INSERT INTO public."user"(id,name,email,email_verified,first_name,last_name,username,created_at,updated_at)
 VALUES('demo-seed-account','Sam Sample','demo-seed@example.test',true,'Sam','Sample','demo_seed',timezone('utc',now()),timezone('utc',now()));
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
 VALUES('demo-seed-account','demo-seed-account','demo-seed-account','credential',:'hash',now(),now());
INSERT INTO public.user_social_settings(user_id,profile_visibility,created_at,updated_at)
 VALUES('demo-seed-account','private',now(),now());
