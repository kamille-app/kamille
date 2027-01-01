-- Three accounts for music_answers.rs: one with a library, one whose connection
-- ended and one that never connected. No other test uses or changes them.
-- The ciphertext is AES-256-GCM with the disposable server key [1;32], and the
-- comment beside it is its text. Every time has a fixed distance to the newest
-- play. Most distances differ, so that an answer shows which row it came from.
SET timezone='UTC';
INSERT INTO public."user"(id,name,username,email,email_verified,created_at,updated_at)
SELECT id,'Name of '||id,id,id||'@example.test',true,now(),now()
FROM unnest(ARRAY['music-library','music-ended','music-none']) id;
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT u.id,u.id,u.id,'credential',a.password,now(),now()
FROM public."user" u CROSS JOIN public.account a WHERE a.id='auth-parity' AND u.id LIKE 'music-%';

CREATE TEMP TABLE music AS SELECT 'd0000000-0000-4000-8000-000000000001'::uuid AS id,
 date_trunc('milliseconds',now())-interval '1 day' AS newest;
INSERT INTO public.integration_accounts(id,user_id,provider_slug,status,scopes,last_synced_at,created_at,updated_at)
SELECT id,'music-library','spotify','connected','{user-library-read}',newest+interval '2 hours',now(),now() FROM music;
INSERT INTO public.integration_accounts(user_id,provider_slug,status,scopes,last_synced_at,last_error,created_at,updated_at)
SELECT 'music-ended','spotify','error','{user-library-read}',newest-interval '3 days','Access ended.',now(),now() FROM music;
INSERT INTO public.spotify_feed_settings(account_id,enabled_at) SELECT id,newest FROM music;

INSERT INTO public.spotify_items(account_id,first_read_at,expires_at,kind,item_id,details_enc,details_iv)
SELECT m.id,m.newest,CASE WHEN i.until<interval '0' THEN now() ELSE m.newest END+i.until,i.kind,i.item,i.enc,i.iv
FROM music m CROSS JOIN (VALUES
 (interval '6 days','track','Song1','PHVLrYTT1QmXQrTNoXkrnwl3xJMkI6GMeI9xHz0X3bgMmmjoYlKObQEPDtKOn8dIC0BqgyJPBzzReNP1dG1+ETonEacckq1ge6t4d8Tvdf18eE9PuhAHgqKkqq6BgWG8+5rc2Dk7nltmftvQex0=','vMCxGpqClzPdVWRV'), -- {"name":"Aurora","albumId":"Album1","artistIds":["Artist1","Artist2"],"secret":"never-return"}
 ('5 days','track','Song2','ApyyqDhhklh2sn2VtZwNPAh7Pa2IhZPgKt92PQFG3tfsmx793y20f0LRNQgRaaj1i1QnmRIH4UfXD9vlsROy5iAB2KgxJqYQy8pIs8TfZNu791SUDsGk1aVK16/k0bbi8g5PTe8z','pDvBROsfoEST1VY0'), -- {"name":"Borealis","albumId":"Album2","artistIds":["Artist2"],"secret":"never-return"}
 ('6 days','track','Song3','BaUIsZd957Kt2PeNUrgKk5g3E2zRexq0+MbgWoeDOu6cAxv/TTsi4LFIJyPIr3hPOwHN0dBEASV5TgwwRT1m7rqQV6cMSJbx8gh4cmmZy53l7StK4S/3Sjhx1NFGmrZ9eEE=','BwlcUpin293G848k'), -- {"name":"Čas","albumId":"Album1","artistIds":["Artist1"],"secret":"never-return"}
 ('6 days','track','Song4','JsYpO7z/LoJCfAockXrk0/1PTDgjljxOZ9AfRwGTIJ7eSVCbibmqdPIj9dU9xkJXbF9bCsaW3I3yUargnsPK2IfjcD59/B/EssMhM67BsTvQAyWw+z7yecaANJ2Xst1IzZdzT9HRqFWx1+hw+wwP','Afg7+RQ7l+WS15wG'), -- {"name":"Its album expired","albumId":"Album3","artistIds":["Artist1"],"secret":"never-return"}
 ('6 days','album','Album1','YRdlAt2PrE7jhR9vO/y3R4UXdGOi3HYsP0mLbZ0OWuSBLOs2As/OVpghQXwtXBVPK3f8ccpMV5sX1QqzwLTdlcW4EABkdgeE6re0ERsZDjSlzATViARpjeeh82djcKmJg66z','fkOY4Iy1Qb5R+aDN'), -- {"name":"First Album","image":"https://example.test/first","secret":"never-return"}
 ('4 days','album','Album2','1Nqjm4K/lq+/w5Lyabi1axCz6tCgZL3hAFqkpvV44w8IcrsWcsa7xcR+FhwhV41V4+I3+erMFjaTel0kDKc8+oyGaYBSDgYH8CQvBA==','sEuGdOhXQvtod1HK'), -- {"name":"Second Album","image":"http://example.test/second"}
 ('-1 minutes','album','Album3','70tOVa5+lBdUXzEFmpfl1KpsamZmT9vpLrKyVnkJRNTN+XNgMMLZYw==','uTHNcZ/QfpxM9NCK'), -- {"name":"Expired Album"}
 ('6 days','artist','Artist1','gRmTieAKjQnqvPzhu6j19jKArd7qCjISwccXQpuM67hz8xTCEa4LTxFqx2KMxSS7+z4has4TCsoEkkRrvfGIE18sIFNOIm7qxSs6HNWjGqZwtNRFh3SqLQ==','3udJwCtOhXHfi7P+'), -- {"name":"Élodie","image":"https://example.test/elodie","genre":"indie"}
 ('6 days','artist','Artist2','P6GGvGbWegNiL9o4o+BlGGU2r8S5gomhPXku1cHDxp8V+Ufjyup7QWHfdwylYqvRQv2rvWqBCQ==','zXj+GnJqXspJUiA8'), -- {"name":"Björn","genres":[" ","rock"]}
 ('6 days','playlist','ListA','r7kIEUItRlHLT/BLIeTIS2R2SKAKE1lhoGfjeCNJsrZ+2Mm0ZtFZax3nOtyaAk9gZCeWohx0az8j8jOW0YPRQYUdP3zme8gsvyQjYx4UWF/6/V6PxdALdTegeqrS2eXjgdWSUXPyT9Q=','XkMtIVkFhoWXOcC/'), -- {"name":"Zulu","image":"https://example.test/zulu","description":"Slow songs","count":7}
 ('6 days','playlist','ListB','kHEOBKW9usvLcJOsW06FvLy9uChbzS3Z5YMZqdB01ve9L70Q39Ur2F09','RUA9wL5MqCSfKYbj'), -- {"name":"Alpha","count":2}
 ('6 days','playlist','ListC','/m20vmNUNCwfaHp/S4tGXCvwFCqP2aAJk45l8kQpVg7mNTIMM6SIcFIr8E6tgndaTvOd','rS42gzbdQMiUP/EZ') -- {"name":"From a friend","count":40}
) i(until,kind,item,enc,iv);

