-- Synthetic cache for public_api.rs only. Ciphertext is AES-256-GCM with
-- the disposable server key [1;32]. The playlist track references album
-- and artist rows, and should be absent wherever a staged row would leak.
INSERT INTO integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
VALUES ('spotify','Spotify','media','oauth',now(),now()) ON CONFLICT(slug) DO NOTHING;
DO $fixture$
DECLARE
  aid uuid;
  start_at timestamptz:=now()-interval '1 day';
  expiry timestamptz:=now()+interval '6 days';
BEGIN
  INSERT INTO integration_accounts(user_id,provider_slug,status,scopes,created_at,updated_at)
  VALUES('auth-parity','spotify','connected',ARRAY['user-library-read'],now(),now()) RETURNING id INTO aid;
  INSERT INTO spotify_items(account_id,first_read_at,expires_at,kind,item_id,details_enc,details_iv) VALUES
    (aid,start_at,expiry,'track','Song1','uV6MPqYWq2KXE8U5lUzzr/jahlFaWGWJglpDzPIapCwF/fHfxwosNQDLppiBjMbV1PxWL4g4Uid8SdpdSd171llwBYM3cw3RcakRX2m+PCzzfC6yWmEnNr7Qihn0ZjK0L/S+OAOX3g==','UFMjP6BMpcXINZf0'),
    (aid,start_at,expiry,'artist','Artist1','R2gfJxaSQQbrGPBvXnYw2QkTxdFC3hY+YwX3RcH+z0017Q==','xmoWv+QaCG68hSl4'),
    (aid,start_at,expiry,'album','Album1','3tz3uLLTMkFre+k0HsHRKYTetYYWEN24/F04sUuXKrj+STI1bBP08R6mZbzwwyynj7IdmjdnnS8Xv+RbtWsgRTOatAWi','IKyQ2G/PG5sxCpVw'),
    (aid,start_at,expiry,'playlist','List1','5CDHJmnc22TyHRi361RxDYmFmSnZH+O07Uy6t6roHeuKcJj1Zoszzlk=','tiqCw4A4s9iiXkg8'),
    (aid,start_at,expiry,'playlist','List2','yk02zxLY16xwq1dPxlqCuorrOAkoo5GYen+BZUIKeNaEBYsMvGSpzSs3','2rVjnLKe9pCxAlsF');
  INSERT INTO spotify_list_entries(account_id,first_read_at,expires_at,list,range,item_id,position) VALUES
    (aid,start_at,expiry,'track','short_term','Song1',4),
    (aid,start_at,expiry,'artist','short_term','Artist1',7),
    (aid,start_at,expiry,'playlist','all','List1',0),
    (aid,start_at,expiry,'playlist','all','List2',1),
    (aid,start_at,expiry,'playlist','all','unlisted',NULL);
  INSERT INTO spotify_plays(account_id,first_read_at,expires_at,played_at,track_id) VALUES
    (aid,start_at,expiry,start_at,'Song1');
  INSERT INTO spotify_playlist_reads(account_id,first_read_at,expires_at,playlist_id,snapshot_id,item_count) VALUES
    (aid,start_at,expiry,'List1','snapshot',2),
    (aid,start_at,expiry,'List2','snapshot',1);
  INSERT INTO spotify_playlist_tracks(account_id,first_read_at,expires_at,playlist_id,staged,position,kind,item_id) VALUES
    (aid,start_at,expiry,'List1',false,0,'track','Song1'),
    (aid,start_at,expiry,'List1',false,1,'track','Missing'),
    (aid,start_at,expiry,'List1',true,0,'track','Song1'),
    (aid,start_at,expiry,'List2',false,0,'track','Song1'),
    (aid,start_at,now()-interval '1 minute','liked-songs',false,0,'track','Song1');
  UPDATE spotify_playlist_tracks SET added_at='2026-01-02T03:04:05Z' WHERE account_id=aid AND item_id='Missing';
  INSERT INTO spotify_play_sources(account_id,first_read_at,expires_at,played_at,track_id,playlist_id)
    VALUES (aid,start_at,expiry,start_at,'Song1','Other');
  INSERT INTO spotify_playlist_owners(account_id,first_read_at,expires_at,playlist_id,owner,details_enc,details_iv) VALUES
    (aid,start_at,expiry,'List1','you',NULL,NULL),
    (aid,start_at,expiry,'List2','you',NULL,NULL),
    (aid,start_at,expiry,'Other','other','jlCBRMtuhmwsE5rv9z6hMxdwVCkUzaJvz0rQFOJ7bEJnidHJhw+zQR3rs8TLqi0Sfaqqiq/f+/2LPEDozahUroRBEk3NS/wlvf+2bB30a81fzGjNMUfaxT+t','tXLi5gSgl15OtZGk');
