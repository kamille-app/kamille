-- Six accounts for books_answers.rs: one with a full shelf and a library at Hardcover,
-- a friend whose library is being read, a stranger who only follows the first one and has
-- to connect again, one whose last sync failed, one whose last sync never
-- ended, and one with nothing. No other test uses or
-- changes them, and every title is made up.
-- Every time has a fixed distance to `newest`. Most distances differ, so that an answer
-- shows which row it came from. Days of reading are fixed, and no row depends on today.
SET timezone='UTC';
INSERT INTO public."user"(id,name,username,email,email_verified,created_at,updated_at)
SELECT id,'Name of '||id,id,id||'@example.test',true,now(),now()
FROM unnest(ARRAY['books-reader','books-friend','books-stranger','books-failed','books-empty','books-interrupted']) id;
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT u.id,u.id,u.id,'credential',a.password,now(),now()
FROM public."user" u CROSS JOIN public.account a WHERE a.id='auth-parity' AND u.id LIKE 'books-%';
INSERT INTO public.follows(follower_id,followed_id,created_at,updated_at) VALUES
 ('books-reader','books-friend',now(),now()),('books-friend','books-reader',now(),now()),
 ('books-stranger','books-reader',now(),now());
-- books_test.clock() says where the first one lives.
INSERT INTO public.user_preferences(user_id,preferences,created_at,updated_at) VALUES('books-reader','{}',now(),now());

CREATE SCHEMA books_test;
CREATE TABLE books_test.clock AS SELECT date_trunc('minute',now()::timestamp)-interval '1 day' AS newest;
CREATE TEMP VIEW clock AS SELECT newest FROM books_test.clock;

-- The catalogue. Stored covers: 1 is public, 2 is only signed, 3 was deleted.
INSERT INTO public.storage_files(id,user_id,bucket,region,key,folder,filename,content_type,size_bytes,is_public,source,status,s3_uri,http_url,created_at,updated_at,deleted_at)
SELECT ('bf000000-0000-4000-8000-00000000000'||i)::uuid,CASE WHEN i=2 THEN 'books-reader' END,'images','auto','books/cover-'||i||'.jpg','books',
 'cover-'||i||'.jpg','image/jpeg',1000,i<>2,'integration','verified','s3://images/books/'||i,'https://unused.example/'||i,now(),now(),
 CASE WHEN i=3 THEN now() END FROM generate_series(1,3) i;
INSERT INTO public.books(id,hardcover_book_id,title,subtitle,authors,series_name,series_position,page_count,audio_seconds,
 isbn_13,isbn_10,first_publication_year,hardcover_slug,cover_file_id,cover_source_url,default_edition_id,details_fetched_at,created_at,updated_at)
