/** Print SQL for the schema owner. Never connect or provision a login here. */
// Only the definer functions are callable by the writer. The invoker
// helpers must be installed too, but retain owner-only EXECUTE.
const writers = {
  "public.kamille_api_operation(uuid, jsonb)": "boolean",
  "public.kamille_api_operation_result(uuid)": "jsonb",
  "public.kamille_api_view_file(text, uuid, text)": "jsonb",
  "public.kamille_api_direct_settings(text, uuid, text, jsonb)": "jsonb",
  "public.kamille_api_local_task(text, uuid, text, uuid, jsonb)": "jsonb",
  "public.kamille_api_edit_web_entry(text, uuid, uuid, jsonb)": "jsonb",
  "public.kamille_api_enqueue(text, uuid, text)": "jsonb",
  "public.kamille_api_read_check_in(text, uuid, uuid)": "jsonb",
  "public.kamille_api_week_counters(text, date, text)": "jsonb",
  "public.kamille_api_local_target(text, uuid, date, integer)": "jsonb",
  "public.kamille_api_task_structure(text, uuid, text, uuid, jsonb)": "jsonb",
  "public.kamille_api_todoist_credential(text, uuid)": "jsonb",
  "public.kamille_api_todoist_refresh(text, uuid, uuid, jsonb)": "boolean",
  "public.kamille_api_todoist_stats(text, uuid, uuid, jsonb)": "jsonb",
  "public.kamille_api_direct_plan(text, uuid, date, jsonb, integer, jsonb)":
    "jsonb",
  "public.kamille_api_direct_program(text, uuid, date, uuid, text, text, text, jsonb)":
    "uuid",
  "public.kamille_api_pending_check_in(text, uuid, uuid, date, integer, integer, integer, integer, numeric, jsonb)":
    "jsonb",
  "public.kamille_api_direct_upload(text, uuid, uuid, text, jsonb)": "jsonb",
  "public.kamille_api_nutrition_image(text, uuid, text, uuid, uuid, integer, timestamptz)":
    "jsonb",
  "public.kamille_api_picture_choice(text, uuid, text, uuid, text, boolean, text)":
    "uuid",
  "public.kamille_api_avatars(text, text[], boolean)": "jsonb",
  "public.kamille_api_social(text, uuid, text, jsonb)": "jsonb",
  "public.kamille_api_provider_food(text, uuid, jsonb)": "uuid",
  "public.kamille_api_issue_muse(text, uuid, text, text, text)": "jsonb",
  "public.kamille_api_social_activities(text, text, timestamp, timestamp, uuid, integer)":
    "jsonb",
  "public.kamille_api_manual_replay(text, uuid)": "jsonb",
  "public.kamille_api_direct_consent(text, text, text, text, jsonb)": "jsonb",
  "public.kamille_api_copy_recipe(text, uuid, uuid, jsonb)": "jsonb",
  "public.kamille_api_direct_weather(text, uuid, text, jsonb)": "jsonb",
  "public.kamille_api_feed_rows(text, date, date, text)": "jsonb",
  "public.kamille_api_feed_related(text, text, text[])": "jsonb",
  "public.kamille_api_social_report(text, uuid, jsonb)": "jsonb",
  "public.kamille_api_queue_sync(text, uuid, text, boolean)": "jsonb",
  "public.kamille_api_fitness_effect(text, uuid, uuid, text)": "jsonb",
  "public.kamille_api_social_provider(text, uuid, jsonb)": "jsonb",
  "public.kamille_api_fitness_details(text, uuid, text)": "jsonb",
  "public.kamille_api_provider_job(text, uuid, text, text, jsonb)": "jsonb",
  "public.kamille_api_media_job(text, uuid, text, jsonb)": "boolean",
  "public.kamille_api_media_result(text, uuid)": "jsonb",
  "public.kamille_api_fitness_progress(text, uuid, uuid, date, text, jsonb, uuid[])":
    "jsonb",
  "public.kamille_api_media_upload(text, uuid, uuid, text, jsonb)": "jsonb",
  "public.kamille_api_fitness_change(text, uuid, text, uuid, jsonb)": "jsonb",
  "public.kamille_api_calendar_page(text, date, date, text)": "jsonb",
  "public.kamille_api_fitness_copy(text, uuid, text, uuid, uuid)": "jsonb",
  "public.kamille_api_media_edit(text, uuid, uuid, text, jsonb, date)": "jsonb",
  "public.kamille_api_mail_job(text, uuid, text, boolean)": "jsonb",
  "public.kamille_api_strava_report(text)": "jsonb",
  "public.kamille_api_media_watch(text, uuid, uuid, text, jsonb)": "jsonb",
  "public.kamille_api_music_cache(text, text, text, text[], text, bigint, integer)":
    "jsonb",
  "public.kamille_api_picture_change(text, uuid, uuid, text, jsonb)": "jsonb",
  "public.kamille_api_task_job(text, uuid, text, uuid, jsonb)": "jsonb",
  "public.kamille_api_notice_page(text, uuid, integer, text)": "jsonb",
  "public.kamille_api_notice_subjects(text, uuid[])": "jsonb",
  "public.kamille_api_resolved_servings(text, uuid, date, integer, jsonb, text[])":
    "jsonb",
  "public.kamille_api_keep_streak(text, uuid)": "jsonb",
  "public.kamille_api_travel(text, uuid, text, jsonb)": "jsonb",
  "public.kamille_api_ensure_inbox(text, uuid)": "uuid",
  "public.kamille_api_mark_notifications_read(text, uuid, boolean, boolean, uuid[])":
    "integer",
  "public.kamille_api_clear_weather(text, uuid, uuid, text)": "jsonb",
  "public.kamille_api_set_water_deleted(text, uuid, uuid, boolean, uuid, text)":
    "jsonb",
  "public.kamille_api_log_water(text, uuid, uuid, date, integer, integer, integer, text, uuid, text)":
    "jsonb",
  "public.kamille_api_write_task_label(text, uuid, text, uuid, text, text, integer, boolean, double precision, uuid, text)":
    "jsonb",
  "public.kamille_api_write_task_filter(text, uuid, text, uuid, text, text, text, integer, boolean, double precision, uuid, text)":
    "jsonb",
  "public.kamille_api_write_custom_food(text, uuid, text, uuid, text, text, text, text, double precision, integer, integer, integer, integer, integer, integer, boolean, uuid, text)":
    "jsonb",
  "public.kamille_api_write_exercise(text, uuid, text, uuid, text, text, boolean, text, text[], text[], boolean, text, uuid, text)":
    "jsonb",
  "public.kamille_api_write_like(text, uuid, uuid, uuid, boolean)": "jsonb",
  "public.kamille_api_write_fitness_preferences(text, uuid, text, text, text, integer, uuid, text)":
    "jsonb",
  "public.kamille_api_write_notification_preferences(text, uuid, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_write_task_project(text, uuid, text, uuid, text, text, text, text, boolean, boolean, boolean, double precision, uuid, text)":
    "jsonb",
  "public.kamille_api_write_body_check(text, uuid, text, uuid, date, boolean, text, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_write_fluid_goal(text, uuid, integer, uuid, text)":
    "jsonb",
  "public.kamille_api_write_entry(text, uuid, text, uuid, uuid, text)": "jsonb",
  "public.kamille_api_write_task_section(text, uuid, text, uuid, uuid, text, text, boolean, double precision, uuid, text)":
    "jsonb",
  "public.kamille_api_write_task_view_options(text, uuid, text, text, text, text, boolean, integer, text, uuid, text)":
    "jsonb",
  "public.kamille_api_write_nutrition_day(text, uuid, date, text, boolean, text, uuid, text)":
    "jsonb",
  "public.kamille_api_write_task_create(text, uuid, uuid, uuid, text, text, integer, text, uuid, text)":
    "jsonb",
  "public.kamille_api_write_sharing(text, uuid, text, text, boolean, uuid, text)":
    "jsonb",
  "public.kamille_api_write_quick_add(text, uuid, uuid, date, integer, integer, text, integer, integer, integer, integer, integer, uuid, text)":
    "jsonb",
  "public.kamille_api_write_task_update(text, uuid, uuid, text, text, integer, double precision, uuid, text)":
    "jsonb",
  "public.kamille_api_write_top_picks(text, uuid, text, uuid[], uuid, text)":
    "jsonb",
  "public.kamille_api_write_reading_progress(text, uuid, uuid, integer, integer, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_write_watch_log(text, uuid, text, uuid, jsonb, integer, uuid, text)":
    "jsonb",
  "public.kamille_api_save_weather_place(text, uuid, date, text, integer, integer, uuid, text)":
    "jsonb",
  "public.kamille_api_write_season_rating(text, uuid, uuid, integer, integer, integer, uuid, text)":
    "jsonb",
  "public.kamille_api_write_entry_copies(text, uuid, date, integer, integer, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_write_routine(text, uuid, text, uuid, uuid, uuid, text)":
    "jsonb",
  "public.kamille_api_delete_watch_entry(text, uuid, uuid, integer, uuid, text)":
    "jsonb",
  "public.kamille_api_patch_nutrition_entry(text, uuid, uuid, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_delete_workout(text, uuid, text, uuid, uuid, text)":
    "jsonb",
  "public.kamille_api_change_friendship(text, uuid, text, text, uuid, text)":
    "jsonb",
  "public.kamille_api_write_block(text, uuid, text, boolean, uuid, text)":
    "jsonb",
  "public.kamille_api_write_person_report(text, uuid, text, uuid, text, text, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_write_comment(text, uuid, text, uuid, uuid, text, text, uuid, text)":
    "jsonb",
  "public.kamille_api_delete_task(text, uuid, uuid, uuid, text)": "jsonb",
  "public.kamille_api_delete_recipe(text, uuid, uuid, uuid, text)": "jsonb",
  "public.kamille_api_log_watch(text, uuid, uuid, uuid, jsonb)": "jsonb",
  "public.kamille_api_add_watch_entry(text, uuid, uuid, text)": "jsonb",
  "public.kamille_api_mark_episodes(text, uuid, uuid, jsonb)": "jsonb",
  "public.kamille_api_mobile_watching(text, uuid, text, uuid, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_profile_photo(text, uuid, uuid, jsonb)": "jsonb",
  "public.kamille_api_reserve_meal(text, uuid, uuid, uuid[], jsonb)": "jsonb",
  "public.kamille_api_upload(text, uuid, uuid, text, jsonb)": "jsonb",
  "public.kamille_api_task_comments(text, uuid, text, uuid, uuid, jsonb)":
    "jsonb",
  "public.kamille_api_workout_integration(text, uuid, uuid, text)": "jsonb",
  "public.kamille_api_select_calendars(text, uuid, text[])": "jsonb",
  "public.kamille_api_provider_connection(text, uuid, text)": "jsonb",
  "public.kamille_api_manual_sync(text, uuid, text, text)": "jsonb",
  "public.kamille_api_consent(text, uuid, jsonb)": "jsonb",
  "public.kamille_api_muse_capacity(text, uuid)": "integer",
  "public.kamille_api_nutrition_photo(text, uuid, uuid, text, jsonb)": "jsonb",
  "public.kamille_api_mobile_photo(text, uuid, text, uuid, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_mobile_plan(text, uuid, text, uuid, date, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_patch_watch_entry(text, uuid, uuid, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_write_reading_session(text, uuid, text, uuid, integer, uuid, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_write_task_state(text, uuid, uuid, boolean, integer, uuid, text)":
    "jsonb",
  "public.kamille_api_undo_completion(text, uuid, uuid)": "jsonb",
  "public.kamille_api_remove_entries(text, uuid, uuid[])": "jsonb",
  "public.kamille_api_food_picture(text, uuid, text, text, jsonb)": "jsonb",
  "public.kamille_api_recipe_photo(text, uuid, uuid, text, jsonb)": "jsonb",
  "public.kamille_api_file_visibility(text, uuid, uuid, boolean, jsonb)":
    "jsonb",
  "public.kamille_api_add_book(text, uuid, uuid, integer, text, date, date)":
    "jsonb",
  "public.kamille_api_write_book_entry(text, uuid, text, uuid, integer, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_delete_task_structure(text, uuid, text, uuid, uuid, text)":
    "jsonb",
  "public.kamille_api_write_settings(text, uuid, text, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_web_removal(text, uuid, text, uuid)": "jsonb",
  "public.kamille_api_write_integration_switch(text, uuid, text, boolean)":
    "jsonb",
  "public.kamille_api_write_weekly_goal(text, uuid, date, jsonb)": "jsonb",
  "public.kamille_api_write_dashboard_counter(text, uuid, text, text)": "jsonb",
  "public.kamille_api_write_nutrition_plan(text, uuid, text, date, jsonb)":
    "jsonb",
  "public.kamille_api_reorder_tasks(text, uuid, uuid[])": "jsonb",
  "public.kamille_api_duplicate_task(text, uuid, uuid, text)": "jsonb",
  "public.kamille_api_bulk_tasks(text, uuid, uuid[], text, jsonb)": "jsonb",
  "public.kamille_api_reschedule_tasks(text, uuid, uuid[], date, date)":
    "jsonb",
  "public.kamille_api_write_mobile_task(text, uuid, text, uuid, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_feed_reaction(text, uuid, text, text, uuid, text)":
    "jsonb",
  "public.kamille_api_oauth_state(text, uuid, text, boolean, text)": "jsonb",
  "public.kamille_api_workout_routine(text, uuid, uuid, uuid)": "jsonb",
  "public.kamille_api_save_routine(text, uuid, text, uuid, jsonb)": "jsonb",
  "public.kamille_api_live_editor(text, uuid, text, uuid, jsonb)": "jsonb",
  "public.kamille_api_letterboxd(text, uuid, text, uuid, jsonb)": "jsonb",
  "public.kamille_api_disconnect_provider(text, uuid, text)": "jsonb",
  "public.kamille_api_disconnect_whoop(text, uuid)": "jsonb",
  "public.kamille_api_disconnect_health(text, uuid)": "jsonb",
  "public.kamille_api_connect_health(text, uuid)": "jsonb",
  "public.kamille_api_health_batch(text, uuid, uuid, jsonb)": "jsonb",
  "public.kamille_api_connector_recipe(text, text, jsonb)": "jsonb",
  "public.kamille_api_connector_food(text, text, jsonb)": "jsonb",
  "public.kamille_api_connector_watch(text, text, jsonb)": "jsonb",
  "public.kamille_api_connector_whoop(text, jsonb)": "jsonb",
  "public.kamille_api_connector_measurements(text, text, jsonb)": "jsonb",
  "public.kamille_api_connector_workouts(text, text, jsonb)": "jsonb",
  "public.kamille_api_connector_private_log(text, text, jsonb)": "jsonb",
  "public.kamille_api_connector_access(text, boolean)": "jsonb",
  "public.kamille_api_app_recipe_files(text, uuid, uuid, text, uuid, uuid, jsonb)":
    "jsonb",
  "public.kamille_api_app_picture(text, uuid, uuid, text, text, uuid, uuid, text, boolean)":
    "jsonb",
  "public.kamille_api_app_entry(text, uuid, uuid, uuid, text, jsonb)": "jsonb",
  "public.kamille_api_app_plan(text, uuid, uuid, text, date, jsonb, integer, jsonb)":
    "jsonb",
  "public.kamille_api_app_workout_action(text, uuid, text, uuid, uuid, timestamp, uuid, text)":
    "jsonb",
  "public.kamille_api_app_edit(text, uuid, uuid, uuid, text, jsonb)": "jsonb",
  "public.kamille_api_app_live(text, uuid, text, uuid, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_app_progress_photo(text, uuid, text, uuid, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_app_check(text, uuid, text, uuid, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_app_post(text, uuid)": "jsonb",
  "public.kamille_api_app_comment(text, uuid, text, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_app_report(text, uuid, uuid, jsonb, uuid, text, integer)":
    "jsonb",
  "public.kamille_api_app_relationship(text, uuid, text, text, uuid, text, integer)":
    "jsonb",
  "public.kamille_api_app_watching(text, uuid, text, uuid, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_app_import(text, uuid, text, text, uuid, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_app_reading(text, uuid, integer, text, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_import_upload(text, uuid, text, uuid, text, jsonb)":
    "jsonb",
  "public.kamille_api_import_page(text, uuid, text, uuid, jsonb)": "jsonb",
  "public.kamille_api_import_command(text, uuid, text, uuid, jsonb)": "jsonb",
  "public.kamille_api_connector(text, text, text, jsonb)": "jsonb",
  "public.kamille_api_phone_lists(text, uuid, uuid, text, text, uuid, jsonb)":
    "jsonb",
  "public.kamille_api_phone_task(text, uuid, uuid, text, text, uuid, jsonb)":
    "jsonb",
  "public.kamille_api_task_actions(text, uuid, text, uuid, jsonb)": "jsonb",
  "public.kamille_api_task_sync_page(text, uuid, jsonb, integer)": "jsonb",
  "public.kamille_api_task_thread(text, uuid, uuid, uuid, text, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_mobile_picture(text, uuid, text, uuid, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_mobile_settings(text, uuid, text, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_device_status(text, text)": "jsonb",
  "public.kamille_api_mobile_sync(text, uuid, text, timestamptz)": "jsonb",
  "public.kamille_api_push_device(text, uuid, text, text, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_own_picture(text, uuid, text, uuid, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_profile_names(text, uuid, jsonb)": "jsonb",
  "public.kamille_api_manual_activity(text, uuid, uuid, jsonb)": "jsonb",
  "public.kamille_api_workout_log(text, uuid, text, uuid, jsonb)": "jsonb",
  "public.kamille_api_app_fitness(text, uuid, text, uuid, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_save_recipe(text, uuid, text, uuid, jsonb)": "jsonb",
  "public.kamille_api_copy_recipe(text, uuid, uuid)": "jsonb",
  "public.kamille_api_mobile_recipe(text, uuid, text, uuid, uuid, timestamp, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_mobile_recipe_photo(text, uuid, uuid, text, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_goodreads(text, uuid, text, uuid, jsonb)": "jsonb",
  "public.kamille_api_set_book_status(text, uuid, integer, uuid, text, date, date, integer, uuid, text)":
    "jsonb",
  "public.kamille_api_correct_read(text, uuid, integer, uuid, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_mobile_book_import(text, uuid, text, uuid, jsonb, uuid, text)":
    "jsonb",
  "public.kamille_api_mobile_music_sharing(text, uuid, text, uuid, text)":
    "jsonb",
  "public.kamille_api_nutrition_batch(text, uuid, text, date, integer, jsonb)":
    "jsonb",
};
const helpers = {
  "public.kamille_api_feed_owner(text, text)": "text",
  "public.kamille_api_reserve_import(text, uuid, text, jsonb)": "jsonb",
  "public.kamille_api_recipe_round(double precision)": "numeric",
  "public.kamille_api_claim_web(text, uuid)": "void",
  "public.kamille_api_copy_task(text, uuid, text, uuid)": "jsonb",
  "public.kamille_api_begin_mobile(text, uuid, uuid, text, integer, uuid)":
    "jsonb",
  "public.kamille_api_finish_mobile(text, uuid, text, integer, uuid)": "jsonb",
};

