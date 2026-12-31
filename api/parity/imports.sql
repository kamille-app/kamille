-- Two accounts and a small local catalogue for the import rehearsal. The books
-- and films are out of copyright; the ids and ISBNs are made up.
SET timezone TO 'UTC';
INSERT INTO public."user"(id,name,email,created_at,updated_at)
 SELECT id,'Reader',id||'@example.invalid',now(),now() FROM unnest(ARRAY['import-web','import-app']) id;
INSERT INTO public.books(hardcover_book_id,title,authors,isbn_13,isbn_10,first_publication_year,page_count,
  details_fetched_at,created_at,updated_at)
VALUES (970001,'The Time Machine','{H. G. Wells}','9780000970011',NULL,1895,118,now(),now(),now()),
 (970002,'Middlemarch','{George Eliot}','9780000970028','0000970022',1871,880,now(),now(),now()),
 (970003,'Frankenstein','{Mary Shelley}','9780000970035',NULL,1818,280,now(),now(),now()),
 (970004,'Dracula','{Bram Stoker}','9780000970042',NULL,1897,418,now(),now(),now()),
 (970005,'Walden','{Henry David Thoreau}','9780000970059',NULL,1854,352,now(),now(),now());
INSERT INTO public.screen_titles(id,kind,tmdb_id,title,year,fetched_at,detail_fetched_at,created_at,updated_at)
SELECT ('97000000-0000-4000-8000-00000000000'||n)::uuid,'movie',970000+n,title,year,now(),now(),now(),now()
FROM (VALUES (1,'Nosferatu',1922),(2,'The Kid',1921),(3,'The Kid (restored)',1921),
 (4,'Metropolis',1927),(5,'Sherlock Jr.',1924)) film(n,title,year);
INSERT INTO public.tmdb_configuration(id,secure_base_url,poster_sizes,backdrop_sizes,fetched_at)
VALUES ('images','https://image.example.invalid/','["w342"]','["w780"]',now())
ON CONFLICT (id) DO UPDATE SET fetched_at=excluded.fetched_at;