SELECT ('bb000000-0000-4000-8000-0000000000'||lpad(n::text,2,'0'))::uuid,880000+n,title,subtitle,authors,series,position,pages,seconds,
 isbn13,isbn10,year,slug,('bf000000-0000-4000-8000-00000000000'||file)::uuid,cover,edition,now(),now(),now() FROM (VALUES
 (1,'Ash Garden','A Beginning',ARRAY['Ada Ashby'],'The Gardens','1',320,NULL,'9780000880011','0000880019',2001,'ash-garden',1,'https://covers.invalid/ash',8801),
 (2,'birch Garden',NULL,ARRAY['Bo Birch','Ada Ashby'],'The Gardens',NULL,NULL,36000,NULL,NULL,2002,'birch garden/2',2,NULL,8802),
 (3,'Cedar Garden','With "Quotes"',ARRAY['Cy Cedar'],'','3',410,NULL,'9780000880035',NULL,2003,'cedar-garden',NULL,'https://covers.invalid/cedar',8803),
 (4,'Dogwood Garden',NULL,ARRAY[]::text[],NULL,NULL,0,NULL,NULL,NULL,NULL,NULL,NULL,'http://covers.invalid/dogwood',NULL),
 (5,'Elm Garden',NULL,ARRAY['Ed Elm'],NULL,NULL,150,NULL,NULL,NULL,2005,'',3,NULL,8805),
 (6,'Elm Garden',NULL,ARRAY['Another Elm'],NULL,NULL,100,NULL,NULL,NULL,2006,'elm-garden-2',NULL,NULL,8806),
 (7,'Fir Garden',NULL,ARRAY['Fi Fir'],NULL,NULL,NULL,7200,NULL,NULL,2007,'fir-garden',NULL,NULL,8807),
 (8,'Gorse Garden',NULL,ARRAY['Gil Gorse'],NULL,NULL,200,NULL,NULL,NULL,2008,'gorse-garden',NULL,'https://covers.invalid/gorse',8808),
 (9,'Hazel Garden',NULL,ARRAY['Hal Hazel'],NULL,NULL,500,NULL,NULL,NULL,2009,'hazel-garden',NULL,NULL,8809),
 (10,'Ivy Garden',NULL,ARRAY['Ian Ivy'],NULL,NULL,90,NULL,NULL,NULL,2010,'ivy-garden',NULL,NULL,8810),
 (11,'Juniper Garden',NULL,ARRAY['Jo Juniper'],NULL,NULL,70,NULL,NULL,NULL,2011,'juniper-garden',NULL,NULL,8811),
 (12,'Maple Garden',NULL,ARRAY['May Maple'],NULL,NULL,60,NULL,NULL,NULL,2012,'maple-garden',NULL,NULL,8812),
 (13,'Nettle Garden',NULL,ARRAY['Ned Nettle'],NULL,NULL,40,NULL,NULL,NULL,2013,'nettle-garden',NULL,NULL,8813)
) b(n,title,subtitle,authors,series,position,pages,seconds,isbn13,isbn10,year,slug,file,cover,edition);
-- Books on nobody's shelf, for the search. More than ten have the word. One has it only
-- as its author, one as its whole title, and one with a sign that LIKE knows.
INSERT INTO public.books(id,hardcover_book_id,title,authors,page_count,first_publication_year,cover_file_id,cover_source_url,created_at,updated_at)
SELECT ('bb000000-0000-4000-8000-0000000001'||lpad(n::text,2,'0'))::uuid,880100+n,title,ARRAY[author],n*10,1900+n,
 CASE WHEN n=1 THEN 'bf000000-0000-4000-8000-000000000001'::uuid END,CASE WHEN n=2 THEN 'https://covers.invalid/found' END,now(),now() FROM (
 SELECT n,'Quillwort '||chr(64+n) AS title,'Author '||n AS author FROM generate_series(1,9) n UNION ALL VALUES
 (10,'quillwort','Author 10'),(11,'Notes on Ponds','Quillwort, Q.'),(12,'The Quillwort','Author 12'),(13,'Quillwort A','Author 13'),
 (21,'Qwz Ant','Author 21'),(22,'qwz bee','Author 22'),(23,'Qwz Cat','Author 23'),(24,'A Qwz','Author 24'),(25,'Qwz_Dog','Author 25'),
 (31,'Zebrawood 1','Author 31'),(32,'Zebrawood 2','Author 32')) s(n,title,author);

CREATE FUNCTION pg_temp.entry(person integer,n integer) RETURNS uuid LANGUAGE sql IMMUTABLE AS
 $$ SELECT ('be'||person||'00000-0000-4000-8000-0000000000'||lpad(n::text,2,'0'))::uuid $$;
CREATE FUNCTION pg_temp.read(person integer,n integer) RETURNS uuid LANGUAGE sql IMMUTABLE AS
 $$ SELECT ('b5'||person||'00000-0000-4000-8000-0000000000'||lpad(n::text,2,'0'))::uuid $$;
CREATE TEMP TABLE people(person,who) AS VALUES(1,'books-reader'),(2,'books-friend'),(3,'books-stranger'),(4,'books-failed'),(6,'books-interrupted');

-- `added` and `updated` are minutes before the newest. 5 and 6 have the same title, finish
-- and time of the last change. 7 and 8 were added at one moment, and 13 a microsecond
-- after 12. The day of the newest is that of no other.
INSERT INTO public.reading_entries(id,user_id,book_id,status,rating,review,review_has_spoilers,private_notes,owned,visibility,
 added_at,updated_at,created_at,version,deleted_at,import_source,hidden_by_admin_at)
SELECT pg_temp.entry(e.person,e.n),p.who,('bb000000-0000-4000-8000-0000000000'||lpad(e.n::text,2,'0'))::uuid,e.status,e.rating,e.review,e.spoilers,e.notes,
 e.owned,e.visibility,c.newest-e.added*interval '1 minute'+CASE WHEN e.person=1 AND e.n=13 THEN interval '1 microsecond' ELSE interval '0' END,
 c.newest-e.updated*interval '1 minute',now(),e.version,CASE WHEN e.gone THEN now() END,e.source,CASE WHEN e.hidden THEN now() END
