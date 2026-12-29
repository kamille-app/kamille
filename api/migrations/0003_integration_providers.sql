-- A connection needs a provider row before the first account can link.
-- Credentials and per-user eligibility are evaluated at request time.
INSERT INTO public.integration_providers
    (slug, display_name, category, auth_type, created_at, updated_at)
VALUES
    ('github', 'GitHub', 'tasks', 'oauth', now(), now()),
    ('google-calendar', 'Google Calendar', 'tasks', 'oauth', now(), now()),
    ('hardcover', 'Hardcover', 'reading', 'oauth', now(), now()),
    ('hevy', 'Hevy', 'fitness', 'api_key', now(), now()),
    ('spotify', 'Spotify', 'media', 'oauth', now(), now()),
    ('strava', 'Strava', 'fitness', 'oauth', now(), now()),
    ('todoist', 'Todoist', 'tasks', 'oauth', now(), now()),
    ('whoop', 'Whoop', 'health', 'oauth', now(), now())
ON CONFLICT (slug) DO NOTHING;