-- Song4 has no album any more, and an entry without a position is not listed.
INSERT INTO public.spotify_list_entries(account_id,first_read_at,expires_at,list,range,item_id,position)
SELECT m.id,m.newest,m.newest+e.until,e.list,e.range,e.item,e.position FROM music m CROSS JOIN (VALUES
 (interval '6 days','track','short_term','Song2',0),('3 days','track','short_term','Song1',1),
 ('6 days','track','short_term','Song4',2),('6 days','track','short_term','Song3',3),
 ('6 days','track','medium_term','Song3',0),
 ('6 days','artist','short_term','Artist2',0),('3 days','artist','short_term','Artist1',1),
 ('6 days','artist','long_term','Artist1',0),
 ('6 days','playlist','all','ListA',0),('3 days','playlist','all','ListC',1),
 ('6 days','playlist','all','ListB',1),('6 days','playlist','all','unlisted',NULL)
) e(until,list,range,item,position);

-- Three plays at one time, then more than one page of songs without details.
-- The last play is older than the history that an installation keeps.
INSERT INTO public.spotify_plays(account_id,first_read_at,expires_at,played_at,track_id)
SELECT m.id,m.newest,m.newest+interval '6 days',m.newest-p.ago,p.track FROM music m CROSS JOIN (
 SELECT * FROM (VALUES (interval '0','Song1'),('1 minute','Song2'),('2 minutes','Song3'),
  ('3 minutes','Song1'),('3 minutes','Song3'),('3 minutes','Song2'),('40 days','Song1')) named(ago,track)
 UNION ALL SELECT interval '1 hour'+n*interval '1 minute','Gone' FROM generate_series(1,100) n) p;
INSERT INTO public.spotify_play_sources(account_id,first_read_at,expires_at,played_at,track_id,playlist_id)
SELECT m.id,m.newest,m.newest+interval '6 days',m.newest-s.ago,s.track,s.playlist FROM music m CROSS JOIN (VALUES
 (interval '0','Song1','ListC'),('1 minute','Song2','ListC'),('3 minutes','Song1','ListC'),
 ('2 minutes','Song3','Official'),('3 minutes','Song2','Unknown')) s(ago,track,playlist);