FROM clock c CROSS JOIN (VALUES
 (1,1,'currently_reading',NULL::numeric,NULL,false,NULL,false,'followers',0,50,1,false,NULL,false),
 (1,2,'currently_reading',NULL,'  ',false,'Notes of the reader',true,'private',100,10,2,false,NULL,false),
 (1,3,'read',4.5,'A review of the reader',true,NULL,false,'followers',30,20,3,false,NULL,false),
 (1,4,'read',3,NULL,false,NULL,false,'public',40,30,1,false,NULL,false),
 (1,5,'read',5,'A private review',false,NULL,false,'private',60,40,1,false,NULL,false),
 (1,6,'read',0.5,'An imported review',false,NULL,false,'followers',50,40,1,false,'goodreads',false),
 (1,7,'paused',NULL,NULL,false,NULL,false,'public',80,60,4,false,NULL,false),
 (1,8,'want_to_read',NULL,NULL,false,'A gift',true,'followers',80,70,1,false,NULL,false),
 (1,9,'did_not_finish',1.5,'Not for the reader',false,NULL,false,'followers',90,80,1,false,NULL,false),
 (1,10,'ignored',NULL,NULL,false,NULL,false,'followers',110,5,1,false,NULL,false),
 (1,11,'read',4,'A removed review',false,NULL,false,'followers',120,1,6,true,NULL,false),
 (1,12,'read',2,'A hidden review',false,NULL,false,'private',130,90,1,false,NULL,true),
 (1,13,'currently_reading',NULL,NULL,false,NULL,false,'private',130,100,1,false,NULL,false),
 (2,3,'read',2.5,'A review of the friend',false,'Notes of the friend',true,'followers',210,200,1,false,NULL,false),
 (2,1,'currently_reading',NULL,NULL,false,NULL,false,'public',220,210,7,false,NULL,false),
 (2,5,'read',1,'The friend keeps this',false,NULL,false,'private',230,220,1,false,NULL,false),
 (3,1,'read',3.5,'A review of the stranger',false,'Notes of the stranger',false,'public',310,300,1,false,NULL,false),
 (3,8,'currently_reading',NULL,NULL,false,NULL,false,'followers',320,310,1,false,NULL,false),
 (4,4,'want_to_read',NULL,NULL,false,NULL,false,'private',410,400,1,false,NULL,false)
) e(person,n,status,rating,review,spoilers,notes,owned,visibility,added,updated,version,gone,source,hidden) JOIN people p USING(person);

-- `k` is the last part of the id and the order in which they were made.
INSERT INTO public.reading_sessions(id,user_id,entry_id,started_on,finished_on,finish_precision,paused_on,progress_pages,progress_seconds,
 progress_percent,edition_id,version,deleted_at,created_at,updated_at)
SELECT pg_temp.read(s.person,s.k),p.who,pg_temp.entry(s.person,s.n),s.started::date,s.finished::date,s.precision,s.paused::date,s.pages,s.seconds,
 s.percent,8800+s.n,s.version,CASE WHEN s.gone THEN now() END,c.newest-(1000-s.k)*interval '1 minute',c.newest-(500-s.k)*interval '1 minute'
