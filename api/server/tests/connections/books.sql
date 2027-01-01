-- Books of the shelves of `web` and `app`, beside the data of data.sql. Every cover has a
-- host that does not exist.
SET TIME ZONE 'UTC';
INSERT INTO public.books(id,hardcover_book_id,title,authors,isbn_10,isbn_13,page_count,default_edition_id,cover_source_url,details_fetched_at,created_at,updated_at)
 SELECT ('e0000000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,910000+n,title,ARRAY['Author '||n],
  CASE n WHEN 3 THEN '000091003X' END,CASE n WHEN 3 THEN '9780000910035' END,n*100,8000+n,cover,
  CASE WHEN known THEN timestamp '2026-01-01' END,'2026-01-01','2026-01-01'
 FROM (VALUES
  (1,'Heron One','https://covers.invalid/heron-1',true),(2,'Heron Two',NULL,false),
  (3,'Ibis',NULL,true),
  (4,'Plover A',NULL,true),(5,'Plover B',NULL,true),(6,'plover c','http://covers.invalid/plover',true),
  (7,'Gull','https://covers.invalid/gull',true),(8,'Gull Again',NULL,true),
  (9,'Oi',NULL,true),(10,'The Oi of Oz',NULL,true)
 ) b(n,title,cover,known);
INSERT INTO public.reading_entries(id,user_id,book_id,status,visibility,added_at,deleted_at,created_at,updated_at)
 SELECT ('e1000000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,who,
  ('e0000000-0000-4000-8000-'||lpad(book::text,12,'0'))::uuid,status,'private','2026-02-01',
  CASE WHEN removed THEN timestamp '2026-02-02' END,'2026-02-01','2026-02-01'
 FROM (VALUES(1,'app',1,'currently_reading',false),(2,'app',2,'did_not_finish',false),(3,'web',1,'paused',false),
  (4,'app',7,'currently_reading',true),(5,'web',7,'currently_reading',true)) e(n,who,book,status,removed);
INSERT INTO public.reading_sessions(id,user_id,entry_id,started_on,created_at,updated_at)
 SELECT ('e2000000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,who,
  ('e1000000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,'2026-02-01','2026-02-01','2026-02-01'
 FROM (VALUES(4,'app'),(5,'web')) s(n,who);
