-- Seven accounts for social_answers.rs, and eleven more that only the search finds. No other
-- test uses or changes them. Anna and Ben have a profile for everybody and a friend in
-- common, Cleo. Dora and Finn show theirs to friends only, and were friends. Sten is nobody's
-- friend. Gail leaves.
-- The third digit of an id says whose it is, and the fourth what. A comment ends with the
-- number of its author. Every text says who may read it: what begins with "Private" is for
-- its owner alone, and what begins with "Friends" for friends. All times are fixed.
SET timezone='UTC';
CREATE TEMP TABLE social(n,name,visibility) AS VALUES
 (1,'anna','public'),(2,'ben','public'),(3,'cleo','public'),(4,'dora','friends'),
 (5,'finn','friends'),(6,'sten',NULL),(7,'gail','public');
CREATE FUNCTION pg_temp.social(n integer,kind text,k integer) RETURNS uuid LANGUAGE sql IMMUTABLE AS $$
 SELECT ('5c'||n||kind||'0000-0000-4000-8000-'||lpad(k::text,12,'0'))::uuid $$;
INSERT INTO public."user"(id,name,first_name,last_name,username,image,email,email_verified,created_at,updated_at)
SELECT 'social-'||name,initcap(name)||' Zwick',initcap(name),'Zwick','zwick_'||name,
 CASE name WHEN 'ben' THEN 'https://pictures.example.test/ben.png' END,'social-'||name||'@example.test',true,'2026-01-01','2026-01-01' FROM social;
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT u.id,u.id,u.id,'credential',a.password,'2026-01-01','2026-01-01'
FROM public."user" u CROSS JOIN public.account a WHERE a.id='auth-parity' AND u.id LIKE 'social-%';
INSERT INTO public.user_preferences(user_id,preferences,created_at,updated_at)
SELECT 'social-'||name,'{"timezone":"UTC"}','2026-01-01','2026-01-01' FROM social;
INSERT INTO public.user_social_settings(user_id,profile_visibility,bio,location,website,created_at,updated_at)
SELECT 'social-'||name,visibility,who||' bio of '||name,who||' town of '||name,'https://'||lower(who)||'.example.test/'||name,'2026-01-01','2026-01-01'
FROM social CROSS JOIN LATERAL (SELECT CASE visibility WHEN 'public' THEN 'Open' ELSE 'Private' END AS who) x WHERE visibility IS NOT NULL;
INSERT INTO public.follows(follower_id,followed_id,created_at,updated_at)
SELECT 'social-'||x.a,'social-'||x.b,p.since::timestamp,p.since::timestamp FROM (VALUES
 ('anna','ben','2026-02-01'),('anna','cleo','2026-02-02'),('ben','cleo','2026-02-03'),
 ('dora','finn','2026-02-04'),('dora','gail','2026-02-05'),('gail','cleo','2026-02-06')) p(a,b,since)
CROSS JOIN LATERAL (VALUES (p.a,p.b),(p.b,p.a)) x(a,b);

-- A picture that Kamille stores, and for Ben one from elsewhere.
INSERT INTO public.storage_files(id,user_id,bucket,region,key,folder,filename,content_type,size_bytes,is_public,source,status,s3_uri,http_url,created_at,updated_at)
SELECT pg_temp.social(n,'9',1),'social-'||name,'images','auto','users/social-'||name||'/picture.jpg','profile','picture.jpg','image/jpeg',1000,true,
 'user_upload','verified','s3://images/social-'||name,'https://unused.example/social-'||name,'2026-01-02','2026-01-02' FROM social WHERE name IN ('anna','dora');
INSERT INTO public.storage_file_variants(file_id,variant,bucket,region,key,content_type,s3_uri,http_url,created_at,updated_at)
SELECT f.id,v,'images','auto','users/'||f.user_id||'/'||v||'.webp','image/webp',f.s3_uri||'/'||v,f.http_url||'/'||v,f.created_at,f.created_at
FROM public.storage_files f CROSS JOIN unnest(ARRAY['small','medium']) v WHERE f.user_id LIKE 'social-%';
INSERT INTO public.profile_pictures(user_id,file_id,created_at,updated_at)
SELECT user_id,id,created_at,created_at FROM public.storage_files WHERE user_id LIKE 'social-%';

-- Everybody has a workout for friends, one for everybody, a private one and one from Strava,
-- a book for friends and a private one, and a recipe of each kind.
INSERT INTO public.activities(id,user_id,provider_slug,external_id,source,sport,title,notes,start_time,duration_sec,visibility,created_at,updated_at)
SELECT pg_temp.social(s.n,'a',w.k),'social-'||s.name,w.provider,CASE WHEN w.provider IS NOT NULL THEN 'social-'||s.n END,coalesce(w.provider,'manual'),'walk',
 w.title||' of '||s.name,'Private notes of '||s.name,at,600+s.n*10+w.k,w.visibility,at,at
