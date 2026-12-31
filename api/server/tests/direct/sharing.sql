-- Five accounts of their own for the tests that end friendships and delete
-- accounts. Everyone has a workout and a book for friends, a public workout on a
-- private profile, a private workout and book, and a Strava workout.
INSERT INTO public."user"(id,name,username,email,email_verified,created_at,updated_at)
SELECT id,'Name of '||id,id,id||'@example.test',true,now(),now()
FROM unnest(ARRAY['sharing-owner','sharing-friend','sharing-other','leaving-web','leaving-app']) id;
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT u.id,u.id,u.id,'credential',a.password,now(),now()
FROM public."user" u CROSS JOIN public.account a
WHERE a.id='auth-parity' AND (u.id LIKE 'sharing-%' OR u.id LIKE 'leaving-%');
INSERT INTO public.books(id,hardcover_book_id,title,authors,created_at,updated_at) VALUES
 ('b0000000-0000-4000-8000-000000000001',990001,'A shared book',ARRAY['An Author'],now(),now()),
 ('b0000000-0000-4000-8000-000000000002',990002,'Another book',ARRAY['An Author'],now(),now());
CREATE TEMP TABLE people(n,id) AS VALUES
 (1,'sharing-owner'),(2,'sharing-friend'),(3,'sharing-other'),(4,'leaving-web'),(5,'leaving-app');
INSERT INTO public.activities(id,user_id,provider_slug,external_id,source,sport,title,start_time,duration_sec,visibility,created_at,updated_at)
SELECT ('a'||p.n||'000000-0000-4000-8000-00000000000'||w.k)::uuid,p.id,w.provider,
       CASE WHEN w.provider IS NOT NULL THEN 'sharing-'||p.n END,coalesce(w.provider,'manual'),'walk',
       w.title||' of '||p.id,timestamp '2026-03-02 08:00'+w.k*interval '1 hour',600,w.visibility,now(),now()
FROM people p CROSS JOIN (VALUES
 (1,NULL,'Shared walk','followers'),(2,NULL,'Shared walk','public'),
 (3,NULL,'Hidden walk','private'),(4,'strava','Hidden walk','followers')) w(k,provider,title,visibility);
INSERT INTO public.reading_entries(id,user_id,book_id,status,review,private_notes,visibility,added_at,created_at,updated_at)
SELECT ('e'||p.n||'000000-0000-4000-8000-00000000000'||b.k)::uuid,p.id,('b0000000-0000-4000-8000-00000000000'||b.k)::uuid,
       'read',b.review||' of '||p.id,'Hidden notes of '||p.id,b.visibility,now(),now(),now()
FROM people p CROSS JOIN (VALUES (1,'Shared review','followers'),(2,'Hidden review','private')) b(k,review,visibility);
INSERT INTO public.reading_sessions(id,user_id,entry_id,started_on,finished_on,created_at,updated_at)
SELECT ('c'||substr(id::text,2))::uuid,user_id,id,'2026-03-01','2026-03-03',now(),now()
FROM public.reading_entries WHERE user_id IN (SELECT id FROM people);
-- The two that leave are friends of the owner, and the owner was told so.
INSERT INTO public.follows(follower_id,followed_id,created_at,updated_at)
SELECT x.a,x.b,now(),now() FROM people p
CROSS JOIN LATERAL (VALUES (p.id,'sharing-owner'),('sharing-owner',p.id)) x(a,b) WHERE p.n>3;
INSERT INTO public.notifications(user_id,kind,actor_id,data,dedupe_key,created_at)
SELECT 'sharing-owner','follows',id,'{"friend":"accepted"}','follow:'||id,now() FROM people WHERE n>3;
-- What the two would leave behind, beside what they do in the tests.
INSERT INTO public.user_preferences(user_id,preferences,created_at,updated_at)
SELECT id,'{"timezone":"UTC"}',now(),now() FROM people WHERE n>3;
INSERT INTO public.user_social_settings(user_id,bio) SELECT id,'About '||id FROM people WHERE n>3;
INSERT INTO public.task_projects(id,user_id,name,is_inbox,created_at,updated_at)
SELECT ('d'||n||'000000-0000-4000-8000-000000000001')::uuid,id,'Inbox',true,now(),now() FROM people WHERE n<>2 AND n<>3;
INSERT INTO public.tasks(user_id,project_id,content,created_at,updated_at)
SELECT id,('d'||n||'000000-0000-4000-8000-000000000001')::uuid,'Task of '||id,now(),now() FROM people WHERE n>3;
INSERT INTO public.storage_files(user_id,bucket,region,key,folder,filename,content_type,is_public,source,status,s3_uri,http_url,created_at,updated_at)
SELECT id,'images','auto','users/'||id||'/meal.jpg','meals','meal.jpg','image/jpeg',false,'test','ready',
       's3://images/'||id,'https://unused.example/'||id,now(),now() FROM people WHERE n>3;
-- A list with a section, and one task of someone else, for the order of tasks.
INSERT INTO public.task_projects(id,user_id,name,created_at,updated_at) VALUES
 ('d1000000-0000-4000-8000-000000000002','sharing-owner','List',now(),now()),
 ('d3000000-0000-4000-8000-000000000002','sharing-other','Other list',now(),now());
INSERT INTO public.task_sections(id,user_id,project_id,name,created_at,updated_at) VALUES
 ('d1000000-0000-4000-8000-000000000003','sharing-owner','d1000000-0000-4000-8000-000000000002','Section',now(),now());
INSERT INTO public.tasks(id,user_id,project_id,content,created_at,updated_at) VALUES
 ('d3000000-0000-4000-8000-000000000004','sharing-other','d3000000-0000-4000-8000-000000000002','Theirs',now(),now());
-- One account sees every connector tool, the others not the hidden ones.
INSERT INTO public.account_feature_flags(user_id,flag,enabled_at) VALUES ('sharing-other','bowel_movement_tracking',now());
