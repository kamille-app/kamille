BEGIN;
SET LOCAL ROLE km_test_worker;
DO $screen$
DECLARE
 now_utc timestamp:=timezone('utc',clock_timestamp())-interval '2 seconds';
 movie uuid;
 lease timestamp;
 original jsonb:='{"title":"New","parts":[{"id":871147,"name":"Example","role":"actor","part":"One","idx":0}]}';
 links jsonb:='[{"kind":"movie","title":"Earlier","tmdb":871146,"role":"actor","part":"Two","idx":0}]';
BEGIN
 PERFORM public.kamille_worker_screen_hits('[{"kind":"movie","title":"Old","tmdb":871145}]',now_utc);
 movie:=public.kamille_worker_screen_detail('movie',871145,original,now_utc+interval '1 second');
 ASSERT movie IS NOT NULL;
 ASSERT public.kamille_worker_screen_detail('movie',871145,'{"title":"Stale","parts":[]}',now_utc)=movie;
 ASSERT public.kamille_worker_person(movie,871146,NULL,NULL) IS NULL;
 lease:=public.kamille_worker_person(movie,871147,NULL,NULL);
 ASSERT lease IS NOT NULL;
 ASSERT public.kamille_worker_person(movie,871147,NULL,NULL) IS NULL;
 ASSERT public.kamille_worker_person(movie,871147,lease,links) IS NOT NULL;
 ASSERT public.kamille_worker_person(movie,871147,NULL,NULL) IS NULL;
 ASSERT public.kamille_worker_screen_detail('tv',871145,'{"title":"Show","seasons":[{"season_number":1,"name":"First"}]}',now_utc) IS NOT NULL;
END;
$screen$;
RESET ROLE;
DO $verify$
BEGIN
 ASSERT EXISTS(SELECT FROM public.screen_titles WHERE kind='movie' AND tmdb_id=871145 AND title='New');
 ASSERT EXISTS(SELECT FROM public.screen_titles t JOIN public.screen_seasons s ON s.title_id=t.id
  WHERE t.tmdb_id=871145 AND t.kind='tv' AND s.season_number=1 AND s.name='First');
 ASSERT EXISTS(SELECT FROM public.screen_titles t JOIN public.screen_movie_credits c ON t.id=c.title_id
  WHERE c.person_id=871147 AND c.source='person' AND c."character"='Two' AND t.tmdb_id=871146);
END;
$verify$;
ROLLBACK;