FROM clock c CROSS JOIN (VALUES
 (1,1,1,'2024-02-01',NULL,NULL::int,NULL,80,NULL::int,55.5::numeric,1,false),
 (1,2,2,NULL,NULL,NULL,NULL,NULL,900,42.5,2,false),
 (1,3,3,'2024-02-20','2024-03-05',1,NULL,410,NULL,NULL,1,false),
 (1,3,4,'2023-05-01','2023-05-10',NULL,NULL,NULL,NULL,NULL,3,false),
 (1,4,5,'2023-12-31','2024-03-01',2,NULL,NULL,NULL,NULL,1,false),
 (1,5,6,'2024-01-01','2024-03-05',1,'2024-02-01',NULL,NULL,NULL,1,false),
 (1,5,7,NULL,'2024-03-05',3,NULL,NULL,NULL,NULL,1,false),
 (1,6,8,'2024-03-04','2024-03-05',1,NULL,NULL,NULL,NULL,1,false),
 (1,7,9,'2024-01-10',NULL,NULL,'2024-01-15',NULL,1800,NULL,1,false),
 (1,9,10,'2022-12-31','2023-01-01',1,NULL,30,NULL,NULL,1,false),
 (1,10,11,'2024-03-06','2024-03-07',1,NULL,NULL,NULL,NULL,1,false),
 (1,11,12,'2024-03-08','2024-03-09',1,NULL,NULL,NULL,NULL,1,false),
 (1,12,13,NULL,'2021-01-01',3,NULL,NULL,NULL,NULL,1,false),
 (1,13,14,'2024-12-31',NULL,NULL,NULL,NULL,NULL,NULL,1,false),
 (1,13,15,'2024-03-09','2024-03-10',1,NULL,NULL,NULL,NULL,1,true),
 (1,2,16,'2024-03-10',NULL,NULL,NULL,999,NULL,NULL,1,true),
 (2,3,1,'2024-03-01','2024-03-06',1,NULL,NULL,NULL,NULL,1,false),
 (2,1,2,'2024-03-02',NULL,NULL,NULL,300,NULL,NULL,1,false),
 (2,5,3,'2024-03-03','2024-03-04',1,NULL,NULL,NULL,NULL,1,false),
 (2,5,4,'2022-12-30','2022-12-31',1,NULL,NULL,NULL,NULL,1,false),
 (3,1,1,'2024-03-02','2024-03-08',1,NULL,NULL,NULL,NULL,1,false),
 (3,8,2,'2024-03-03',NULL,NULL,NULL,10,NULL,NULL,1,false)
) s(person,n,k,started,finished,precision,paused,pages,seconds,percent,version,gone) JOIN people p USING(person);
-- An import that has ended, from which 6 came.
INSERT INTO public.reading_imports(user_id,status,progress,summary,rows,created_at,updated_at)
SELECT 'books-reader','done','{"cursor":1,"total":1}','{"added":1}','[]',newest,newest FROM clock;

INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
VALUES('hardcover','Hardcover','books','oauth',now(),now()) ON CONFLICT (slug) DO NOTHING;
CREATE TEMP TABLE linked AS SELECT person,who,('ba'||person||'00000-0000-4000-8000-000000000001')::uuid AS id FROM people;
INSERT INTO public.integration_accounts(id,user_id,provider_slug,external_account_id,status,last_synced_at,last_error,created_at,updated_at)
SELECT l.id,l.who,'hardcover',l.person::text,CASE person WHEN 3 THEN 'error' ELSE 'connected' END,
 c.newest-(person*1000)*interval '1 minute',CASE person WHEN 3 THEN 'never-return' END,now(),now() FROM linked l,clock c;
INSERT INTO public.integration_sync_state(account_id,cursor,last_status,last_error,created_at,updated_at)
SELECT id,'{"complete":true,"since":"never-return"}',CASE person WHEN 4 THEN 'error' ELSE 'ok' END,CASE person WHEN 4 THEN 'never-return' END,now(),now() FROM linked;
INSERT INTO public.reading_links(user_id,kind,local_id,remote_id,local_version,synced_at,created_at)
SELECT 'books-reader','entry',pg_temp.entry(1,n),(700+n)::text,1,now(),now() FROM unnest(ARRAY[1,3,12]) n
UNION ALL SELECT 'books-reader','session',pg_temp.entry(1,5),'799',1,now(),now()
UNION ALL SELECT 'books-stranger','entry',pg_temp.entry(3,1),'711',1,now(),now();
-- The history of the syncs. 2 and 3 started together, 4 changed nothing, 5 failed and
-- Hardcover did not take all of 6.
-- That of the friend began in the future, so it runs for as long as the test does.
INSERT INTO public.integration_sync_runs(id,account_id,started_at,finished_at,status,trigger,error,summary,stats,change_count,failed_count,created_at,updated_at)
SELECT ('b9'||r.person||'00000-0000-4000-8000-00000000000'||r.k)::uuid,l.id,c.newest-r.ago*interval '1 minute',
 CASE WHEN r.status<>'running' THEN c.newest-(r.ago-1)*interval '1 minute' END,r.status,r.trigger,r.error,r.summary::jsonb,'{}',r.changes,r.failed,now(),now()
