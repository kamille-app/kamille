-- Accounts for imports_answers.rs: one that only looks, one for each of the two kinds of import
-- on the website and in the app, a friend of the first one without Hardcover, one whose
-- Hardcover has to be connected again, one whose storage is full, and one with too many
-- uploads. Every title and name is made up. No other test uses or changes them.
SET timezone='UTC';
CREATE TEMP TABLE people(id text);
INSERT INTO people SELECT unnest(ARRAY['import-reader','import-books-web','import-films-web','import-books-app','import-films-app',
 'import-friend','import-again','import-full','import-often']);
INSERT INTO public."user"(id,name,username,email,email_verified,created_at,updated_at)
SELECT id,'Name of '||id,replace(id,'-','_'),id||'@example.test',true,now(),now() FROM people;
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT p.id,p.id,p.id,'credential',a.password,now(),now() FROM people p CROSS JOIN public.account a WHERE a.id='auth-parity';
INSERT INTO public.follows(follower_id,followed_id,created_at,updated_at)
VALUES ('import-reader','import-friend',now(),now()),('import-friend','import-reader',now(),now());
-- The friend wants no notice of an import.
INSERT INTO public.user_preferences(user_id,preferences,created_at,updated_at)
VALUES ('import-friend','{"notifications":{"inApp":{"importFinished":false}}}',now(),now());
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
VALUES ('hardcover','Hardcover','books','oauth',now(),now()) ON CONFLICT (slug) DO NOTHING;
INSERT INTO public.integration_accounts(user_id,provider_slug,external_account_id,status,last_error,created_at,updated_at)
SELECT id,'hardcover',id,CASE id WHEN 'import-again' THEN 'error' ELSE 'connected' END,CASE id WHEN 'import-again' THEN 'never-return' END,now(),now()
FROM people WHERE id<>'import-friend';

-- The catalogue. The cover of the first book is a file, the second has one elsewhere.
INSERT INTO public.storage_files(id,user_id,bucket,region,key,folder,filename,content_type,size_bytes,is_public,source,status,s3_uri,http_url,created_at,updated_at)
VALUES ('c8f00000-0000-4000-8000-000000000001',NULL,'kamille-uploads','auto','books/garden.jpg','books','garden.jpg','image/jpeg',1000,true,'integration','verified',
 's3://kamille-uploads/books/garden.jpg','https://unused.example/garden',now(),now());
INSERT INTO public.books(id,hardcover_book_id,title,authors,first_publication_year,cover_file_id,cover_source_url,details_fetched_at,created_at,updated_at) VALUES
 ('c8b00000-0000-4000-8000-000000000001',890001,'The Paper Garden','{Ada Example,Ben Sample}',1999,'c8f00000-0000-4000-8000-000000000001',NULL,now(),now(),now()),
 ('c8b00000-0000-4000-8000-000000000002',890002,'A Short Winter','{}',NULL,NULL,'https://covers.example/winter.jpg',now(),now(),now()),
 ('c8b00000-0000-4000-8000-000000000003',890003,'Salt Roads','{Cleo Trial}',2011,NULL,'http://covers.example/salt.jpg',now(),now(),now());
-- The second book is on every shelf already.
INSERT INTO public.reading_entries(user_id,book_id,status,added_at,created_at,updated_at)
SELECT id,'c8b00000-0000-4000-8000-000000000002','read',now(),now(),now() FROM people;
INSERT INTO public.screen_titles(id,kind,tmdb_id,title,year,poster_path,runtime_minutes,episode_count,credits,fetched_at,detail_fetched_at,created_at,updated_at) VALUES
 ('c8c00000-0000-4000-8000-000000000001','movie',890001,'The Lantern',1931,'/lantern.jpg',74,NULL,'[{"name":" Ida Model "},{"name":""},{"name":"Joe Model"}]',now(),now(),now(),now()),
 ('c8c00000-0000-4000-8000-000000000002','movie',890002,'The Lantern',1958,NULL,NULL,NULL,NULL,now(),now(),now(),now()),
 ('c8c00000-0000-4000-8000-000000000003','tv',890003,'Lantern Street',2004,'street.jpg',NULL,12,'[]',now(),now(),now(),now());
DROP TABLE people;

CREATE SCHEMA imports_test;
GRANT USAGE ON SCHEMA imports_test TO kamille_parity_auth;