INSERT INTO public.spotify_playlist_owners(account_id,first_read_at,expires_at,playlist_id,owner,details_enc,details_iv)
SELECT m.id,m.newest,m.newest+interval '5 days',o.playlist,o.owner,o.enc,o.iv FROM music m CROSS JOIN (VALUES
 ('ListA','you',NULL,NULL),('ListB','you',NULL,NULL),('Official','spotify',NULL,NULL),
 -- {"name":"Theirs","image":"https://example.test/theirs","ownerName":"Pat","ownerId":"pat+1"}
 ('ListC','other','oCKo0K4NgumyU+QjZ7z90XTBNMzxS3FDUpcGxT58hk1T5G55xB9G7JZuPzsUUCrIS28JE6zvXg5ZsyG4vAUhRKLy4Q8m58WqKpia3XIEVLa+3kuu3eS50WH3qR4t16ORnwY9VppiKUJKets=','IwP1EP2fukv8i24j')
) o(playlist,owner,enc,iv);

-- One playlist is being read again, one is complete and one is refused.
INSERT INTO public.spotify_playlist_reads(account_id,first_read_at,expires_at,playlist_id,snapshot_id,access,item_count,staged_snapshot_id)
SELECT m.id,m.newest,m.newest+interval '5 days',r.playlist,r.snapshot,r.access,r.items,r.staged FROM music m CROSS JOIN (VALUES
 ('ListA','one','ok',7,'two'),('ListB','one','ok',2,NULL),('ListC',NULL,'refused',NULL,NULL),
 ('liked-songs','one','ok',2,NULL)) r(playlist,snapshot,access,items,staged);
INSERT INTO public.spotify_playlist_tracks(account_id,first_read_at,expires_at,playlist_id,staged,position,kind,item_id,added_at,details_enc,details_iv)
SELECT m.id,m.newest,CASE WHEN t.until<interval '0' THEN now() ELSE m.newest END+t.until,
       t.playlist,t.staged,t.position,t.kind,t.item,t.added,t.enc,t.iv FROM music m CROSS JOIN (VALUES
 (interval '6 days','ListA',false,0,'track','Song1',timestamptz '2026-01-02T03:04:05Z',NULL,NULL),
 ('3 days','ListA',false,1,'track','Song2','2026-01-04T03:04:05Z',NULL,NULL),
 -- {"name":"An Episode","show":"A Podcast","image":"https://example.test/show"}
 ('6 days','ListA',false,2,'episode','Episode1','2026-01-03T03:04:05Z','T9rcdg2j0TBAwk3yK3VN63CulJRsozhMKkMeTGXu6EfpOy1Aa0Zx7wzY1dpHWstQ6/oF2jI0O9NHJXEzJIVIJTacgK9SqSldIBBmWgYJUaeVyckqoVeMa+qRjsU=','k4knQFrR1aNL1373'),
 -- {"name":"From my computer","album":"Tapes","artists":["Élodie","Someone"]}
 ('6 days','ListA',false,3,'local',NULL,NULL,'KwX4ZOYTtVqvVJIusarlRACJSJy6gp0qcMP04a9LpFvPxYsUcTmxl4mYUuq9hXtLqoXtQoeMEFPDqRQwsuTUpyQUSYFaqssjX00N4iaD/GyZG1OI/bhFVQpaJQ==','tP4zh8jlhChHPKZ6'),
 ('6 days','ListA',false,4,'track','Song4','2026-01-03T03:04:05Z',NULL,NULL),
 ('-1 minutes','ListA',false,5,'track','Song1',NULL,NULL,NULL),
 ('6 days','ListA',false,6,'track','Song3','2026-01-04T03:04:05Z',NULL,NULL),
 ('6 days','ListA',true,0,'track','Song3',NULL,NULL,NULL),
 ('6 days','ListB',false,0,'track','Song1','2026-01-05T03:04:05Z',NULL,NULL),
 ('6 days','ListB',false,1,'track','Song3','2026-01-01T03:04:05Z',NULL,NULL),
 ('6 days','liked-songs',false,0,'track','Song2','2026-01-06T03:04:05Z',NULL,NULL),
 ('6 days','liked-songs',false,1,'track','Song1','2026-01-05T03:04:05Z',NULL,NULL)
) t(until,playlist,staged,position,kind,item,added,enc,iv);
DROP TABLE music;