FROM social s CROSS JOIN (VALUES (1,NULL,'Friends walk','followers'),(2,NULL,'Open walk','public'),
 (3,NULL,'Private walk','private'),(4,'strava','Private Strava walk','followers')) w(k,provider,title,visibility)
CROSS JOIN LATERAL (SELECT timestamp '2026-03-01 08:00'+s.n*interval '1 day'+w.k*interval '1 hour' AS at) t;
INSERT INTO public.books(id,hardcover_book_id,title,authors,created_at,updated_at) VALUES
 (pg_temp.social(0,'b',1),970001,'Zwick book',ARRAY['An Author'],'2026-01-01','2026-01-01'),
 (pg_temp.social(0,'b',2),970002,'Another Zwick book',ARRAY['An Author'],'2026-01-01','2026-01-01');
INSERT INTO public.reading_entries(id,user_id,book_id,status,rating,review,private_notes,visibility,added_at,created_at,updated_at)
SELECT pg_temp.social(s.n,'b',b.k),'social-'||s.name,pg_temp.social(0,'b',b.k),'read',4,b.review||' of '||s.name,'Private notes of '||s.name,b.visibility,
 '2026-03-01','2026-03-01','2026-03-01' FROM social s CROSS JOIN (VALUES (1,'Friends review','followers'),(2,'Private review','private')) b(k,review,visibility);
INSERT INTO public.reading_sessions(id,user_id,entry_id,finished_on,created_at,updated_at)
SELECT pg_temp.social(s.n,'c',k),'social-'||s.name,pg_temp.social(s.n,'b',k),date '2026-03-10'+s.n,timestamp '2026-03-10 09:00'+s.n*interval '1 day',timestamp '2026-03-10 09:00'+s.n*interval '1 day'
FROM social s CROSS JOIN generate_series(1,2) k;
INSERT INTO public.recipes(id,user_id,name,servings,visibility,created_at,updated_at)
SELECT pg_temp.social(s.n,'f',r.k),'social-'||s.name,r.name||' of '||s.name,2,r.visibility,timestamp '2026-03-20'+s.n*interval '1 hour',timestamp '2026-03-20'+s.n*interval '1 hour'
FROM social s CROSS JOIN (VALUES (1,'Friends soup','followers'),(2,'Private soup','private')) r(k,name,visibility);
INSERT INTO public.recipe_ingredients(recipe_id,position,text,name,grams,per_100g,grams_source,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,matched,created_at)
SELECT id,0,'100 g oats','oats',100,'{"caloriesKcal":370,"proteinG":13,"carbsG":59,"fatG":7,"fiberG":10}','weight',370,13,59,7,10,true,created_at FROM public.recipes WHERE user_id LIKE 'social-%';
UPDATE public.recipes SET total_calories_kcal=370,total_protein_g=13,total_carbs_g=59,total_fat_g=7,total_fiber_g=10,ingredients_weight_g=100 WHERE user_id LIKE 'social-%';
-- GitHub. A profile shows the totals of the last days to friends. Those of Cleo and Dora are
-- of an account that was connected later than any week, so that the feed has none of them.
-- Anna and Ben have a whole week, so old that only its own address shows it.
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('github','GitHub','developer','oauth','2026-01-01','2026-01-01') ON CONFLICT(slug) DO NOTHING;
INSERT INTO public.integration_accounts(id,user_id,provider_slug,status,settings,created_at,updated_at)
SELECT pg_temp.social(n,'1',1),'social-'||name,'github','connected',jsonb_build_object('connectedAt',CASE WHEN n<3 THEN '2020-01-01' ELSE '2100-01-01' END||'T00:00:00Z'),'2026-01-01','2026-01-01'
FROM social WHERE n<5;
INSERT INTO public.github_activity(user_id,kind,external_id,repo_id,day,occurred_at,count,created_at,updated_at)
SELECT 'social-'||name,'commit','1','1',day,day,n,'2026-01-01','2026-01-01' FROM social
CROSS JOIN LATERAL (SELECT CASE WHEN n<3 THEN date '2020-03-04' ELSE current_date-15 END AS day) d WHERE n<5;

-- Who wrote below which post: on the open workout of Anna and Ben, the one for friends of
-- the others, and the book for friends.
CREATE TEMP TABLE written(owner,author,at) AS SELECT o.n,a.n,timestamp '2026-04-01'+(o.n*10+a.n)*interval '1 minute'
FROM social o JOIN (VALUES ('anna','ben'),('anna','cleo'),('anna','sten'),('ben','anna'),('ben','cleo'),('cleo','anna'),('cleo','ben'),('cleo','gail'),
 ('dora','finn'),('dora','gail'),('finn','dora'),('gail','cleo'),('gail','dora')) w(owner,author) ON w.owner=o.name JOIN social a ON a.name=w.author;
CREATE FUNCTION pg_temp.walk(owner integer) RETURNS uuid LANGUAGE sql IMMUTABLE AS $$
 SELECT pg_temp.social(owner,'a',CASE WHEN owner<3 THEN 2 ELSE 1 END) $$;
