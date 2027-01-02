-- Films and shows for films.rs. What is stored of each, and what TMDB says, is in its name.
-- Those from 20 up are the same for the app. `web` and `app` have some on their shelves.
SET TIME ZONE 'UTC';
TRUNCATE public.screen_titles,public.screen_people,public.tmdb_configuration,public.kamille_api_media_jobs CASCADE;
CREATE FUNCTION pg_temp.ref(kind text,n integer) RETURNS uuid LANGUAGE sql AS
 $$ SELECT (kind||'0000000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid $$;
INSERT INTO public.tmdb_configuration(id,secure_base_url,poster_sizes,backdrop_sizes,fetched_at)
VALUES('images','https://image.tmdb.org/t/p/','["w342"]','["w780"]',now());
-- `old` are days since TMDB was asked. NULL for the details means that it was not.
INSERT INTO public.screen_titles(id,kind,tmdb_id,title,year,tv_status,fetched_at,detail_fetched_at,movie_credits_at,created_at,updated_at)
SELECT pg_temp.ref('e',n+more),CASE WHEN tv THEN 'tv' ELSE 'movie' END,990100+n+more,title,year,status,now()-old*interval '1 day',
 CASE WHEN detail THEN now()-old*interval '1 day' END,CASE WHEN detail AND NOT tv THEN now()-old*interval '1 day' END,now(),now()
FROM (VALUES
 (1,false,'Known Harbour',2001,NULL,0,true),
 (2,false,'Bare Harbour',2002,NULL,0,false),
 (3,true,'Bare Lights',2003,NULL,0,false),
 (4,true,'Half Lights',2004,'Ended',0,true),
 (5,false,'Old Harbour',2005,NULL,40,true),
 (6,true,'Old Lights',2006,'Returning Series',2,true),
 (7,false,'Gone Harbour',2007,NULL,0,false),
 (8,false,'Broken Harbour',2008,NULL,0,false),
 (9,false,'Other Harbour',2009,NULL,0,false),
 (10,false,'Old Harbour that breaks',2010,NULL,40,true),
 (11,true,'Nobody''s Lights',2011,'Ended',0,true),
 (12,false,'Expired Harbour',2012,NULL,200,true)) t(n,tv,title,year,status,old,detail), unnest(ARRAY[0,20]) more;
-- Enough to answer a search here, unless it is for too few letters. One is too old to count.
INSERT INTO public.screen_titles(id,kind,tmdb_id,title,original_title,fetched_at,detail_fetched_at,created_at,updated_at)
SELECT pg_temp.ref('e',n),CASE WHEN n=63 THEN 'tv' ELSE 'movie' END,990100+n,title,original,now()-old*interval '1 day',now()-n*interval '1 hour',now(),now() FROM (VALUES
 (61,'Tern One',NULL,0),(62,'The Second','Tern Two',10),(63,'Tern Three',NULL,20),(64,'A Tern',NULL,0),(65,'Tern Five',NULL,170),(66,'Tern Six',NULL,190),
 (71,'Ibis One',NULL,0),(72,'Ibis Two',NULL,160)) t(n,title,original,old);
INSERT INTO public.screen_seasons(id,title_id,season_number,name,fetched_at,episodes_fetched_at)
SELECT pg_temp.ref('f',(n+more)*10+season),pg_temp.ref('e',n+more),season,'Season '||season,now()-old*interval '1 day',CASE WHEN n=6 THEN now()-old*interval '1 day' END
FROM (VALUES(4,1,0),(4,2,0),(4,3,0),(6,1,2),(11,1,0)) s(n,season,old), unnest(ARRAY[0,20]) more;
INSERT INTO public.screen_people(tmdb_id,name,fetched_at,filmography_at)
VALUES(9901,'Ann Actor',now(),NULL),(9902,'Ben Actor',now(),NULL),(9903,'Cy Actor',now(),now()),(9904,'Di Actor',now()-interval '200 days',NULL);
INSERT INTO public.screen_movie_credits(title_id,person_id,source,role,"character","position",fetched_at) VALUES
 (pg_temp.ref('e',1),9901,'movie','director',NULL,0,now()),(pg_temp.ref('e',1),9901,'movie','actor','The Captain',0,now()),
 (pg_temp.ref('e',1),9902,'movie','actor',NULL,1,now()),(pg_temp.ref('e',1),9903,'movie','actor','Kim',2,now()),
 (pg_temp.ref('e',1),9904,'movie','actor','Long ago',3,now()),
 (pg_temp.ref('e',61),9902,'movie','actor','A tern',0,now()),(pg_temp.ref('e',61),9903,'person','actor','A bird',0,now()),
 (pg_temp.ref('e',62),9903,'movie','director',NULL,0,now()-interval '190 days');
INSERT INTO public.watch_entries(id,user_id,title_id,kind,status,created_at,updated_at)
SELECT pg_temp.ref(CASE who WHEN 'web' THEN 'a' ELSE 'b' END,100+n),who,pg_temp.ref('e',n+CASE who WHEN 'web' THEN 0 ELSE 20 END),
 CASE WHEN n IN (3,4,6) THEN 'tv' ELSE 'movie' END,'watchlist',now(),now()-n*interval '1 minute'
FROM unnest(ARRAY['web','app']) who, unnest(ARRAY[1,3,4,5,6,10]) n;
