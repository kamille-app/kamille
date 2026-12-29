-- Synthetic linked user. No live token or provider call is needed to test
-- task edits, plan enforcement, comment counts and worker scheduling.
INSERT INTO public."user"(id,name,username,email,email_verified,created_at,updated_at)
VALUES ('auth-linked','Linked user','auth-linked','auth-linked@example.test',true,now(),now());
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
VALUES ('auth-linked','auth-linked','auth-linked','credential',:'hash',now(),now());
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
VALUES ('todoist','Todoist','tasks','oauth',now(),now()) ON CONFLICT (slug) DO NOTHING;
INSERT INTO public.integration_accounts(id,user_id,provider_slug,external_account_id,status,created_at,updated_at)
VALUES ('50000000-0000-4000-8000-000000000001','auth-linked','todoist','synthetic-todoist','connected',now(),now());
INSERT INTO public.integration_sync_state(account_id,cursor,created_at,updated_at)
VALUES ('50000000-0000-4000-8000-000000000001',
        '{"planLimits":{"tasksPerProject":1,"labelsPerTask":1,"activeProjects":2,"sectionsPerProject":1}}',now(),now());
INSERT INTO public.integration_credentials(account_id,kind,access_token_enc,access_token_iv,created_at,updated_at)
VALUES ('50000000-0000-4000-8000-000000000001','oauth','mbPUzFBeYzqC180tQdasHnMmLlD9rGUFdTITJZj0JvakaA==','uAkcQ9HDXzgoLbsn',now(),now());
INSERT INTO public.task_projects(id,user_id,name,created_at,updated_at)
VALUES ('10000000-0000-4000-8000-000000000003','auth-linked','Linked',now(),now());
INSERT INTO public.tasks(id,user_id,project_id,content,created_at,updated_at)
VALUES ('30000000-0000-4000-8000-000000000003','auth-linked','10000000-0000-4000-8000-000000000003','Initial linked task',now(),now());
INSERT INTO public.todoist_links(user_id,kind,local_id,remote_id,local_version,synced_at,created_at)
VALUES ('auth-linked','task','30000000-0000-4000-8000-000000000003','remote-1',1,now(),now());
INSERT INTO public.todoist_comments(user_id,remote_id,remote_task_id,content,posted_at,synced_at)
VALUES ('auth-linked','note-1','remote-1','Example comment',now(),now());
-- Fresh synthetic stats and a complete week log exercise local reads and
-- preference toggles without starting any provider network requests.
INSERT INTO public.todoist_productivity(user_id,stats,fetched_at)
VALUES ('auth-linked',jsonb_build_object('karma',123,'goals',jsonb_build_object('weeklyGoal',15),
 'days','[]'::jsonb,'weeks','[]'::jsonb,'karmaGraph','[]'::jsonb,'karmaUpdates','[]'::jsonb,
 'weekLog',jsonb_build_object('filled',true,'weeks',jsonb_build_array(
   jsonb_build_object('week',date_trunc('week',now() AT TIME ZONE 'UTC')::date,'completed',9,'goal',15)))),now());

-- An offline feed week, without any live GitHub credentials.
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
VALUES ('github','GitHub','productivity','oauth',now(),now()) ON CONFLICT (slug) DO NOTHING;
INSERT INTO public.integration_accounts(id,user_id,provider_slug,external_account_id,status,created_at,updated_at)
VALUES ('50000000-0000-4000-8000-000000000002','auth-linked','github','synthetic-github','connected',now()-interval '21 days',now());
INSERT INTO public.github_activity(user_id,kind,external_id,repo_id,day,occurred_at,count,created_at,updated_at)
VALUES ('auth-linked','commit','synthetic-week','private-repo-id',current_date-10,now()-interval '10 days',9,now(),now());

-- Exercise local calendar boundaries through a second signed-in identity.
INSERT INTO public.account_feature_flags(user_id,flag,enabled_at) VALUES ('auth-linked','google_calendar',now());
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
VALUES('google-calendar','Calendar','productivity','oauth',now(),now()) ON CONFLICT (slug) DO NOTHING;
INSERT INTO public.integration_accounts(id,user_id,provider_slug,status,created_at,updated_at)
VALUES ('50000000-0000-4000-8000-000000000009','auth-linked','google-calendar','connected',now(),now());
INSERT INTO public.calendar_sources(id,account_id,user_id,google_calendar_id,name,selected,access_role,created_at,updated_at)
VALUES ('60000000-0000-4000-8000-000000000009','50000000-0000-4000-8000-000000000009','auth-linked','unexposed-source','Example',true,'owner',now(),now());
INSERT INTO public.calendar_events(source_id,user_id,google_event_id,title,all_day,start_date,end_date,busy,status,created_at,updated_at)
VALUES ('60000000-0000-4000-8000-000000000009','auth-linked','unexposed-event','Example',true,'2026-03-08','2026-03-10',true,'confirmed',now(),now());
INSERT INTO public.calendar_events(source_id,user_id,google_event_id,title,all_day,starts_at,ends_at,busy,status,created_at,updated_at)
SELECT '60000000-0000-4000-8000-000000000009','auth-linked','unexposed-'||i,'Timed',false,t,t,true,'confirmed',now(),now()
FROM (VALUES (1,timestamptz '2026-03-08 05:00:00+00'), (2,timestamptz '2026-03-09 04:00:00+00')) AS points(i,t);