INSERT INTO public.activity_comments(id,activity_id,user_id,body,created_at,updated_at)
SELECT pg_temp.social(w.owner,'d',w.author),pg_temp.walk(w.owner),'social-'||a.name,'Words by '||a.name,w.at,w.at FROM written w JOIN social a ON a.n=w.author;
INSERT INTO public.activity_likes(activity_id,user_id,created_at,updated_at)
SELECT pg_temp.walk(w.owner),'social-'||a.name,w.at,w.at FROM written w JOIN social a ON a.n=w.author;
INSERT INTO public.feed_update_comments(id,update_key,owner_id,user_id,body,created_at,updated_at)
SELECT pg_temp.social(w.owner,'e',w.author),'book:'||pg_temp.social(w.owner,'c',1)||':finished','social-'||o.name,'social-'||a.name,'Book words by '||a.name,w.at,w.at
FROM written w JOIN social a ON a.n=w.author JOIN social o ON o.n=w.owner WHERE a.name<>'sten';
-- Anna, Ben and Cleo also below the week of GitHub of the first two.
INSERT INTO public.feed_update_comments(id,update_key,owner_id,user_id,body,created_at,updated_at)
SELECT pg_temp.social(w.owner,'6',w.author),'github-week:'||pg_temp.social(w.owner,'1',1)||':2020-03-02','social-'||o.name,'social-'||a.name,'Week words by '||a.name,w.at,w.at
FROM written w JOIN social a ON a.n=w.author JOIN social o ON o.n=w.owner WHERE w.owner<3 AND w.author<4;
INSERT INTO public.feed_update_likes(update_key,owner_id,user_id,created_at)
SELECT update_key,owner_id,user_id,created_at FROM public.feed_update_comments WHERE owner_id LIKE 'social-%';
-- Everybody who wrote there likes what the others wrote.
INSERT INTO public.comment_likes(comment_id,user_id,created_at,updated_at)
SELECT c.id,o.user_id,o.created_at,o.created_at FROM public.activity_comments c JOIN public.activity_comments o ON o.activity_id=c.activity_id AND o.user_id<>c.user_id
WHERE c.user_id LIKE 'social-%';
INSERT INTO public.feed_update_comment_likes(comment_id,user_id,created_at)
SELECT c.id,o.user_id,o.created_at FROM public.feed_update_comments c JOIN public.feed_update_comments o ON o.update_key=c.update_key AND o.user_id<>c.user_id
WHERE c.user_id LIKE 'social-%';
UPDATE public.activities a SET comments_count=(SELECT count(*) FROM public.activity_comments c WHERE c.activity_id=a.id),
 likes_count=(SELECT count(*) FROM public.activity_likes l WHERE l.activity_id=a.id) WHERE a.user_id LIKE 'social-%';
UPDATE public.activity_comments c SET likes_count=(SELECT count(*) FROM public.comment_likes l WHERE l.comment_id=c.id) WHERE c.user_id LIKE 'social-%';
-- Both were told about each other, and about their friend.
INSERT INTO public.notifications(id,user_id,kind,actor_id,data,created_at)
SELECT pg_temp.social(u.n,'8',a.n),'social-'||u.name,'follows','social-'||a.name,'{"friend":"accepted"}',timestamp '2026-04-02'+a.n*interval '1 minute'
FROM social u CROSS JOIN social a WHERE u.n<3 AND a.n<4 AND u.n<>a.n;

-- Twice two usernames that differ only in upper and lower case, with the same name. Of the
-- first two, the one whose id comes later is stored first, and of the others second. So no
-- order of the rows gives both the right order. Seven shorter usernames come before the first
-- two, so that a page of the search ends between them.
INSERT INTO public."user"(id,name,username,email,email_verified,created_at,updated_at)
SELECT 'social-twin-'||id,'Twin',username,'social-twin-'||id||'@example.test',true,'2026-01-01','2026-01-01'
FROM (VALUES ('y','kvist'),('x','KVIST'),('v','fjord'),('w','FJORD'),('a','kvia'),('b','kvib'),('c','kvic'),('d','kvid'),('e','kvie'),('f','kvif'),('g','kvig')) t(id,username);

-- In place of the workers of another program, which say here that they run. A
-- server that has none of its own is only ready then. This is enough to start it.
CREATE SCHEMA social_test;
CREATE FUNCTION social_test.workers_elsewhere() RETURNS void LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 INSERT INTO public.kamille_api_effect_pulse(singleton,seen_at) VALUES(true,clock_timestamp()+interval '1 minute')
  ON CONFLICT(singleton) DO UPDATE SET seen_at=excluded.seen_at
$$;
REVOKE ALL ON FUNCTION social_test.workers_elsewhere() FROM PUBLIC;
GRANT USAGE ON SCHEMA social_test TO kamille_parity_auth;
GRANT EXECUTE ON FUNCTION social_test.workers_elsewhere() TO kamille_parity_auth;