FROM clock c CROSS JOIN (VALUES
 (1,1,10,'ok','scheduled',NULL,'{"v":1,"changes":[{"kind":"book","added":1,"updated":2,"removed":0,"sent":1},{"kind":"reading_session","added":0,"updated":0,"removed":1,"sent":2}]}',7,0),
 (1,2,20,'ok','push',NULL,'{"v":1,"changes":[{"kind":"book","added":0,"updated":0,"removed":0,"sent":1000}]}',1000,0),
 (1,3,20,'ok','manual',NULL,'{"v":1,"changes":[{"kind":"reading_session","added":1}]}',1,0),
 (1,4,30,'ok','scheduled',NULL,'{"v":1,"changes":[]}',0,0),
 (1,5,40,'error','scheduled','never-return','{"v":1,"changes":[{"kind":"book","added":3,"failed":1}]}',3,1),
 (1,6,50,'ok','scheduled',NULL,'{"v":1,"changes":[{"kind":"book","added":0,"updated":0,"removed":0,"sent":1,"sendFailed":2},{"kind":"reading_session","sent":0,"sendFailed":1}]}',1,3),
 (2,1,-4320,'running','manual',NULL,NULL,NULL,NULL),
 (3,1,50,'error','scheduled','never-return',NULL,NULL,1),
 (4,1,60,'error','scheduled','never-return','{"v":1,"changes":[]}',0,1),
 (6,1,70,'running','scheduled',NULL,NULL,NULL,NULL)
) r(person,k,ago,status,trigger,error,summary,changes,failed) JOIN linked l USING(person);

-- What the test asks the database itself, so that it does not trust the answers for it. It
-- asks once, when it starts. From then on it is another day where the first one lives than in
-- UTC. This file may have run before midnight, and then it would be the same day by now.
CREATE FUNCTION books_test.clock() RETURNS TABLE(newest timestamp,hours integer) LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 UPDATE public.user_preferences p SET preferences=jsonb_build_object('timezone',z.name)
 FROM books_test.clock c,(SELECT extract(hour FROM now() AT TIME ZONE 'UTC')<11 AS early) t,
  LATERAL (SELECT CASE WHEN early THEN 'Etc/GMT+12' ELSE 'Etc/GMT-14' END AS name,CASE WHEN early THEN -12 ELSE 14 END AS hours) z
 WHERE p.user_id='books-reader' RETURNING c.newest,z.hours $$;
-- Every row that a change of the shelf writes, for one account.
CREATE FUNCTION books_test.rows(person text) RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog AS $$
 SELECT jsonb_build_object(
  'entries',(SELECT jsonb_agg(to_jsonb(e)-'user_id'-'created_at' ORDER BY e.id) FROM public.reading_entries e WHERE e.user_id=person),
  'sessions',(SELECT jsonb_agg(to_jsonb(s)-'user_id'-'created_at' ORDER BY s.entry_id,s.created_at,s.id) FROM public.reading_sessions s WHERE s.user_id=person),
  'pushes',(SELECT count(*) FROM public.kamille_api_media_jobs j WHERE j.user_id=person AND j.action='hardcover-push' AND j.payload='{}'),
  'other jobs',(SELECT count(*) FROM public.kamille_api_media_jobs j WHERE j.user_id=person AND j.action<>'hardcover-push'),
  'syncs asked for',(SELECT jsonb_agg(j.reason) FROM public.kamille_api_sync_jobs j JOIN public.integration_accounts a ON a.id=j.account_id WHERE a.user_id=person),
  'receipts',(SELECT jsonb_agg(jsonb_build_object('key',k.key,'status',k.status,'result',k.result) ORDER BY k.key) FROM public.api_idempotency_keys k WHERE k.user_id=person),
  'streak',(SELECT jsonb_agg(d.day) FROM public.streak_days d WHERE d.user_id=person)) $$;
-- What waits for a worker. A later part of ci.sh expects only its own.
CREATE FUNCTION books_test.leave() RETURNS void LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 DELETE FROM public.kamille_api_media_jobs WHERE user_id LIKE 'books-%';
 DELETE FROM public.kamille_api_sync_jobs j USING public.integration_accounts a WHERE a.id=j.account_id AND a.user_id LIKE 'books-%' $$;
REVOKE ALL ON ALL FUNCTIONS IN SCHEMA books_test FROM PUBLIC;
GRANT USAGE ON SCHEMA books_test TO kamille_parity_auth;
GRANT EXECUTE ON ALL FUNCTIONS IN SCHEMA books_test TO kamille_parity_auth;
DROP TABLE people,linked;