-- The queue of a server would move a new import on between two requests. So each entry of
-- these accounts waits forever: no server takes one that is not due, and only what a server
-- takes comes to Redis. An entry that one takes all the same is noted.
CREATE TABLE imports_test.entries(what text,job text);
CREATE FUNCTION imports_test.hold() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
BEGIN
 INSERT INTO imports_test.entries VALUES(CASE TG_OP WHEN 'INSERT' THEN 'held' ELSE 'taken' END,NEW.job);
 NEW.available_at:='infinity';
 RETURN NEW;
END $$;
CREATE TRIGGER imports_test_hold BEFORE INSERT OR UPDATE ON public.kamille_import_dispatch
 FOR EACH ROW WHEN (starts_with(NEW.actor,'import-')) EXECUTE FUNCTION imports_test.hold();
-- Takes away what is left, and says how many entries there were.
CREATE FUNCTION imports_test.release() RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
BEGIN
 DELETE FROM public.kamille_import_dispatch WHERE starts_with(actor,'import-');
 RETURN (SELECT jsonb_object_agg(what||' '||job,n) FROM (SELECT what,job,count(*) AS n FROM imports_test.entries GROUP BY what,job) counted);
END $$;

-- The moment that every time of this test has a fixed distance to. The whole minute before
-- it began cannot be one of a row that a server writes.
CREATE TABLE imports_test.clock(newest timestamp);
CREATE FUNCTION imports_test.begin() RETURNS timestamp LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog SET timezone='UTC' AS $$
DECLARE start timestamp:=date_trunc('milliseconds',clock_timestamp()::timestamp)-interval '1 minute';
BEGIN
 INSERT INTO imports_test.clock VALUES(start);
 -- An old import of anybody makes a server look after the books of the one who asks.
 UPDATE public.reading_imports SET updated_at=clock_timestamp()::timestamp+interval '1 day' WHERE NOT starts_with(user_id,'import-');
 DELETE FROM public.tmdb_configuration;
 INSERT INTO public.tmdb_configuration(id,secure_base_url,poster_sizes,backdrop_sizes,fetched_at)
 VALUES('images','https://pictures.example.test/t/p/','["w92","w342"]','["w780"]',now());
 -- As many uploads of books as one hour allows, and as much as one account may store.
 INSERT INTO public.storage_files(user_id,bucket,region,key,folder,filename,content_type,size_bytes,is_public,source,status,s3_uri,http_url,created_at,updated_at)
 SELECT 'import-often','kamille-uploads','auto',f||n,f,'goodreads.csv','text/csv',10,false,'user_upload','pending','s3://unused','https://unused.example',start-interval '9 minutes',start
 FROM generate_series(1,20) n,(VALUES('users/import-often/goodreads-import/2020/01/01/')) folder(f);
 INSERT INTO public.storage_files(user_id,bucket,region,key,folder,filename,content_type,size_bytes,is_public,source,status,s3_uri,http_url,created_at,updated_at)
 VALUES('import-full','kamille-uploads','auto','users/import-full/progress/all','users/import-full/progress/','all.jpg','image/jpeg',5368709120-10,false,'user_upload','verified',
  's3://unused','https://unused.example',start-interval '2 days',start);
 RETURN start;
END $$;

-- Takes away every import of an account.
CREATE FUNCTION imports_test.clear(person text) RETURNS void LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 DELETE FROM public.reading_imports WHERE user_id=person; DELETE FROM public.watching_imports WHERE user_id=person;
 DELETE FROM public.kamille_import_dispatch WHERE actor=person; DELETE FROM public.notifications WHERE user_id=person $$;

