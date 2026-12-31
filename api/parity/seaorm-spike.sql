-- Made-up listening data with realistic row counts for scripts/seaorm-spike.sh:
-- 500 connected accounts, 600,000 plays and a million playlist songs. The
-- account "big" has 6,000 plays in 30 days and 200 playlists with 15,000 songs.
SET timezone TO 'UTC';
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('spotify','Spotify','music','oauth',now(),now()) ON CONFLICT DO NOTHING;
CREATE TEMP TABLE who AS SELECT CASE WHEN n=1 THEN 'big' ELSE 'user-'||n END AS id,
  CASE WHEN n=1 THEN 6000 ELSE 1200 END AS plays,CASE WHEN n=1 THEN 200 ELSE 40 END AS lists,
  CASE WHEN n=1 THEN 75 ELSE 50 END AS songs FROM generate_series(1,500) n;
INSERT INTO public."user"(id,name,email,created_at,updated_at)
 SELECT id,'Listener',id||'@example.invalid',now(),now() FROM who;
INSERT INTO public.integration_accounts(user_id,provider_slug,status,scopes,created_at,updated_at)
 SELECT id,'spotify','connected',ARRAY['user-library-read'],now(),now() FROM who;
CREATE TEMP TABLE acc AS SELECT a.id,w.plays,w.lists,w.songs FROM public.integration_accounts a JOIN who w ON w.id=a.user_id;
INSERT INTO public.spotify_plays(account_id,first_read_at,expires_at,played_at,track_id)
 SELECT id,now(),now()+interval '60 days',date_trunc('milliseconds',now()-n*(interval '30 days'/plays)),'T'||(n*7919%3000)
 FROM acc,generate_series(1,plays) n;
-- Two songs at one moment, on both sides of a page.
INSERT INTO public.spotify_plays(account_id,first_read_at,expires_at,played_at,track_id)
 SELECT p.account_id,now(),p.expires_at,p.played_at,'T0twin' FROM public.spotify_plays p
  JOIN public.integration_accounts a ON a.id=p.account_id WHERE a.user_id='big' ORDER BY p.played_at DESC LIMIT 300;
INSERT INTO public.spotify_list_entries(account_id,first_read_at,expires_at,list,range,item_id,position)
 SELECT id,now(),now()+interval '60 days','playlist','all','L'||n,n FROM acc,generate_series(1,lists) n;
INSERT INTO public.spotify_playlist_reads(account_id,first_read_at,expires_at,playlist_id,snapshot_id,access,item_count)
 SELECT id,now(),now()+interval '60 days','L'||n,CASE WHEN n%9=0 THEN NULL ELSE 's' END,
  CASE WHEN n%13=0 THEN 'refused' ELSE 'ok' END,songs FROM acc,generate_series(1,lists) n WHERE n%10<>0;
INSERT INTO public.spotify_playlist_owners(account_id,first_read_at,expires_at,playlist_id,owner)
 SELECT id,now(),now()+interval '60 days','L'||n,CASE WHEN n%5=0 THEN 'other' ELSE 'you' END FROM acc,generate_series(1,lists) n;
INSERT INTO public.spotify_playlist_tracks(account_id,first_read_at,expires_at,playlist_id,staged,position,kind,item_id,added_at)
 SELECT id,now(),now()+interval '60 days','L'||n,false,s,'track','T'||((n*31+s*17)%3000),
  CASE WHEN s%11=0 THEN NULL ELSE now()-s*interval '1 hour' END FROM acc,generate_series(1,lists) n,generate_series(1,songs) s;
INSERT INTO public.storage_files(user_id,bucket,region,key,folder,filename,content_type,size_bytes,source,s3_uri,http_url,created_at,updated_at)
 VALUES('big','b','r','k','f','n','image/png',3,'user_upload','s','h',now(),now());
CREATE TABLE public.spike_types(id uuid PRIMARY KEY,at timestamptz NOT NULL,local timestamp NOT NULL,day date NOT NULL,
 doc jsonb NOT NULL,tags text[] NOT NULL,kind text NOT NULL,amount numeric(10,2) NOT NULL,total bigint);
INSERT INTO public.spike_types VALUES
 ('00000000-0000-4000-8000-000000000001','2026-01-02 03:04:05.678901+00','2026-01-02 03:04:05.678','2026-01-02',
  '{"n":0.1,"big":12345678901234567}','{a,b}','connected',12345678.90,NULL);
CREATE FUNCTION public.spike_busy() RETURNS integer LANGUAGE plpgsql AS $$BEGIN RAISE EXCEPTION 'busy' USING ERRCODE='K0007'; END$$;
GRANT SELECT ON public.spike_types TO kamille_api_reader;
GRANT EXECUTE ON FUNCTION public.spike_busy() TO kamille_api_reader;
ANALYZE;
