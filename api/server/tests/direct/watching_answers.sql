-- Six accounts for watching_answers.rs: one with a full shelf, a friend, one that the first
-- has blocked, a stranger who only follows, one with nothing, and one with the same shelf as
-- the first, which changes on the website. Two more for watching_tools_answers.rs. No other test uses or changes them, and every title is made up.
-- Every time has a fixed distance to `newest`. Most distances differ, so that an answer shows
-- which row it came from. Days of watching are fixed, and no row depends on today.
SET timezone='UTC';
INSERT INTO public."user"(id,name,username,email,email_verified,created_at,updated_at)
SELECT id,'Name of '||id,id,id||'@example.test',true,now(),now()
FROM unnest(ARRAY['watch-owner','watch-friend','watch-blocked','watch-stranger','watch-empty','watch-web','watch-asks','watch-other']) id;
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT u.id,u.id,u.id,'credential',a.password,now(),now()
FROM public."user" u CROSS JOIN public.account a WHERE a.id='auth-parity' AND u.id LIKE 'watch-%';
INSERT INTO public.follows(follower_id,followed_id,created_at,updated_at) VALUES
 ('watch-owner','watch-friend',now(),now()),('watch-friend','watch-owner',now(),now()),
 ('watch-owner','watch-blocked',now(),now()),('watch-blocked','watch-owner',now(),now()),
 ('watch-stranger','watch-owner',now(),now()),
 ('watch-asks','watch-other',now(),now()),('watch-other','watch-asks',now(),now());
INSERT INTO public.user_blocks(blocker_id,blocked_id,created_at) VALUES('watch-owner','watch-blocked',now());
-- watching_test.clock() says where these live.
INSERT INTO public.user_preferences(user_id,preferences,created_at,updated_at) VALUES
 ('watch-owner','{}',now(),now()),('watch-web','{}',now(),now()),('watch-asks','{}',now(),now());
-- Who sees what is added from now on. The first has never said so.
INSERT INTO public.user_social_settings(user_id,watching_visibility,created_at,updated_at) VALUES
 ('watch-friend','followers',now(),now()),('watch-stranger','public',now(),now()),('watch-other','private',now(),now());