-- An import of books whose last step was so many minutes before `newest`.
CREATE FUNCTION imports_test.books(person text,number int,state text,age int) RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog SET timezone='UTC' AS $$
DECLARE at timestamp; counted jsonb; ended jsonb; raw jsonb; seen jsonb;
BEGIN
 SELECT newest-age*interval '1 minute' INTO at FROM imports_test.clock;
 counted:='{"total":6,"done":0,"imported":0,"already":0,"unmatched":0,"invalid":0,"failed":0,"cursor":0}';
 ended:='{"total":6,"done":6,"imported":2,"already":1,"unmatched":1,"invalid":1,"failed":1,"cursor":6,"failures":[]}';
 raw:='{"unmatched":[{"rowNumber":2,"title":"The Paper Garden","review":"never-return"}]}';
 seen:='[{"rowNumber":2,"title":"The Paper Garden","author":"A. Example","kind":"new","status":"read","customShelf":null,"rating":4.5,"finishedOn":"2024-03-02",
    "addedOn":"2024-01-05","review":"never-return","reviewHasSpoilers":true,"privateNotes":"never-return","owned":true,"invalidReason":null,"hardcoverBookId":890001},
   {"rowNumber":3,"title":"A Short Winter","author":"","kind":"already","status":"currently_reading","customShelf":null,"rating":null,"finishedOn":null,"review":null,"hardcoverBookId":890002},
   {"rowNumber":4,"title":"A leaflet","author":"Nobody","kind":"unmatched","status":"want_to_read","customShelf":"to-lend","rating":null,"finishedOn":null,"review":"","hardcoverBookId":null},
   {"rowNumber":5,"title":"","author":"Nobody","kind":"invalid","status":null,"customShelf":null,"rating":null,"finishedOn":null,"review":null,"invalidReason":"Title is missing","hardcoverBookId":null},
   {"rowNumber":6,"title":"Salt Roads","author":"Cleo Trial","kind":"new","status":"paused","customShelf":null,"rating":0.5,"finishedOn":null,"review":null,"hardcoverBookId":890003},
   {"rowNumber":7,"title":"Nowhere here","author":"Cleo Trial","kind":"new","status":"did_not_finish","customShelf":null,"rating":null,"finishedOn":null,"review":null,"hardcoverBookId":890099}]';
 INSERT INTO public.reading_imports(id,user_id,source,status,rows,progress,summary,created_at,updated_at)
 SELECT ('c8100000-0000-4000-8000-'||lpad(number::text,12,'0'))::uuid,person,source,status,rows,progress,summary,at-interval '3 minutes',at FROM (VALUES
  ('matching','goodreads','preview',raw,counted,NULL::jsonb),
  ('matching, second batch','goodreads','preview',raw,counted||'{"total":260,"done":200,"cursor":200}','{"matches":[[2,890001]],"tries":0}'),
  ('matching, second try','storygraph','preview',raw,counted,'{"tries":1}'),
  ('ready','goodreads','preview',seen,counted,NULL),
  ('ready, StoryGraph','storygraph','preview',seen-5-4-3-2-1,counted||'{"total":1}',NULL),
  ('ready, no books','goodreads','preview','[]','{}',NULL),
  ('running','goodreads','running',seen,counted,NULL),
  ('running, second batch','goodreads','running',seen,counted||'{"done":3,"cursor":3,"imported":2,"already":1}',counted||'{"done":3,"cursor":3,"imported":2,"already":1,"failures":[]}'),
  ('running, one failed','goodreads','running',seen,counted||'{"done":1,"cursor":1,"failed":1}',counted||'{"done":1,"cursor":1,"failed":1,"failures":[{"rowNumber":2,"title":"The Paper Garden","reason":"Could not save this book"}]}'),
  ('done','storygraph','done',NULL,ended-'failures',ended),
  ('done, one failed','goodreads','done',NULL,ended-'failures',ended||'{"failures":[{"rowNumber":7,"title":"Nowhere here","reason":"Hardcover did not return this book"},{"title":"No reason"}]}'),
  ('failed','goodreads','failed',NULL,counted,counted||'{"failures":[]}'),
  ('failed, nothing known','goodreads','failed',NULL,'[]',NULL),
  ('failed, other words','goodreads','failed',NULL,'{"total":"6"}','{"cursor":"1","secret":"never-return"}')
 ) s(name,source,status,rows,progress,summary) WHERE name=state;
 IF NOT FOUND THEN RAISE EXCEPTION 'no such books: %',state; END IF;
END $$;

