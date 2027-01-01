-- Each kind of work from maintenance.sql that the workers have not finished. They find
-- it in the database by themselves, so no queue says when it is done.
SELECT name FROM (VALUES
 ('the monthly mail', EXISTS(SELECT FROM public.kamille_api_mail_jobs WHERE user_id='digest-probe' AND outcome IS NULL)),
 ('the friend request', EXISTS(SELECT FROM public.kamille_api_social_effects WHERE actor_id='social-probe')),
 ('expired operations', EXISTS(SELECT FROM public.kamille_api_operations WHERE created_at<now())),
 ('effects', EXISTS(SELECT FROM public.kamille_api_effects)),
 ('exercise links and the Hevy export', EXISTS(SELECT FROM public.kamille_api_fitness_effects WHERE status<>'done')),
 ('media jobs', EXISTS(SELECT FROM public.kamille_api_media_jobs WHERE action IN ('hardcover-push','refresh-images','refresh-shows'))),
 ('sync requests', EXISTS(SELECT FROM public.kamille_api_sync_jobs))
) work(name,waits) WHERE waits;
