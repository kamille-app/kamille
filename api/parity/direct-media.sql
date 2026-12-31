-- Synthetic, unlinked account fixtures. No provider access or worker needed.
INSERT INTO public.books(id,hardcover_book_id,title,created_at,updated_at)
 VALUES('20170000-0000-4000-b000-000000000001',1914531121,'Rust test book',now(),now());
INSERT INTO public.reading_entries(id,user_id,book_id,status,added_at,created_at,updated_at)
 VALUES('20170000-0000-4000-b000-000000000002','auth-parity','20170000-0000-4000-b000-000000000001','want_to_read',now(),now(),now());
INSERT INTO public.screen_titles(id,kind,tmdb_id,title,fetched_at,detail_fetched_at,created_at,updated_at)
 VALUES('20170000-0000-4000-b000-000000000003','movie',1914531122,'Rust test film',now(),now(),now(),now()),
       ('20170000-0000-4000-b000-000000000004','tv',1914531123,'Rust test show',now(),now(),now(),now());

-- Both covers need resolution, only the viewer's own one may be signed.
INSERT INTO public.storage_files(id,user_id,bucket,region,key,folder,filename,content_type,is_public,source,status,s3_uri,http_url,created_at,updated_at)
SELECT ('41000000-0000-4000-8000-00000000000'||i)::uuid,CASE WHEN i=2 THEN 'auth-provider' ELSE 'auth-parity' END,
 'images','auto','covers/parity-'||i||'.jpg','covers','parity-'||i||'.jpg','image/jpeg',false,
 'integration','verified','s3://images/covers/parity-'||i||'.jpg','https://unused.example/cover-'||i,now(),now()
FROM generate_series(1,2) i;
INSERT INTO public.books(id,hardcover_book_id,title,cover_file_id,created_at,updated_at)
SELECT ('42000000-0000-4000-8000-00000000000'||i)::uuid,1914531121+i,'Reading '||i,
 ('41000000-0000-4000-8000-00000000000'||i)::uuid,now(),now() FROM generate_series(1,2)i;
INSERT INTO public.reading_entries(user_id,book_id,status,added_at,created_at,updated_at)
SELECT 'auth-parity',id,'currently_reading',now(),now(),now() FROM public.books WHERE hardcover_book_id IN (1914531122,1914531123);

-- A film import that is finished, one that runs, and one that failed.
INSERT INTO public.watching_imports(id,user_id,status,counts,progressed_at,created_at,updated_at)
SELECT ('20170000-0000-4000-b000-00000000000'||n)::uuid,'auth-parity',state,'{}',now(),now(),now()
FROM (VALUES(5,'done'),(6,'running'),(7,'failed')) v(n,state);