-- The same for films.
CREATE FUNCTION imports_test.films(person text,number int,state text,age int) RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog SET timezone='UTC' AS $$
DECLARE at timestamp; ref uuid:='c8200000-0000-4000-8000-'||lpad(number::text,12,'0'); counted jsonb; ended jsonb;
BEGIN
 SELECT newest-age*interval '1 minute' INTO at FROM imports_test.clock;
 counted:='{"watches":4,"watchedWithoutDate":1,"ratings":3,"reviews":2,"unusedReviews":1,"likes":1,"watchlist":1,"favourites":1,"ignoredFiles":2,"unreadableRows":5,"truncatedReviews":1}';
 ended:='{"added":3,"already":1,"skipped":1,"notFound":1,"failed":0,"ignoredFiles":2,"unreadableRows":5,"unusedReviews":1,"truncatedReviews":1,"failures":[]}';
 INSERT INTO public.watching_imports(id,user_id,status,counts,summary,file_name,file_bytes,status_entered_at,progressed_at,confirm_generation,created_at,updated_at)
 SELECT ref,person,status,counts,summary,file,4321,at-interval '1 minute',progressed,generation,at-interval '3 minutes',at FROM (VALUES
  ('matching','matching',counted,NULL::jsonb,'diary.zip',at,0),
  ('matching, no film yet','matching',counted,NULL,'diary.zip',NULL::timestamp,0),
  ('ready','preview',counted,NULL,'diary.zip',at,0),
  ('ready, many films','preview','{"watches":"4","secret":"never-return"}',NULL,'',NULL,0),
  ('ready, no films','preview','{}',NULL,'empty.zip',NULL,0),
  ('running','running',counted,NULL,'diary.zip',at,1),
  ('done','done',counted,ended,'diary.zip',at,1),
  ('done, one failed','done',counted,ended||'{"failed":2,"failures":[{"name":"The Lantern","reason":"Could not save this film"},{"name":"No reason"}]}','diary.zip',at,1),
  ('failed','failed',counted,'{"added":0,"already":0,"skipped":0,"notFound":0,"failed":0,"failures":[],"error":"Could not match this export."}','diary.zip',at,0),
  ('failed, nothing known','failed','[]',NULL,'diary.zip',NULL,0),
  ('failed, other words','failed','{}','{"added":"3","secret":"never-return"}','diary.zip',NULL,0)
 ) s(name,status,counts,summary,file,progressed,generation) WHERE name=state;
 IF NOT FOUND THEN RAISE EXCEPTION 'no such films: %',state; END IF;
 IF state='ready, many films' THEN
  INSERT INTO public.watching_import_films(import_id,key,position,payload,decision,title_id,candidates,match_state,watches)
  SELECT ref,'Film '||n||chr(31),n,jsonb_build_object('name','Film '||n,'year',NULL,'logs','[]'::jsonb),CASE WHEN n>52 THEN 'not_found' ELSE 'matched' END,
   CASE WHEN n<=52 THEN 'c8c00000-0000-4000-8000-000000000002'::uuid END,'[]','done',0 FROM generate_series(1,104) n;
 ELSIF starts_with(state,'matching') OR starts_with(state,'running') OR state='ready' THEN
  INSERT INTO public.watching_import_films(import_id,key,position,payload,decision,title_id,candidates,match_state,import_state,watches,favourite_position)
  SELECT ref,(f.payload->>'name')||chr(31)||coalesce(f.payload->>'year',''),f.position,f.payload,d.decision,d.title_id,d.candidates,d.match_state,
   CASE WHEN state='running' AND f.position<2 THEN CASE f.position WHEN 0 THEN 'done' ELSE 'failed' END ELSE 'pending' END,f.watches,(f.payload->>'favouritePosition')::int
  FROM (VALUES
   (0,'{"name":"The Lantern","year":1931,"logs":[{"source":"diary","rating":null,"review":null},{"source":"diary","rating":9,"review":"never-return"}],"liked":true,"watchlist":false,"favouritePosition":2}'::jsonb,
     'matched','c8c00000-0000-4000-8000-000000000001'::uuid,'["c8c00000-0000-4000-8000-000000000001"]'::jsonb,2),
   (1,'{"name":"Lantern","year":null,"logs":[{"source":"review","rating":4,"review":"never-return"}],"liked":false,"watchlist":false,"shelfRating":7,"favouritePosition":null}',
     'review',NULL,'["c8c00000-0000-4000-8000-000000000002","c8c00000-0000-4000-8000-000000000003","c8c00000-0000-4000-8000-000000000099"]',0),
   (2,'{"name":"Lantern St.","year":2004,"logs":[{"source":"diary","rating":1,"review":null}],"liked":false,"watchlist":true,"favouritePosition":null}',
     'review','c8c00000-0000-4000-8000-000000000003','["c8c00000-0000-4000-8000-000000000002"]',1),
   (3,'{"name":"Nowhere","year":1999,"logs":[],"liked":false,"watchlist":true,"favouritePosition":null,"searchFailed":true}','not_found',NULL,'[]',0),
   (4,'{"name":"Left alone","year":1950,"logs":[{"source":"diary","rating":null,"review":null}],"liked":false,"watchlist":false,"favouritePosition":null}','skipped',NULL,'["c8c00000-0000-4000-8000-000000000001"]',1)
  ) f(position,payload,decision,title_id,candidates,watches)
  CROSS JOIN LATERAL (SELECT f.decision,f.title_id,f.candidates,'done' AS match_state WHERE NOT starts_with(state,'matching') OR (state='matching' AND f.position<2)
   UNION ALL SELECT NULL,NULL,'[]','pending' WHERE state='matching, no film yet' OR (state='matching' AND f.position>=2)) d;
 END IF;
