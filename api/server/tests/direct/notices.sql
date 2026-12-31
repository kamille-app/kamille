-- A missing post occupies the first slot but must not prevent advancing the
-- cursor. A reconnected provider loses its warning. Never clear another bell.
INSERT INTO public.notifications(user_id,kind,data,created_at) VALUES
 ('auth-parity','likes','{"updateKey":"watch-log:11111111-1111-4111-8111-111111111111"}','2026-02-05'),
 ('auth-parity','syncFailures','{"provider":"google-calendar"}','2026-02-04'),
 ('auth-parity','reconnectNeeded','{"provider":"spotify"}','2026-02-03'),
 ('auth-parity','moderation','{"outcome":"post_hidden"}','2026-02-02'),
 ('auth-provider','syncFailures','{"provider":"hevy"}','2026-02-06');
