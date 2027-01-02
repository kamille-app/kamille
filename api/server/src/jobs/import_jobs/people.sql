-- Two people with an account at Hardcover, of whom only the first one imports something.
-- `#a1` is the id of a row and `@-1d` a time, see names.rs.
DELETE FROM public."user" WHERE id IN ('me','other');
DELETE FROM books;
DELETE FROM screen_titles;
DELETE FROM kamille_api_media_jobs;
DELETE FROM app_problems;
SELECT setval('refusals',1);
INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
 VALUES('me','Me','me@example.test',true,'@-90d','@-90d'),('other','Other','other@example.test',true,'@-90d','@-90d');
INSERT INTO session(id,expires_at,token,created_at,updated_at,user_id)
 VALUES('phone','@+30d','phone','@-20d','@-20d','me'),('tablet','@-1d','tablet','@-20d','@-20d','me');
-- Only the first one is signed in.
INSERT INTO push_devices(id,user_id,session_id,token,environment)
 VALUES('#d1','me','phone','phone-token','development'),('#d2','me','tablet','tablet-token','development');
INSERT INTO integration_accounts(id,user_id,provider_slug,status,created_at,updated_at)
 VALUES('#a1','me','hardcover','connected','@-20d','@-1d'),('#a2','other','hardcover','connected','@-20d','@-1d');
-- The test fills in the tokens.
INSERT INTO integration_credentials(id,account_id,kind,expires_at,created_at,updated_at)
 VALUES('#c1','#a1','oauth','@+1d','@-20d','@-1d'),('#c2','#a2','oauth','@+1d','@-20d','@-1d');