CREATE SCHEMA watching_test;
CREATE TABLE watching_test.clock AS SELECT date_trunc('minute',now()::timestamp)-interval '1 day' AS newest;
CREATE TEMP VIEW clock AS SELECT newest FROM watching_test.clock;
CREATE FUNCTION pg_temp.ref(kind text,n integer) RETURNS uuid LANGUAGE sql IMMUTABLE AS
 $$ SELECT (kind||'00000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid $$;

-- The catalogue. `fetched` are minutes after the newest, which was a day ago. So a show that
-- goes on is fresh, except for 28. 2 and 25 have no details yet, 4 is empty, 9 is old.
INSERT INTO public.screen_titles(id,kind,tmdb_id,imdb_id,title,original_title,release_date,year,runtime_minutes,overview,poster_path,backdrop_path,
 genres,original_language,production_countries,credits,top_cast,tv_status,season_count,episode_count,fetched_at,detail_fetched_at,movie_credits_at,blanked_at,created_at,updated_at)
SELECT pg_temp.ref('fa0',n),CASE WHEN n>20 THEN 'tv' ELSE 'movie' END,870000+n,imdb,title,original,released::date,extract(year FROM released::date),minutes,overview,poster,backdrop,
 genres::jsonb,CASE WHEN overview IS NOT NULL THEN 'de' END,countries::jsonb,credits::jsonb,actors::jsonb,status,seasons,episodes,
 newest+fetched*interval '1 minute',CASE WHEN detail THEN newest+(fetched+1)*interval '1 minute' END,
 CASE WHEN detail AND n<20 THEN newest+(fetched+2)*interval '1 minute' END,CASE WHEN n=4 THEN newest END,newest,newest
FROM clock CROSS JOIN (VALUES
 (1,'tt8700001','Amber Harbour','Bernsteinhafen','2001-05-04',101,'A boat in the ice.','/amber.jpg','/amber-wide.jpg','[{"id":1,"name":"Drama"},{"id":2,"name":" Sea "}]',
  '[{"iso_3166_1":"DE","name":"Germany"}]','[{"id":1,"name":"Dora Dune"},{"id":2,"name":" "},{"id":3,"name":" Eli East "}]',
  '[{"name":"Ann Actor","character":"The Captain"},{"name":"Ben Actor","character":""}]',NULL,NULL::int,NULL::int,1000,true),
 (2,NULL,'birch Harbour',NULL,'2002-01-02',NULL,'Not much is known.',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,1001,false),
 (3,NULL,'Cedar "Harbour"',NULL,NULL,NULL,NULL,'/cedar.jpg',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,1002,true),
 (4,'tt8700004','Dune Harbour',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,1003,true),
 (5,NULL,'Elm Harbour',NULL,'2005-05-05',95,'The first of two.','/elm.jpg',NULL,'[]','[]','[{"name":"Ed Elm"}]','[]',NULL,NULL,NULL,1004,true),
 (6,NULL,'Elm Harbour',NULL,'2006-06-06',96,'The second of two.','/elm-2.jpg',NULL,'[]','[]','[{"name":"Another Elm"}]','[]',NULL,NULL,NULL,1005,true),
 (7,NULL,'Fern Harbour',NULL,'2007-07-07',77,'Only the friend has it.',NULL,'/fern-wide.jpg','[]','[]','[]','[]',NULL,NULL,NULL,1006,true),
 (8,NULL,'Gorse Harbour',NULL,'2008-08-08',88,'Nobody has it.','/gorse.jpg',NULL,'[]','[]','[]','[]',NULL,NULL,NULL,1007,true),
 (9,NULL,'Hazel Harbour',NULL,'2009-09-09',99,'Its details are old.','/hazel.jpg',NULL,'[]','[]','[]','[]',NULL,NULL,NULL,-57600,true),
 (10,NULL,'Iris Harbour',NULL,'2010-10-10',110,'Hidden by an admin.',NULL,NULL,'[]','[]','[]','[]',NULL,NULL,NULL,1009,true),
 (11,NULL,'Juniper Harbour',NULL,'2011-11-11',111,'Removed from a shelf.',NULL,NULL,'[]','[]','[]','[]',NULL,NULL,NULL,1010,true),
 (21,'tt8700021','Kelp Lights',NULL,'2020-01-01',NULL,'It has ended.','/kelp.jpg','/kelp-wide.jpg','[{"name":"Comedy"}]','[]','[{"name":"Kay Kelp"}]',
  '[{"name":"Cy Actor","character":"Kim"}]','Ended',2,5,1011,true),
 (22,NULL,'Larch Lights','Lärchenlicht','2024-01-01',NULL,'It goes on.','/larch.jpg',NULL,'[]','[]','[]','[]','Returning Series',2,6,1012,true),
 (23,NULL,'Maple Lights',NULL,'2003-03-03',NULL,'Nobody knows when it aired.',NULL,NULL,'[]','[]','[]','[]','Canceled',1,2,1013,true),
 (24,NULL,'Nettle Lights',NULL,'2019-01-01',NULL,'Its episodes are not here.',NULL,NULL,'[]','[]','[]','[]','Returning Series',1,8,1014,true),
 (25,NULL,'oak Lights',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,1015,false),
 (26,NULL,'Pine Lights',NULL,'2023-01-01',NULL,'It has no seasons.','/pine.jpg',NULL,'[]','[]','[]','[]','In Production',0,0,1016,true),
 (27,NULL,'Quince Lights',NULL,'2018-01-01',NULL,'Nobody has it.','/quince.jpg',NULL,'[]','[]','[]','[]','Ended',1,2,1017,true),
 (28,NULL,'Rowan Lights',NULL,'2017-01-01',NULL,'Its details are two days old.',NULL,NULL,'[]','[]','[]','[]','Returning Series',1,1,-1440,true)
) t(n,imdb,title,original,released,minutes,overview,poster,backdrop,genres,countries,credits,actors,status,seasons,episodes,fetched,detail);
INSERT INTO public.screen_seasons(id,title_id,tmdb_id,season_number,name,air_date,episode_count,poster_path,fetched_at,episodes_fetched_at)
SELECT pg_temp.ref('fb0',n*10+season),pg_temp.ref('fa0',n),8700000+n*10+season,season,name,aired::date,episodes,poster,
 newest+1000*interval '1 minute',CASE WHEN n=28 THEN newest-interval '1 day' WHEN n<>24 THEN newest+1000*interval '1 minute' END
FROM clock CROSS JOIN (VALUES
 (21,0,'Specials',NULL,1,NULL),(21,1,'Season 1','2020-02-01',3,'/kelp-1.jpg'),(21,2,NULL,'2021-02-01',2,NULL),
 (22,0,'Specials',NULL,1,NULL),(22,1,'Season 1','2024-01-01',5,NULL),(23,1,'Season 1',NULL,2,NULL),
 (24,1,'Season 1','2019-01-01',8,NULL),(27,1,'Season 1','2018-01-01',2,NULL),(28,1,'Season 1','2017-01-01',1,NULL)
) s(n,season,name,aired,episodes,poster);
-- An episode without a day has aired when a later one has, or when the show is over.
INSERT INTO public.screen_episodes(id,title_id,season_id,tmdb_id,season_number,episode_number,name,air_date,runtime_minutes,fetched_at)
SELECT pg_temp.ref('fc0',n*100+season*10+e),pg_temp.ref('fa0',n),pg_temp.ref('fb0',n*10+season),87000000+n*100+season*10+e,season,e,name,aired::date,minutes,newest
FROM clock CROSS JOIN (VALUES
 (21,0,1,'A special','2020-01-01',10),(21,1,1,'One','2020-02-01',45),(21,1,2,NULL,NULL,NULL),(21,1,3,'Three','2020-02-15',50),
 (21,2,1,'Four','2021-02-01',40),(21,2,2,'Five','2021-02-08',41),
 (22,0,1,'Before','2023-12-24',5),(22,1,1,'One','2024-01-01',30),(22,1,2,'Two',NULL,31),(22,1,3,'Three','2024-01-15',32),
 (22,1,4,'Far away','2999-01-01',33),(22,1,5,NULL,NULL,NULL),
 (23,1,1,'One',NULL,20),(23,1,2,'Two',NULL,21),(27,1,1,'One','2018-01-01',22),(27,1,2,'Two','2018-01-08',23),(28,1,1,'One','2017-01-01',60)
) s(n,season,e,name,aired,minutes);

-- `updated` are minutes before the newest.
-- 5 has every row of 1, with its own ids.
CREATE TEMP TABLE people(person,who) AS VALUES(1,'watch-owner'),(2,'watch-friend'),(3,'watch-blocked'),(4,'watch-stranger'),(5,'watch-web'),(6,'watch-asks'),(7,'watch-other');
INSERT INTO public.watch_entries(id,user_id,title_id,kind,status,rating,liked,favourite_position,import_source,version,deleted_at,visibility,hidden_by_admin_at,created_at,updated_at)
SELECT pg_temp.ref('fe'||p.person,e.n),p.who,pg_temp.ref('fa0',e.n),CASE WHEN e.n>20 THEN 'tv' ELSE 'movie' END,e.status,e.rating,e.liked,e.pick,e.source,e.version,
 CASE WHEN e.gone THEN newest END,e.visibility,CASE WHEN e.hidden THEN newest END,newest-(e.updated+2000)*interval '1 minute',newest-e.updated*interval '1 minute'
FROM clock CROSS JOIN (VALUES
 (1,1,'watched',9::int,true,1::int,NULL,3,'followers',10,false,false),
 (1,2,'watchlist',NULL,false,NULL,NULL,1,'private',20,false,false),
 (1,3,'watched',5,false,NULL,'letterboxd',1,'public',30,false,false),
 (1,4,'watched',NULL,false,NULL,NULL,1,'followers',40,false,false),
 (1,5,'watched',6,true,3,NULL,1,'private',50,false,false),
 (1,6,'watched',6,false,NULL,NULL,2,'followers',51,false,false),
 (1,9,'watched',1,false,NULL,NULL,1,'followers',60,false,false),
 (1,10,'watched',4,false,NULL,NULL,1,'private',70,false,true),
 (1,11,'watched',8,true,NULL,NULL,6,'followers',1,true,false),
 (1,21,'finished',10,false,2,NULL,4,'followers',15,false,false),
 (1,22,'watching',NULL,true,NULL,NULL,1,'followers',5,false,false),
 (1,23,'watchlist',NULL,false,NULL,NULL,1,'public',80,false,false),
 (1,24,'paused',NULL,false,NULL,NULL,1,'private',90,false,false),
 (1,25,'watching',NULL,false,NULL,NULL,1,'followers',95,false,false),
 (1,26,'dropped',3,false,NULL,NULL,1,'followers',100,false,false),
 (1,28,'watching',7,false,NULL,NULL,1,'public',110,false,false),
 (2,1,'watched',2,false,NULL,NULL,1,'followers',210,false,false),
 (2,7,'watched',NULL,true,4,NULL,1,'public',220,false,false),
 (2,22,'watching',8,false,NULL,NULL,1,'followers',230,false,false),
 (2,21,'dropped',NULL,false,NULL,NULL,1,'private',240,false,false),
 (3,1,'watched',3,false,NULL,NULL,1,'followers',310,false,false),
 (4,1,'watched',7,false,NULL,'letterboxd',1,'public',410,false,false),
 (6,1,'watched',9,true,1,NULL,3,'followers',610,false,false),
 (6,2,'watchlist',NULL,false,NULL,NULL,1,'private',620,false,false),
 (6,5,'watched',6,false,NULL,NULL,1,'public',630,false,false),
 (6,22,'watching',NULL,false,NULL,NULL,2,'followers',640,false,false),
 (6,21,'finished',10,true,1,NULL,1,'private',650,false,false),
 (6,10,'watched',4,false,NULL,NULL,1,'private',660,false,true),
 (7,1,'watched',5,false,NULL,NULL,1,'followers',710,false,false)
) e(person,n,status,rating,liked,pick,source,version,visibility,updated,gone,hidden) JOIN people p ON p.person=e.person OR (p.person,e.person)=(5,1);

-- `k` is the last part of the id. 4 and 5 were written down at one moment, and 5 was saved later.
INSERT INTO public.watch_logs(id,user_id,entry_id,watched_on,logged_at,rating,rewatch,review,tags,import_source,external_id,log_target,season_number,version,deleted_at,created_at,updated_at)
SELECT pg_temp.ref('fd'||p.person,l.k),p.who,pg_temp.ref('fe'||p.person,l.n),l.watched::date,newest-l.logged*interval '1 minute',l.rating,l.again,l.review,l.tags,
 CASE WHEN l.external IS NOT NULL THEN 'letterboxd' END,l.external,l.target,l.season,l.version,CASE WHEN l.gone THEN newest END,
 newest-(3000-l.k)*interval '1 minute',newest-(3000-l.k)*interval '1 minute'
FROM clock CROSS JOIN (VALUES
 (1,1,1,'2024-03-05',1000,9::int,false,'A review of the owner',ARRAY['sea','a b'],NULL,NULL,NULL::int,1,false),
 (1,2,1,'2023-12-31',1010,7,true,NULL,'{}',NULL,NULL,NULL,2,false),
 (1,3,1,NULL,1020,NULL,false,NULL,'{}',NULL,NULL,NULL,1,false),
 (1,4,3,'2024-03-05',1030,5,false,'An imported review','{}','letterboxd-1',NULL,NULL,1,false),
 (1,5,5,'2024-03-05',1030,6,false,'A private review','{}',NULL,NULL,NULL,1,false),
 (1,6,6,'2024-02-29',1040,NULL,false,'A day that few years have','{leap}',NULL,NULL,NULL,1,false),
 (1,7,4,'2024-01-01',1050,4,false,NULL,'{}',NULL,NULL,NULL,1,false),
 (1,8,21,'2024-03-01',1060,10,false,'All of it','{}',NULL,'show',NULL,1,false),
 (1,9,21,'2024-02-01',1070,8,false,NULL,'{}',NULL,'season',1,3,false),
 (1,10,22,'2024-03-04',1080,NULL,false,'The specials','{}',NULL,'season',0,1,false),
 (1,11,10,'2024-03-02',1090,4,false,'A hidden review','{}',NULL,NULL,NULL,1,false),
 (1,12,11,'2024-03-03',1100,8,false,'never-return','{}',NULL,NULL,NULL,1,false),
 (1,13,1,'2024-03-06',1110,1,false,'never-return','{}',NULL,NULL,NULL,2,true),
 (1,14,9,'2022-12-31',1120,1,true,NULL,'{}',NULL,NULL,NULL,1,false),
 (1,15,26,NULL,1130,3,false,NULL,'{}',NULL,'show',NULL,1,false),
 (2,1,1,'2024-03-04',1200,2,false,'A review of the friend','{}',NULL,NULL,NULL,1,false),
 (2,2,7,'2023-06-15',1210,NULL,false,NULL,'{}',NULL,NULL,NULL,1,false),
 (3,1,1,'2024-03-03',1300,3,false,'A review of the blocked one','{}',NULL,NULL,NULL,1,false),
 (4,1,1,'2024-03-02',1400,7,false,'A review of the stranger','{}','letterboxd-1',NULL,NULL,1,false),
 (6,1,1,'2024-03-05',1600,9,false,repeat('Long. ',100),ARRAY['sea'],NULL,NULL,NULL,1,false),
 (6,2,1,'2023-12-31',1610,7,true,NULL,'{}',NULL,NULL,NULL,1,false),
 (6,3,5,NULL,1620,6,false,'An odd day','{}',NULL,NULL,NULL,1,false),
 (6,4,21,'2024-02-01',1630,8,false,NULL,'{}',NULL,'season',1,1,false),
 (6,5,10,'2024-03-02',1640,4,false,'A hidden review','{}',NULL,NULL,NULL,1,false),
 (7,1,1,'2024-03-04',1700,5,false,'A review of the other one','{}',NULL,NULL,NULL,1,false)
) l(person,k,n,watched,logged,rating,again,review,tags,external,target,season,version,gone) JOIN people p ON p.person=l.person OR (p.person,l.person)=(5,1);
INSERT INTO public.watch_episode_plays(id,user_id,entry_id,episode_id,watched_on,deleted_at,created_at,updated_at)
SELECT pg_temp.ref('ff'||p.person,w.episode),p.who,pg_temp.ref('fe'||p.person,w.episode/100),pg_temp.ref('fc0',w.episode),w.watched::date,
 CASE WHEN w.gone THEN newest END,newest-(w.episode+1000)*interval '1 minute',newest-(w.episode+1000)*interval '1 minute'
FROM clock CROSS JOIN (VALUES
 (1,2101,'2024-02-10',false),(1,2111,'2024-02-11',false),(1,2112,'2024-02-11',false),(1,2113,NULL,false),(1,2121,'2024-03-05',false),(1,2122,'2024-03-05',false),
 (1,2211,'2024-03-04',false),(1,2213,'2024-03-05',true),(1,2811,'2023-12-31',false),
 (2,2211,'2024-03-02',false),(2,2212,'2024-03-03',false),
 (6,2211,'2024-03-04',false),(6,2111,'2024-02-11',false),(6,2112,'2024-02-11',false),(6,2113,'2024-02-12',false),(6,2121,'2024-02-13',false),(6,2122,'2024-02-13',false)
) w(person,episode,watched,gone) JOIN people p ON p.person=w.person OR (p.person,w.person)=(5,1);
INSERT INTO public.watch_season_ratings(user_id,entry_id,season_number,rating,version,deleted_at,created_at,updated_at)
SELECT p.who,pg_temp.ref('fe'||p.person,r.n),r.season,r.rating,r.version,CASE WHEN r.gone THEN newest END,newest-interval '1 hour',newest-interval '1 hour'
FROM clock CROSS JOIN (VALUES(1,21,1,8,1,false),(1,21,2,9,2,false),(1,22,0,1,1,true),(6,21,1,7,1,false)) r(person,n,season,rating,version,gone) JOIN people p ON p.person=r.person OR (p.person,r.person)=(5,1);

-- What the test asks the database itself, so that it does not trust the answers for it. It
-- asks once, when it starts. From then on it is another day where the first one lives than in
-- UTC. This file may have run before midnight, and then it would be the same day by now.
CREATE FUNCTION watching_test.clock() RETURNS TABLE(newest timestamp,hours integer) LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 WITH z AS (SELECT CASE WHEN early THEN 'Etc/GMT+12' ELSE 'Etc/GMT-14' END AS name,CASE WHEN early THEN -12 ELSE 14 END AS hours
   FROM (SELECT extract(hour FROM now() AT TIME ZONE 'UTC')<11 AS early) t),
 lives AS (UPDATE public.user_preferences p SET preferences=jsonb_build_object('timezone',z.name) FROM z WHERE p.user_id IN ('watch-owner','watch-web','watch-asks'))
 SELECT c.newest,z.hours FROM watching_test.clock c,z $$;
-- The addresses of pictures that TMDB gives, this many days old. NULL is none at all.
CREATE FUNCTION watching_test.images(days integer) RETURNS void LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 DELETE FROM public.tmdb_configuration;
 INSERT INTO public.tmdb_configuration(id,secure_base_url,poster_sizes,backdrop_sizes,fetched_at)
 SELECT 'images','https://pictures.example.test/t/p/','["w92","w342","w780"]','["w300","w1280"]',now()-days*interval '1 day' WHERE days IS NOT NULL $$;
-- Every row that a change of the shelf writes, for one account.
-- A new entry has another id in each run, and its title does not.
CREATE FUNCTION watching_test.rows(person text) RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog AS $$
 SELECT jsonb_build_object(
  'entries',(SELECT jsonb_agg(to_jsonb(e)-'user_id' ORDER BY e.title_id,e.created_at,e.id) FROM public.watch_entries e WHERE e.user_id=person),
  'logs',(SELECT jsonb_agg(to_jsonb(l)-'user_id' ORDER BY e.title_id,e.created_at,l.created_at,l.id) FROM public.watch_logs l JOIN public.watch_entries e ON e.id=l.entry_id WHERE l.user_id=person),
  'plays',(SELECT jsonb_agg(jsonb_build_array(p.entry_id,p.episode_id,p.watched_on,p.version,p.deleted_at IS NOT NULL) ORDER BY e.title_id,e.created_at,p.episode_id,p.created_at,p.id) FROM public.watch_episode_plays p JOIN public.watch_entries e ON e.id=p.entry_id WHERE p.user_id=person),
  'season ratings',(SELECT jsonb_agg(jsonb_build_array(r.entry_id,r.season_number,r.rating,r.version,r.deleted_at IS NOT NULL) ORDER BY e.title_id,e.created_at,r.season_number,r.created_at,r.id) FROM public.watch_season_ratings r JOIN public.watch_entries e ON e.id=r.entry_id WHERE r.user_id=person),
  'sharing',(SELECT s.watching_visibility FROM public.user_social_settings s WHERE s.user_id=person),
  'jobs',(SELECT jsonb_agg(x.job ORDER BY x.job::text) FROM (SELECT DISTINCT jsonb_build_array(j.action,j.payload) AS job FROM public.kamille_api_media_jobs j WHERE j.user_id=person) x),
  'receipts',(SELECT jsonb_agg(jsonb_build_array(k.key,k.status,k.result) ORDER BY k.key) FROM public.api_idempotency_keys k WHERE k.user_id=person),
  'requests of the assistant',(SELECT jsonb_agg(jsonb_build_array(m.client_request_id,m.tool) ORDER BY m.client_request_id) FROM public.muse_watch_requests m WHERE m.user_id=person),
  'streak',(SELECT jsonb_agg(d.day ORDER BY d.day) FROM public.streak_days d WHERE d.user_id=person)) $$;
REVOKE ALL ON ALL FUNCTIONS IN SCHEMA watching_test FROM PUBLIC;
GRANT USAGE ON SCHEMA watching_test TO kamille_parity_auth;
GRANT EXECUTE ON ALL FUNCTIONS IN SCHEMA watching_test TO kamille_parity_auth;
DROP TABLE people;