END;
$fixture$;

-- Classification is private to the function. Never expose the raw provider message.
BEGIN;
DO $problems$
DECLARE aid uuid; answer jsonb;
BEGIN
 SELECT id INTO STRICT aid FROM public.integration_accounts WHERE user_id='auth-parity' AND provider_slug='spotify';
 ASSERT public.kamille_api_music_cache('no-such-user',NULL,'connection',NULL,NULL,0,0) IS NULL;
 INSERT INTO public.integration_sync_state(account_id,cursor,last_status,last_error,created_at,updated_at)
 VALUES(aid,'{"retryAt":4102444800000}','error','HTTP 429: private-diagnostic',now(),now());
 SELECT public.kamille_api_music_cache('auth-parity',NULL,'connection',NULL,NULL,0,0) INTO answer;
 ASSERT answer->>'problem'='rate_limited' AND answer->>'canSyncAt'='2100-01-01T00:00:00.000Z';
 ASSERT answer::text NOT LIKE '%private-diagnostic%' AND answer::text NOT LIKE '%'||aid::text||'%';
 UPDATE public.integration_sync_state SET last_error='HTTP 4290',cursor='{"retryAt":"invalid"}' WHERE account_id=aid;
 SELECT public.kamille_api_music_cache('auth-parity',NULL,'connection',NULL,NULL,0,0) INTO answer;
 ASSERT answer->>'problem'='sync_failed' AND answer->>'canSyncAt' IS NULL;
 UPDATE public.integration_accounts SET status='error',
 last_error='Spotify denied access. Ask the app owner to add your Spotify email in Dashboard → User Management.' WHERE id=aid;
 SELECT public.kamille_api_music_cache('auth-parity',NULL,'connection',NULL,NULL,0,0) INTO answer;
 ASSERT answer->>'status'='needs_reconnect' AND answer->>'problem'='access_denied';
 ASSERT answer->>'canReadLikedSongs'='false' AND answer->>'isSyncing'='false';
END $problems$;
ROLLBACK;

BEGIN;
DO $consent$
DECLARE aid uuid; playlists uuid:=gen_random_uuid(); liked uuid:=gen_random_uuid();
BEGIN
 SELECT id INTO STRICT aid FROM public.integration_accounts WHERE user_id='auth-parity' AND provider_slug='spotify';
 PERFORM public.kamille_api_write_integration_switch('auth-parity',gen_random_uuid(),'playlist',true);
 PERFORM public.kamille_api_write_integration_switch('auth-parity',gen_random_uuid(),'liked',true);
 INSERT INTO public.spotify_playlist_updates(id,account_id,first_read_at,expires_at,playlist_id,day)
 VALUES (playlists,aid,now(),now()+interval '1 day','List1',current_date),
        (liked,aid,now(),now()+interval '1 day','liked-songs',current_date);
 INSERT INTO public.feed_update_likes(update_key,owner_id,user_id,created_at)
  SELECT 'spotify-playlist:'||id,'auth-parity','auth-provider',now() FROM public.spotify_playlist_updates WHERE account_id=aid;
 INSERT INTO public.feed_update_comments(update_key,owner_id,user_id,body,created_at,updated_at)
  SELECT 'spotify-playlist:'||id,'auth-parity','auth-provider','test',now(),now() FROM public.spotify_playlist_updates WHERE account_id=aid;
 PERFORM public.kamille_api_write_integration_switch('auth-parity',gen_random_uuid(),'playlist',false);
 ASSERT NOT EXISTS(SELECT FROM public.feed_update_comments WHERE update_key='spotify-playlist:'||playlists);
 ASSERT NOT EXISTS(SELECT FROM public.feed_update_likes WHERE update_key='spotify-playlist:'||playlists);
 ASSERT EXISTS(SELECT FROM public.feed_update_comments WHERE update_key='spotify-playlist:'||liked);
 ASSERT EXISTS(SELECT FROM public.feed_update_likes WHERE update_key='spotify-playlist:'||liked);
 PERFORM public.kamille_api_write_integration_switch('auth-parity',gen_random_uuid(),'liked',false);
 ASSERT NOT EXISTS(SELECT FROM public.spotify_playlist_updates WHERE account_id=aid);
 ASSERT NOT EXISTS(SELECT FROM public.feed_update_comments WHERE update_key='spotify-playlist:'||liked);
 ASSERT NOT EXISTS(SELECT FROM public.feed_update_likes WHERE update_key='spotify-playlist:'||liked);
END $consent$;
ROLLBACK;
