-- Short ways to write the shelves of the scenarios in books.rs. An entry, a read and a
-- book without other values are as in `row`, `read` and `details` there, so a sync finds
-- nothing to do for them.
CREATE SCHEMA books_test;
CREATE FUNCTION books_test.id(kind text, who text, n integer) RETURNS uuid LANGUAGE sql AS $$
 SELECT (kind||CASE who WHEN 'me' THEN '1' WHEN 'twin' THEN '2' ELSE '3' END||'00000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid
$$;
CREATE FUNCTION books_test.book(n integer, fields jsonb DEFAULT '{}') RETURNS void LANGUAGE sql AS $$
 INSERT INTO public.books SELECT (jsonb_populate_record(NULL::public.books,jsonb_build_object(
   'id',books_test.id('b0','me',n),'hardcover_book_id',n,'title','Book '||n,'authors',jsonb_build_array('Author '||n),
   'page_count',100+n,'default_edition_id',5000+n,'details_fetched_at',timestamp '2026-01-05',
   'created_at',timestamp '2026-01-01','updated_at',timestamp '2026-01-01')||fields)).*
 ON CONFLICT(hardcover_book_id) DO NOTHING
$$;
CREATE FUNCTION books_test.entry(who text, n integer, fields jsonb DEFAULT '{}') RETURNS void LANGUAGE sql AS $$
 SELECT books_test.book(n);
 INSERT INTO public.reading_entries SELECT (jsonb_populate_record(NULL::public.reading_entries,jsonb_build_object(
   'id',books_test.id('e0',who,n),'user_id',who,'book_id',b.id,'status','read','review_has_spoilers',false,'owned',false,
   'visibility','private','version',3,'added_at',timestamp '2026-01-01',
   'created_at',timestamp '2026-01-01','updated_at',timestamp '2026-01-10')||fields)).*
 FROM public.books b WHERE b.hardcover_book_id=n
$$;
CREATE FUNCTION books_test.read(who text, n integer, k integer, fields jsonb DEFAULT '{}') RETURNS void LANGUAGE sql AS $$
 INSERT INTO public.reading_sessions SELECT (jsonb_populate_record(NULL::public.reading_sessions,jsonb_build_object(
   'id',books_test.id('d0',who,n*100+k),'user_id',who,'entry_id',books_test.id('e0',who,n),'started_on','2026-01-02',
   'version',3,'created_at',timestamp '2026-01-02','updated_at',timestamp '2026-01-10')||fields)).*
$$;
-- What the last sync agreed on: the row as it is, except for `before`. A row that changed
-- here since then is `newer`.
CREATE FUNCTION books_test.link(who text, sort text, local uuid, remote integer, before jsonb, newer boolean) RETURNS void LANGUAGE sql AS $$
 INSERT INTO public.reading_links(user_id,kind,local_id,remote_id,remote_updated_at,local_version,remote_state,synced_at,created_at)
 SELECT who,sort,local,remote::text,'2026-01-10',version-newer::integer,payload->'state'||before,'2026-01-10','2026-01-10'
 FROM public.kamille_shelf_rows(who,sort) WHERE local_id=local
$$;
CREATE FUNCTION books_test.linked(who text, n integer, fields jsonb DEFAULT '{}', before jsonb DEFAULT '{}', newer boolean DEFAULT false) RETURNS void LANGUAGE sql AS $$
 SELECT books_test.entry(who,n,fields);
 SELECT books_test.link(who,'entry',books_test.id('e0',who,n),n+1000,before,newer)
$$;
CREATE FUNCTION books_test.linked_read(who text, n integer, k integer, fields jsonb DEFAULT '{}', before jsonb DEFAULT '{}', newer boolean DEFAULT false) RETURNS void LANGUAGE sql AS $$
 SELECT books_test.read(who,n,k,fields);
 SELECT books_test.link(who,'session',books_test.id('d0',who,n*100+k),n*100+k,before,newer)
$$;

INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('hardcover','Hardcover','books','oauth',now(),now()) ON CONFLICT DO NOTHING;
-- Before every scenario: nothing but one person without a connection, whose shelf no job
-- may touch, and one whose turn comes after everybody who asked for a sync.
CREATE FUNCTION books_test.start() RETURNS void LANGUAGE plpgsql AS $$
DECLARE who text;
BEGIN
 -- The pumps read meanwhile, so nothing may wait for a lock on a whole table.
 UPDATE public.books SET cover_file_id=NULL;
 DELETE FROM public.storage_files;
 DELETE FROM public."user";
 DELETE FROM public.books;
 DELETE FROM public.storage_erasures;
 DELETE FROM public.media_catalog_seeds;
 DELETE FROM public.media_catalog_progress;
 DELETE FROM public.app_problems;
 DELETE FROM public.kamille_api_media_jobs;
 FOREACH who IN ARRAY ARRAY['me','twin','other','last'] LOOP
  INSERT INTO public."user"(id,name,email,created_at,updated_at) VALUES(who,who,who||'@example.invalid',now(),now());
 END LOOP;
 INSERT INTO public.integration_accounts(user_id,provider_slug,external_account_id,status,created_at,updated_at)
  VALUES('other','hardcover','31','revoked','2026-01-01','2026-01-01'),('last','hardcover','32','connected','2026-01-01','2026-01-01');
 INSERT INTO public.integration_sync_state(account_id,cursor,created_at,updated_at)
  SELECT id,'{"fullAttemptAt":"2100-01-01T00:00:00Z"}','2026-01-01','2026-01-01' FROM public.integration_accounts;
 PERFORM books_test.book(190,'{"cover_source_url":"https://assets.hardcover.app/other"}');
 PERFORM books_test.linked('other',101,'{"review":"Of somebody else"}','{"review":null}',true);
 PERFORM books_test.linked_read('other',101,1,'{"progress_pages":9}','{"progressPages":1}',true);
 PERFORM books_test.entry('other',102);
 PERFORM books_test.entry('other',190);
END $$;
