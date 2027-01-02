-- Short ways to write the scenarios of watching.rs. Films and shows have the number that TMDB
-- has for them, and `days` are the days since it was asked. NULL for the details means never.
CREATE SCHEMA watching_test;
CREATE FUNCTION watching_test.id(kind text, n integer) RETURNS uuid LANGUAGE sql AS $$
 SELECT (kind||'000000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid
$$;
CREATE FUNCTION watching_test.ago(days numeric) RETURNS timestamp LANGUAGE sql AS $$
 SELECT timezone('UTC',clock_timestamp())-days*interval '1 day'
$$;
-- From 2000 on it is a show.
CREATE FUNCTION watching_test.title(n integer, days numeric, detail boolean DEFAULT true, fields jsonb DEFAULT '{}') RETURNS void LANGUAGE sql AS $$
 INSERT INTO public.screen_titles SELECT (jsonb_populate_record(NULL::public.screen_titles,jsonb_build_object(
   'id',watching_test.id('fa',n),'kind',CASE WHEN n<2000 THEN 'movie' ELSE 'tv' END,'tmdb_id',n,'title','Old '||n,'year',1999,
   'poster_path','/old.jpg','tv_status',CASE WHEN n>=2000 THEN 'Ended' END,'fetched_at',watching_test.ago(days),
   'detail_fetched_at',CASE WHEN detail THEN watching_test.ago(days) END,
   'movie_credits_at',CASE WHEN detail AND n<2000 THEN watching_test.ago(days) END,
   'created_at',timestamp '2026-01-01','updated_at',timestamp '2026-01-01')||fields)).*
$$;
CREATE FUNCTION watching_test.season(n integer, season integer, days numeric, episodes numeric DEFAULT NULL) RETURNS void LANGUAGE sql AS $$
 INSERT INTO public.screen_seasons(id,title_id,season_number,name,fetched_at,episodes_fetched_at)
 VALUES(watching_test.id('fb',n*100+season),watching_test.id('fa',n),season,'Old season',watching_test.ago(days),watching_test.ago(episodes));
 INSERT INTO public.screen_episodes(id,title_id,season_id,season_number,episode_number,name,runtime_minutes,fetched_at)
 SELECT watching_test.id('fc',(n*100+season)*10+e),watching_test.id('fa',n),watching_test.id('fb',n*100+season),season,e,'Old episode',30,watching_test.ago(episodes)
 FROM generate_series(1,3) e WHERE episodes IS NOT NULL
$$;
CREATE FUNCTION watching_test.credit(n integer, person integer, days numeric, filmography numeric DEFAULT NULL) RETURNS void LANGUAGE sql AS $$
 INSERT INTO public.screen_people(tmdb_id,name,fetched_at,filmography_at)
 VALUES(person,'Old person',watching_test.ago(days),watching_test.ago(filmography)) ON CONFLICT DO NOTHING;
 INSERT INTO public.screen_movie_credits(title_id,person_id,source,role,"position",fetched_at)
 VALUES(watching_test.id('fa',n),person,'movie','actor',0,watching_test.ago(days))
$$;
CREATE FUNCTION watching_test.has(who text, VARIADIC titles integer[]) RETURNS void LANGUAGE sql AS $$
 INSERT INTO public.watch_entries(user_id,title_id,kind,status,created_at,updated_at)
 SELECT who,id,kind,'watchlist','2026-01-01','2026-01-01' FROM public.screen_titles WHERE tmdb_id=ANY(titles)
$$;
-- What is the most wanted at TMDB, from a list of some day.
CREATE FUNCTION watching_test.seed(sort text, external text, priority real, days integer DEFAULT 0) RETURNS void LANGUAGE sql AS $$
 INSERT INTO public.media_catalog_seeds(kind,external_id,priority,snapshot) VALUES(sort,external,priority,watching_test.ago(days)::date)
$$;
-- The turns of the day so far, and that the next one may come.
CREATE FUNCTION watching_test.turn(n integer, used integer DEFAULT 1) RETURNS void LANGUAGE sql AS $$
 INSERT INTO public.media_catalog_progress(stream,day,spent,turn,next_at,status)
 VALUES('tmdb',watching_test.ago(0)::date,used,n,watching_test.ago(1),'ok')
 ON CONFLICT(stream) DO UPDATE SET day=excluded.day,spent=excluded.spent,turn=excluded.turn,next_at=excluded.next_at,status='ok'
$$;
CREATE FUNCTION watching_test.due() RETURNS void LANGUAGE sql AS $$
 UPDATE public.media_catalog_progress SET next_at=watching_test.ago(1)
$$;
-- What the website leaves for the loop, the one with a smaller `n` earlier. The loop reads all
-- the time, so a job waits for a day until its step begins. `go` begins it.
CREATE FUNCTION watching_test.shows(n integer, who text, VARIADIC titles integer[]) RETURNS void LANGUAGE sql AS $$
 INSERT INTO public.kamille_api_media_jobs(id,user_id,action,payload,available_at)
 VALUES(watching_test.id('fd',n),who,'refresh-shows',jsonb_build_object('titleIds',
   (SELECT jsonb_agg(watching_test.id('fa',t) ORDER BY at) FROM unnest(titles) WITH ORDINALITY l(t,at))),now()+interval '1 day'+n*interval '1 second')
$$;
CREATE FUNCTION watching_test.images(n integer, days numeric) RETURNS void LANGUAGE sql AS $$
 INSERT INTO public.kamille_api_media_jobs(id,user_id,action,payload,available_at)
 VALUES(watching_test.id('fd',n),'me','refresh-images','{}',now()+interval '1 day'+n*interval '1 second');
 DELETE FROM public.tmdb_configuration;
 INSERT INTO public.tmdb_configuration(id,secure_base_url,poster_sizes,backdrop_sizes,fetched_at)
 SELECT 'images','https://image.tmdb.org/t/p/','["w1"]','["w2"]',watching_test.ago(days) WHERE days IS NOT NULL
$$;
CREATE FUNCTION watching_test.go() RETURNS void LANGUAGE sql AS $$
 UPDATE public.kamille_api_media_jobs SET available_at=available_at-interval '2 days' WHERE available_at>now()+interval '12 hours'
$$;
-- The same job in the next step, after the time for which a worker has it.
CREATE FUNCTION watching_test.again() RETURNS void LANGUAGE sql AS $$
 UPDATE public.kamille_api_media_jobs SET available_at=now()+interval '1 day'
$$;
CREATE FUNCTION watching_test.imports(n integer, who text, state text, minutes integer, fields jsonb DEFAULT '{}') RETURNS void LANGUAGE sql AS $$
 INSERT INTO public.watching_imports SELECT (jsonb_populate_record(NULL::public.watching_imports,jsonb_build_object(
   'id',watching_test.id('fe',n),'user_id',who,'status',state,'counts','{"ignoredFiles":2}'::jsonb,'file_name','','file_bytes',0,
   'status_entered_at',watching_test.ago(minutes/1440.0),'tmdb_searches',0,'tmdb_failures',0,'confirm_generation',0,
   'created_at',watching_test.ago(minutes/1440.0),'updated_at',watching_test.ago(minutes/1440.0))||fields)).*;
 INSERT INTO public.watching_import_films(import_id,key,"position",payload) VALUES(watching_test.id('fe',n),'a film',0,'{}')
$$;
-- A table in this list takes no change, as if something was wrong with it.
CREATE TABLE watching_test.broken(name text PRIMARY KEY);
CREATE FUNCTION watching_test.refuse() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path TO 'pg_catalog','pg_temp' AS $$
BEGIN
 IF EXISTS(SELECT FROM watching_test.broken WHERE name=TG_TABLE_NAME) THEN RAISE 'broken on purpose'; END IF;
 RETURN coalesce(NEW,OLD);
END $$;
CREATE TRIGGER broken BEFORE UPDATE ON public.watching_imports FOR EACH ROW EXECUTE FUNCTION watching_test.refuse();
CREATE TRIGGER broken BEFORE UPDATE ON public.reading_imports FOR EACH ROW EXECUTE FUNCTION watching_test.refuse();
CREATE TRIGGER broken BEFORE DELETE ON public.screen_titles FOR EACH ROW EXECUTE FUNCTION watching_test.refuse();
CREATE FUNCTION watching_test.breaks(only_this text) RETURNS void LANGUAGE sql AS $$
 DELETE FROM watching_test.broken; INSERT INTO watching_test.broken SELECT only_this WHERE only_this IS NOT NULL
$$;

-- Before every scenario: some people, and nothing about films. The job of the last one ends a turn of the loop.
CREATE FUNCTION watching_test.start() RETURNS void LANGUAGE plpgsql AS $$
BEGIN
 -- The loops read meanwhile, so nothing may wait for a lock on a whole table.
 DELETE FROM watching_test.broken;
 DELETE FROM public."user";
 DELETE FROM public.kamille_api_media_jobs;
 DELETE FROM public.screen_titles;
 DELETE FROM public.screen_people;
 DELETE FROM public.media_catalog_seeds;
 DELETE FROM public.media_catalog_progress;
 DELETE FROM public.tmdb_configuration;
 DELETE FROM public.app_problems;
 INSERT INTO public."user"(id,name,email,created_at,updated_at)
  SELECT who,'Fixture',who||'@example.invalid',now(),now() FROM unnest(ARRAY['me','other','quiet','busy','slow','new','last']) who;
 INSERT INTO public.session(id,token,user_id,expires_at,created_at,updated_at)
  SELECT who,who,who,now()+interval '30 days',now(),now() FROM unnest(ARRAY['me','quiet']) who;
 INSERT INTO public.push_devices(id,user_id,session_id,token,environment)
  SELECT watching_test.id('ff',row_number() OVER ()::integer),who,who,repeat('a',64-length(who))||who,'production' FROM unnest(ARRAY['me','quiet']) who;
 INSERT INTO public.user_preferences(user_id,preferences,created_at,updated_at)
  VALUES('quiet','{"notifications":{"inApp":{"importFinished":false}}}',now(),now());
END $$;

-- Every row that one of these jobs can write, with a name that stays the same. The ids that
-- the database makes up are left out.
CREATE FUNCTION watching_test.rows() RETURNS TABLE(name text, fields jsonb) LANGUAGE sql STABLE AS $$
 SELECT 'title '||tmdb_id,to_jsonb(t)-'{id,kind,tmdb_id,created_at}'::text[] FROM public.screen_titles t
 UNION ALL SELECT format('title %s, season %s',t.tmdb_id,s.season_number),to_jsonb(s)-'{id,title_id,season_number}'::text[]
  FROM public.screen_seasons s JOIN public.screen_titles t ON t.id=s.title_id
 UNION ALL SELECT format('title %s, season %s, episode %s',t.tmdb_id,e.season_number,lpad(e.episode_number::text,2,'0')),to_jsonb(e)-'{id,title_id,season_id,season_number,episode_number}'::text[]
  FROM public.screen_episodes e JOIN public.screen_titles t ON t.id=e.title_id
 UNION ALL SELECT format('title %s, %s %s by %s',t.tmdb_id,c.role,c.person_id,c.source),to_jsonb(c)-'{title_id,person_id,source,role}'::text[]
  FROM public.screen_movie_credits c JOIN public.screen_titles t ON t.id=c.title_id
 UNION ALL SELECT 'person '||tmdb_id,to_jsonb(p)-'tmdb_id' FROM public.screen_people p
 UNION ALL SELECT format('seed %s %s',kind,external_id),to_jsonb(s)-'{kind,external_id}'::text[] FROM public.media_catalog_seeds s
 UNION ALL SELECT 'progress '||stream,to_jsonb(p)-'stream' FROM public.media_catalog_progress p
 UNION ALL SELECT 'settings '||id,to_jsonb(c)-'id' FROM public.tmdb_configuration c
 UNION ALL SELECT 'job '||right(id::text,1),jsonb_build_object('user',user_id,'action',action,'payload',payload,'kept until',CASE WHEN lease IS NOT NULL THEN available_at END) FROM public.kamille_api_media_jobs j WHERE user_id<>'last'
 UNION ALL SELECT format('import %s of %s',right(id::text,1),user_id),to_jsonb(i)-'{id,user_id}'::text[] FROM public.watching_imports i
 UNION ALL SELECT format('film of import %s',right(import_id::text,1)),jsonb_build_object('title',(SELECT tmdb_id FROM public.screen_titles WHERE id=title_id)) FROM public.watching_import_films
 UNION ALL SELECT format('book import of %s from %s',user_id,source),to_jsonb(i)-'{id,user_id,source}'::text[] FROM public.reading_imports i
 UNION ALL SELECT format('notice for %s, %s',user_id,CASE WHEN dedupe_key LIKE 'import:letterboxd:%' THEN dedupe_key ELSE 'of books' END),jsonb_build_object('kind',kind,'outcome',data->'outcome') FROM public.notifications
 UNION ALL SELECT 'alerts left for '||user_id,jsonb_build_object('remaining',remaining) FROM public.push_budgets
 UNION ALL SELECT 'request '||client_request_id,'{}' FROM public.muse_watch_requests
 UNION ALL SELECT 'problem '||p.name,to_jsonb(p.count) FROM (SELECT name,sum(count) count FROM public.app_problems GROUP BY name) p
$$;