const signatures = Object.keys(writers);
const grants = signatures.map(
  (signature) => `GRANT EXECUTE ON FUNCTION ${signature} TO kamille_api_writer;`
);
const expected = Object.entries({ ...writers, ...helpers }).map(
  ([signature, result]) =>
    `('${signature}'::regprocedure, '${result}'::regtype)`
);
const targets = signatures.map((signature) => `'${signature}'::regprocedure`);

process.stdout.write(`BEGIN;
SET LOCAL lock_timeout = '5s';
SET LOCAL search_path = pg_catalog, pg_temp;

DO $$
BEGIN
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'kamille_api_writer') THEN
    CREATE ROLE kamille_api_writer NOLOGIN;
  END IF;
END $$;

GRANT USAGE ON SCHEMA public TO kamille_api_writer;
${grants.join("\n")}

-- Check the resulting privileges before committing, including on repeat runs.
DO $$
DECLARE
  writer oid := 'kamille_api_writer'::regrole;
  targets oid[] := ARRAY[
    ${targets.join(",\n    ")}
  ];
  r record;
BEGIN
  IF NOT EXISTS (
    SELECT FROM pg_index i
    WHERE i.indexrelid = to_regclass('public.nutrition_water_logs_request_unique')
      AND i.indrelid = 'public.nutrition_water_logs'::regclass
      AND i.indisunique AND i.indisvalid AND i.indisready AND i.indimmediate
      AND i.indnkeyatts = 2
      AND pg_get_indexdef(i.indexrelid, 1, false) = 'user_id'
      AND pg_get_indexdef(i.indexrelid, 2, false) = 'client_request_id'
      AND pg_get_expr(i.indpred, i.indrelid) = '(client_request_id IS NOT NULL)'
  ) THEN
    RAISE EXCEPTION 'Missing water request uniqueness guarantee';
  END IF;
  -- Required ON CONFLICT targets and domain uniqueness checks.
  IF EXISTS (
    SELECT FROM (VALUES
      ('public.kamille_api_write_claims'::regclass, 'public.kamille_api_write_claims_pkey',
        ARRAY['operation_id'], NULL),
      ('public.api_idempotency_keys'::regclass, 'public.api_idempotency_keys_pk',
        ARRAY['user_id', 'key'], NULL),
      ('public.nutrition_days'::regclass, 'public.nutrition_days_user_date_unique',
        ARRAY['user_id', 'local_date'], NULL),
      ('public.nutrition_log_entries'::regclass, 'public.nutrition_log_entries_pkey', ARRAY['id'], NULL),
      ('public.nutrition_foods'::regclass, 'public.nutrition_foods_pkey', ARRAY['id'], NULL),
      ('public.recipes'::regclass, 'public.recipes_pkey', ARRAY['id'], NULL),
      ('public.exercises'::regclass, 'public.exercises_pkey', ARRAY['id'], NULL),
      ('public.exercises'::regclass, 'public.exercises_owner_source_external_unique',
        ARRAY['user_id', 'source', 'external_id'], '(user_id IS NOT NULL)'),
      ('public.exercises'::regclass, 'public.exercises_custom_name_unique',
        ARRAY['user_id', 'lower(name)'], '((source = ''custom''::text) AND (deleted_at IS NULL))'),
      ('public.follows'::regclass, 'public.follows_follower_id_followed_id_unique',
        ARRAY['follower_id', 'followed_id'], NULL),
      ('public.follow_requests'::regclass, 'public.follow_requests_pkey', ARRAY['id'], NULL),
      ('public.follow_requests'::regclass, 'public.follow_requests_follower_id_followed_id_unique',
        ARRAY['follower_id', 'followed_id'], NULL),
      ('public.user_blocks'::regclass, 'public.user_blocks_pk',
        ARRAY['blocker_id', 'blocked_id'], NULL),
      ('public.user_reports'::regclass, 'public.user_reports_pkey', ARRAY['id'], NULL),
      ('public.user_reports'::regclass, 'public.user_reports_open_unique',
        ARRAY['reporter_id', 'target_kind', 'target_id'], '((status = ''open''::text) AND (hidden_by IS NULL))'),
      ('public.feed_update_comments'::regclass, 'public.feed_update_comments_pkey', ARRAY['id'], NULL),
      ('public.feed_update_likes'::regclass, 'public.feed_update_likes_key_user_unique', ARRAY['update_key','user_id'], NULL),
      ('public.feed_update_comment_likes'::regclass, 'public.feed_update_comment_likes_comment_user_unique', ARRAY['comment_id','user_id'], NULL),
      ('public.activity_comments'::regclass, 'public.activity_comments_pkey', ARRAY['id'], NULL),
      ('public.activity_likes'::regclass, 'public.activity_likes_activity_id_user_id_unique',
        ARRAY['activity_id', 'user_id'], NULL),
      ('public.comment_likes'::regclass, 'public.comment_likes_comment_id_user_id_unique',
        ARRAY['comment_id', 'user_id'], NULL),
      ('public.books'::regclass, 'public.books_pkey', ARRAY['id'], NULL),
      ('public.books'::regclass, 'public.books_hardcover_book_id_unique',
        ARRAY['hardcover_book_id'], NULL),
      ('public.reading_entries'::regclass, 'public.reading_entries_pkey', ARRAY['id'], NULL),
      ('public.reading_entries'::regclass, 'public.reading_entries_user_book_unique',
        ARRAY['user_id', 'book_id'], '(deleted_at IS NULL)'),
      ('public.reading_sessions'::regclass, 'public.reading_sessions_pkey', ARRAY['id'], NULL),
      ('public.reading_sessions'::regclass, 'public.reading_sessions_one_open',
        ARRAY['entry_id'], '((finished_on IS NULL) AND (deleted_at IS NULL))'),
      ('public.watch_season_ratings'::regclass, 'public.watch_season_ratings_pkey', ARRAY['id'], NULL),
      ('public.watch_season_ratings'::regclass, 'public.watch_season_ratings_entry_season_unique',
        ARRAY['entry_id', 'season_number'], '(deleted_at IS NULL)'),
      ('public.fitness_routines'::regclass, 'public.fitness_routines_pkey', ARRAY['id'], NULL),
      ('public.fitness_routine_items'::regclass, 'public.fitness_routine_items_pkey', ARRAY['id'], NULL),
      ('public.fitness_routine_sets'::regclass, 'public.fitness_routine_sets_pkey', ARRAY['id'], NULL),
      ('public.watch_episode_plays'::regclass, 'public.watch_episode_plays_pkey', ARRAY['id'], NULL),
      ('public.watch_episode_plays'::regclass, 'public.watch_episode_plays_entry_episode_unique',
        ARRAY['entry_id', 'episode_id'], '(deleted_at IS NULL)'),
      ('public.screen_episodes'::regclass, 'public.screen_episodes_pkey', ARRAY['id'], NULL),
      ('public.screen_episodes'::regclass, 'public.screen_episodes_title_episode_unique',
        ARRAY['title_id', 'season_number', 'episode_number'], NULL),
      ('public.fitness_live_workouts'::regclass, 'public.fitness_live_workouts_pkey', ARRAY['id'], NULL),
      ('public.fitness_live_workouts'::regclass, 'public.fitness_live_workouts_user_unique', ARRAY['user_id'], NULL),
      ('public.activities'::regclass, 'public.activities_pkey', ARRAY['id'], NULL),
      ('public.hevy_workout_exports'::regclass, 'public.hevy_workout_exports_pkey', ARRAY['activity_id'], NULL),
      ('public.watch_logs'::regclass, 'public.watch_logs_pkey', ARRAY['id'], NULL),
      ('public.weather_locations'::regclass, 'public.weather_locations_pkey', ARRAY['id'], NULL),
      ('public.weather_locations'::regclass, 'public.weather_locations_user_day_unique',
        ARRAY['user_id', 'effective_from'], NULL),
      ('public.screen_titles'::regclass, 'public.screen_titles_pkey', ARRAY['id'], NULL),
      ('public.watch_entries'::regclass, 'public.watch_entries_pkey', ARRAY['id'], NULL),
      ('public.watch_entries'::regclass, 'public.watch_entries_user_title_unique',
        ARRAY['user_id', 'title_id'], '(deleted_at IS NULL)'),
      ('public.watch_entries'::regclass, 'public.watch_entries_favourite_unique',
        ARRAY['user_id', 'kind', 'favourite_position'], '((deleted_at IS NULL) AND (favourite_position IS NOT NULL))'),
      ('public.nutrition_profiles'::regclass, 'public.nutrition_profiles_user_unique', ARRAY['user_id'], NULL),
      ('public.nutrition_goals'::regclass, 'public.nutrition_goals_one_active', ARRAY['user_id'], '(is_active = true)'),
      ('public.nutrition_programs'::regclass, 'public.nutrition_programs_one_active', ARRAY['user_id'], '(is_active = true)'),
      ('public.reading_imports'::regclass, 'public.reading_imports_pkey', ARRAY['id'], NULL),
      ('public.watching_imports'::regclass, 'public.watching_imports_pkey', ARRAY['id'], NULL),
      ('public.watching_imports'::regclass, 'public.watching_imports_one_active', ARRAY['user_id'],
        '(status = ANY (ARRAY[''matching''::text, ''preview''::text, ''running''::text]))'),
      ('public.watching_import_films'::regclass, 'public.watching_import_films_pkey', ARRAY['id'], NULL),
      ('public.watching_import_films'::regclass, 'public.watching_import_films_import_key', ARRAY['import_id', 'key'], NULL),
      ('public.storage_files'::regclass, 'public.storage_files_pkey', ARRAY['id'], NULL),
      ('public.nutrition_meal_photos'::regclass, 'public.nutrition_meal_photos_pkey', ARRAY['id'], NULL),
      ('public.nutrition_meal_photos'::regclass, 'public.nutrition_meal_photos_file_id_unique', ARRAY['file_id'], NULL),
      ('public.nutrition_meal_photo_entries'::regclass, 'public.nutrition_meal_photo_entries_photo_id_entry_id_pk',
        ARRAY['photo_id', 'entry_id'], NULL),
      ('public.nutrition_meal_photo_uploads'::regclass, 'public.nutrition_meal_photo_uploads_pkey', ARRAY['id'], NULL),
      ('public.storage_erasures'::regclass, 'public.storage_erasures_file_unique', ARRAY['file_id'], NULL),
      ('public.storage_files'::regclass, 'public.storage_files_bucket_key_unique', ARRAY['bucket', 'key'], NULL),
      ('public.nutrition_user_food_pictures'::regclass, 'public.nutrition_user_food_pictures_user_id_food_key_pk', ARRAY['user_id', 'food_key'], NULL),
      ('public.nutrition_food_pictures'::regclass, 'public.nutrition_food_pictures_source_code_unique', ARRAY['source', 'code'], NULL),
      ('public.storage_file_variants'::regclass, 'public.storage_file_variants_file_id_variant_unique', ARRAY['file_id', 'variant'], NULL),
      ('public.storage_file_variants'::regclass, 'public.storage_file_variants_bucket_key_unique', ARRAY['bucket', 'key'], NULL),
      ('public.profile_pictures'::regclass, 'public.profile_pictures_user_id_unique', ARRAY['user_id'], NULL),
      ('public.profile_pictures'::regclass, 'public.profile_pictures_pkey', ARRAY['id'], NULL),
      ('public.oauth_authorization_codes'::regclass, 'public.oauth_authorization_codes_code_hash_unique', ARRAY['code_hash'], NULL),
      ('public.oauth_clients'::regclass, 'public.oauth_clients_pkey', ARRAY['id'], NULL),
      ('public.oauth_grants'::regclass, 'public.oauth_grants_pkey', ARRAY['id'], NULL),
      ('public.muse_connector_tokens'::regclass, 'public.muse_connector_tokens_pkey', ARRAY['id'], NULL),
      ('public.integration_accounts'::regclass, 'public.integration_accounts_pkey', ARRAY['id'], NULL),
      ('public.spotify_feed_settings'::regclass, 'public.spotify_feed_settings_pkey', ARRAY['account_id'], NULL),
      ('public.spotify_liked_songs_feed'::regclass, 'public.spotify_liked_songs_feed_pkey', ARRAY['account_id'], NULL),
      ('public.integration_accounts'::regclass, 'public.integration_accounts_user_id_provider_slug_unique', ARRAY['user_id', 'provider_slug'], NULL),
      ('public.bowel_movements'::regclass, 'public.bowel_movements_user_request_unique', ARRAY['user_id', 'client_request_id'], NULL),
      ('public.user_social_settings'::regclass, 'public.user_social_settings_pkey',
        ARRAY['user_id'], NULL),
      ('public.apple_health_connections'::regclass, 'public.apple_health_connections_user_id_unique', ARRAY['user_id'], NULL),
      ('public.push_devices'::regclass, 'public.push_devices_token_unique', ARRAY['token'], NULL),
      ('public.push_devices'::regclass, 'public.push_devices_session_id_unique', ARRAY['session_id'], NULL),
      ('public.user'::regclass, 'public.user_username_unique', ARRAY['username'], NULL),
      ('public.user_preferences'::regclass, 'public.user_preferences_user_id_unique',
        ARRAY['user_id'], NULL),
      ('public.task_projects'::regclass, 'public.task_projects_pkey', ARRAY['id'], NULL),
      ('public.task_projects'::regclass, 'public.task_projects_one_inbox', ARRAY['user_id'], '((is_inbox = true) AND (deleted_at IS NULL))'),
      ('public.task_sections'::regclass, 'public.task_sections_pkey', ARRAY['id'], NULL),
      ('public.task_view_options'::regclass, 'public.task_view_options_user_view_idx',
        ARRAY['user_id', 'view_key'], NULL),
      ('public.tasks'::regclass, 'public.tasks_pkey', ARRAY['id'], NULL),
      ('public.tasks'::regclass, 'public.tasks_user_client_request_unique',
        ARRAY['user_id', 'client_request_id'], '(client_request_id IS NOT NULL)'),
      ('public.task_completions'::regclass, 'public.task_completions_pkey', ARRAY['id'], NULL),
      ('public.streak_days'::regclass, 'public.streak_days_pk', ARRAY['user_id','day'], NULL),
      ('public.travel_maps'::regclass, 'public.travel_maps_pkey', ARRAY['user_id'], NULL),
      ('public.travel_places'::regclass, 'public.travel_places_pkey', ARRAY['id'], NULL),
      ('public.travel_marks'::regclass, 'public.travel_marks_pkey', ARRAY['user_id', 'code'], NULL),
      ('public.task_changes'::regclass, 'public.task_changes_pkey', ARRAY['user_id'], NULL),
      ('public.task_sync_log'::regclass, 'public.task_sync_log_pk',
        ARRAY['user_id', 'xid', 'kind', 'key'], NULL),
      ('public.fitness_progress_entries'::regclass, 'public.fitness_progress_entries_pkey', ARRAY['id'], NULL)
    ) AS required(tbl, idx, keys, predicate)
    WHERE NOT EXISTS (
      SELECT FROM pg_index i
      WHERE i.indrelid = required.tbl AND i.indexrelid = to_regclass(required.idx)
        AND i.indisunique AND i.indisvalid AND i.indisready AND i.indimmediate
        AND ARRAY(
          SELECT pg_get_indexdef(i.indexrelid, n, false)
          FROM generate_series(1, i.indnkeyatts) AS key_number(n) ORDER BY n
        ) = required.keys
        AND pg_get_expr(i.indpred, i.indrelid) IS NOT DISTINCT FROM required.predicate
    )
  ) THEN
    RAISE EXCEPTION 'Missing required writer uniqueness guarantee';
  END IF;
  IF EXISTS (
    SELECT FROM (VALUES
      ${expected.join(",\n      ")}
    ) AS e(id, result)
    LEFT JOIN pg_proc p ON p.oid = e.id
    WHERE (
      p.prokind = 'f' AND p.prosecdef = (p.oid = ANY(targets))
      AND p.provolatile = 'v' AND NOT p.proisstrict
      AND p.prorettype = e.result AND NOT p.proretset
      AND 'search_path=pg_catalog, pg_temp' = ANY(p.proconfig)
      AND p.proowner <> writer
      AND (p.proname = 'kamille_api_mark_notifications_read' OR p.proowner = (
        SELECT proowner FROM pg_proc WHERE oid = 'public.kamille_api_claim_web(text, uuid)'::regprocedure
      ))
      AND has_function_privilege(p.proowner, p.oid, 'EXECUTE')
      AND NOT EXISTS (
        SELECT FROM aclexplode(coalesce(p.proacl, acldefault('f', p.proowner))) a
        WHERE a.grantee <> p.proowner
          AND (a.grantee <> writer OR a.is_grantable OR p.oid <> ALL(targets))
      )
      AND NOT EXISTS (
        SELECT FROM pg_roles WHERE rolname = 'kamille_api_reader'
          AND has_function_privilege(oid, p.oid, 'EXECUTE')
      )
    ) IS NOT TRUE
  ) THEN
    RAISE EXCEPTION 'Expected restricted writer functions and owner-only helpers';
  END IF;

  -- Only dedicated logins may use this group. Check memberships even when
  -- NOINHERIT would hide access via SET ROLE. PostgreSQL 16 also records
  -- an administration-only grant to a non-superuser role creator.
  FOR r IN
    SELECT oid, rolname, rolsuper, rolcreaterole, rolcreatedb, rolbypassrls, rolreplication, rolcanlogin
    FROM pg_roles WHERE oid = writer OR oid IN (
      SELECT member FROM pg_auth_members WHERE roleid = writer
        AND NOT (member = current_user::regrole AND admin_option
                 AND NOT inherit_option AND NOT set_option)
    )
  LOOP
    IF r.rolsuper OR r.rolcreaterole OR r.rolcreatedb OR r.rolbypassrls OR r.rolreplication
       OR (r.oid = writer AND r.rolcanlogin)
       OR (r.oid <> writer AND (NOT r.rolcanlogin OR r.rolname = 'kamille_api_reader'))
       OR EXISTS (
         SELECT FROM pg_auth_members
         WHERE (member = r.oid AND (roleid <> writer OR admin_option))
            OR (roleid = r.oid AND r.oid <> writer AND (inherit_option OR set_option))
       ) THEN
      RAISE EXCEPTION 'Unsafe writer role or overlapping membership: %', r.rolname;
    END IF;

    IF NOT has_schema_privilege(r.oid, 'public', 'USAGE')
       OR has_schema_privilege(r.oid, 'public', 'USAGE WITH GRANT OPTION')
       OR has_database_privilege(r.oid, current_database(), 'CREATE')
       OR EXISTS (
         SELECT FROM pg_namespace n
         WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema'
           AND (n.nspowner = r.oid OR has_schema_privilege(r.oid, n.oid, 'CREATE')
             OR (n.nspname <> 'public' AND has_schema_privilege(r.oid, n.oid, 'USAGE')))
       ) THEN
      RAISE EXCEPTION 'Unexpected writer schema privileges: %', r.rolname;
    END IF;

    IF EXISTS (
      SELECT FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
      WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema'
        AND CASE WHEN c.relowner = r.oid THEN true
        WHEN c.relkind = 'S' THEN
          has_sequence_privilege(r.oid, c.oid, 'USAGE,SELECT,UPDATE')
        WHEN c.relkind IN ('r','p','v','m','f') THEN
          has_table_privilege(r.oid, c.oid, 'INSERT,UPDATE,DELETE,TRUNCATE,REFERENCES,TRIGGER')
          OR has_any_column_privilege(r.oid, c.oid, 'INSERT,UPDATE,REFERENCES')
          -- Only the original PUBLIC SELECT of these two extension views is ambient.
          -- An application namesake, modified ACL or column grant remains forbidden.
          OR ((has_table_privilege(r.oid, c.oid, 'SELECT') OR has_any_column_privilege(r.oid, c.oid, 'SELECT'))
              AND NOT EXISTS (
                SELECT FROM pg_catalog.pg_depend d
                JOIN pg_catalog.pg_extension x ON x.oid = d.refobjid
                JOIN pg_catalog.pg_init_privs i ON i.classoid = d.classid AND i.objoid = d.objid
                  AND i.objsubid = 0 AND i.privtype = 'e' AND i.initprivs = c.relacl
                WHERE c.relkind = 'v' AND c.relnamespace = 'public'::regnamespace
                  AND c.relname IN ('pg_stat_statements', 'pg_stat_statements_info')
                  AND d.classid = 'pg_catalog.pg_class'::regclass AND d.objid = c.oid
                  AND d.objsubid = 0 AND d.deptype = 'e' AND d.refobjsubid = 0
                  AND d.refclassid = 'pg_catalog.pg_extension'::regclass
                  AND x.extname = 'pg_stat_statements' AND x.extnamespace = c.relnamespace
                  AND x.extowner = c.relowner
                  AND EXISTS (
                    SELECT FROM aclexplode(c.relacl) a WHERE a.grantee <> c.relowner
                    HAVING count(*) = 1 AND bool_and(a.grantee = 0 AND a.grantor = c.relowner
                      AND a.privilege_type = 'SELECT' AND NOT a.is_grantable)
                  )
                  AND NOT EXISTS (
                    SELECT FROM pg_catalog.pg_attribute a
                    WHERE a.attrelid = c.oid AND cardinality(a.attacl) > 0
                  )
              ))
          OR CASE WHEN current_setting('server_version_num')::int >= 170000
                  THEN has_table_privilege(r.oid, c.oid, 'MAINTAIN') ELSE false END
        ELSE false END
    ) THEN
      RAISE EXCEPTION 'Unexpected writer table, column or sequence privileges: %', r.rolname;
    END IF;

    -- Ordinary helpers (e.g. pg_trgm) have PUBLIC execute by default.
    -- Reject extra explicit grants, ownership and callable privileged routines.
    IF EXISTS (
         SELECT FROM unnest(targets) AS t(id)
         WHERE has_function_privilege(r.oid, t.id, 'EXECUTE') IS NOT TRUE
            OR has_function_privilege(r.oid, t.id, 'EXECUTE WITH GRANT OPTION')
       )
       OR EXISTS (
         SELECT FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
         WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema'
           AND p.oid <> ALL(targets)
           AND (p.proowner = r.oid
             OR EXISTS (SELECT FROM aclexplode(p.proacl) a WHERE a.grantee = r.oid)
             OR ((p.prosecdef OR starts_with(p.proname, 'kamille_api_'))
                 AND has_function_privilege(r.oid, p.oid, 'EXECUTE')))
       ) THEN
      RAISE EXCEPTION 'Unexpected writer function privileges: %', r.rolname;
    END IF;
  END LOOP;
END $$;
COMMIT;
`);