END $$;

-- The last upload of an account, and what can have happened to it since.
CREATE FUNCTION imports_test.upload(person text) RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog AS $$
 SELECT jsonb_build_object('id',id,'path','/'||bucket||'/'||key) FROM public.storage_files
  WHERE user_id=person AND split_part(folder,'/',3) LIKE '%-import' ORDER BY created_at DESC LIMIT 1 $$;
CREATE FUNCTION imports_test.happened(upload uuid,what text) RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog SET timezone='UTC' AS $$
DECLARE now timestamp:=clock_timestamp()::timestamp;
BEGIN
 CASE what
  WHEN 'reserved 51 minutes ago' THEN UPDATE public.storage_files SET created_at=now-interval '51 minutes' WHERE id=upload;
  WHEN 'read by another server' THEN UPDATE public.storage_files SET status='uploaded',updated_at=now WHERE id=upload;
  WHEN 'read by a server that stopped' THEN UPDATE public.storage_files SET status='uploaded',updated_at=now-interval '6 minutes' WHERE id=upload;
  WHEN 'given up' THEN UPDATE public.storage_files SET deleted_at=now,deleted_reason='upload_abandoned' WHERE id=upload;
 END CASE;
 IF NOT FOUND THEN RAISE EXCEPTION 'no such upload'; END IF;
END $$;
CREATE FUNCTION imports_test.hardcover(person text,connected boolean) RETURNS void LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 DELETE FROM public.integration_accounts WHERE user_id=person AND provider_slug='hardcover';
 INSERT INTO public.integration_accounts(user_id,provider_slug,external_account_id,status,created_at,updated_at) SELECT person,'hardcover',person,'connected',now(),now() WHERE connected $$;

-- Every row that an import writes, for all these accounts.
CREATE FUNCTION imports_test.rows() RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog SET timezone='UTC' AS $$
 SELECT jsonb_agg(jsonb_build_object('table',t,'id',id,'who',who,'row',r) ORDER BY t,who,at,n,id) FROM (
  SELECT 'books' AS t,user_id AS who,created_at AS at,0 AS n,id::text,to_jsonb(i) AS r FROM public.reading_imports i
  UNION ALL SELECT 'films',user_id,created_at,0,id::text,to_jsonb(i) FROM public.watching_imports i
  UNION ALL SELECT 'film',i.user_id,i.created_at,f.position,f.import_id||' '||f.position,jsonb_strip_nulls(to_jsonb(f))-'id'-'prior_captured'-'prior_existed' FROM public.watching_import_films f JOIN public.watching_imports i ON i.id=f.import_id
  UNION ALL SELECT 'file',user_id,created_at,0,id::text,jsonb_strip_nulls(to_jsonb(f)) FROM public.storage_files f WHERE source='user_upload'
  UNION ALL SELECT 'file to erase',f.user_id,e.created_at,0,e.id::text,jsonb_strip_nulls(to_jsonb(e)) FROM public.storage_erasures e JOIN public.storage_files f ON f.id=e.file_id
  UNION ALL SELECT 'waiting',actor,to_timestamp(0),generation,id::text,to_jsonb(d) FROM public.kamille_import_dispatch d
  UNION ALL SELECT 'notice',user_id,created_at,0,id::text,jsonb_strip_nulls(to_jsonb(n)) FROM public.notifications n
  UNION ALL SELECT 'receipt',user_id,to_timestamp(0),status,key::text,jsonb_build_object('user_id',user_id,'status',status,'result',result) FROM public.api_idempotency_keys
 ) rows WHERE starts_with(who,'import-') $$;
REVOKE ALL ON ALL FUNCTIONS IN SCHEMA imports_test FROM PUBLIC;
GRANT EXECUTE ON FUNCTION imports_test.release(),imports_test.begin(),imports_test.clear(text),imports_test.books(text,int,text,int),imports_test.films(text,int,text,int),
 imports_test.upload(text),imports_test.happened(uuid,text),imports_test.hardcover(text,boolean),imports_test.rows() TO kamille_parity_auth;
