// Mirror writer-grants.ts using only catalog metadata. Readiness must never
// claim an operation ID, run a writer function or read application rows.
// Only the grant SQL enforces the exact set of functions. This check needs every
// function that this version calls and accepts others that were granted safely.
pub(crate) async fn ready(db: impl sqlx::PgExecutor<'_>) -> bool {
    let check = sqlx::query_scalar::<_, bool>(
        "WITH app_schemas AS (
           SELECT oid, nspname, nspowner FROM pg_namespace
           WHERE nspname !~ '^pg_' AND nspname <> 'information_schema'
         ), expected(id, result, exposed) AS (VALUES
           ('public.kamille_api_mark_notifications_read(text, uuid, boolean, boolean, uuid[])'::regprocedure, 'integer'::regtype, true),
           ('public.kamille_api_clear_weather(text, uuid, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_set_water_deleted(text, uuid, uuid, boolean, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_log_water(text, uuid, uuid, date, integer, integer, integer, text, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_task_label(text, uuid, text, uuid, text, text, integer, boolean, double precision, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_task_filter(text, uuid, text, uuid, text, text, text, integer, boolean, double precision, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_custom_food(text, uuid, text, uuid, text, text, text, text, double precision, integer, integer, integer, integer, integer, integer, boolean, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_exercise(text, uuid, text, uuid, text, text, boolean, text, text[], text[], boolean, text, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_like(text, uuid, uuid, uuid, boolean)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_fitness_preferences(text, uuid, text, text, text, integer, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_notification_preferences(text, uuid, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_task_project(text, uuid, text, uuid, text, text, text, text, boolean, boolean, boolean, double precision, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_body_check(text, uuid, text, uuid, date, boolean, text, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_fluid_goal(text, uuid, integer, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_entry(text, uuid, text, uuid, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_task_section(text, uuid, text, uuid, uuid, text, text, boolean, double precision, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_task_view_options(text, uuid, text, text, text, text, boolean, integer, text, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_nutrition_day(text, uuid, date, text, boolean, text, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_task_create(text, uuid, uuid, uuid, text, text, integer, text, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_sharing(text, uuid, text, text, boolean, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_quick_add(text, uuid, uuid, date, integer, integer, text, integer, integer, integer, integer, integer, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_task_update(text, uuid, uuid, text, text, integer, double precision, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_top_picks(text, uuid, text, uuid[], uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_reading_progress(text, uuid, uuid, integer, integer, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_watch_log(text, uuid, text, uuid, jsonb, integer, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_save_weather_place(text, uuid, date, text, integer, integer, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_season_rating(text, uuid, uuid, integer, integer, integer, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_entry_copies(text, uuid, date, integer, integer, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_routine(text, uuid, text, uuid, uuid, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_delete_watch_entry(text, uuid, uuid, integer, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_patch_nutrition_entry(text, uuid, uuid, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_delete_workout(text, uuid, text, uuid, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_change_friendship(text, uuid, text, text, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_block(text, uuid, text, boolean, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_person_report(text, uuid, text, uuid, text, text, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_comment(text, uuid, text, uuid, uuid, text, text, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_delete_task(text, uuid, uuid, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_delete_recipe(text, uuid, uuid, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_log_watch(text, uuid, uuid, uuid, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_add_watch_entry(text, uuid, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_mark_episodes(text, uuid, uuid, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_mobile_watching(text, uuid, text, uuid, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_profile_photo(text, uuid, uuid, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_reserve_meal(text, uuid, uuid, uuid[], jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_upload(text, uuid, uuid, text, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_task_comments(text, uuid, text, uuid, uuid, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_workout_integration(text, uuid, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_select_calendars(text, uuid, text[])'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_provider_connection(text, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_manual_sync(text, uuid, text, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_consent(text, uuid, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_muse_capacity(text, uuid)'::regprocedure, 'integer'::regtype, true),
           ('public.kamille_api_nutrition_photo(text, uuid, uuid, text, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_mobile_photo(text, uuid, text, uuid, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_mobile_plan(text, uuid, text, uuid, date, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_patch_watch_entry(text, uuid, uuid, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_reading_session(text, uuid, text, uuid, integer, uuid, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_task_state(text, uuid, uuid, boolean, integer, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_undo_completion(text, uuid, uuid)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_remove_entries(text, uuid, uuid[])'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_food_picture(text, uuid, text, text, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_recipe_photo(text, uuid, uuid, text, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_file_visibility(text, uuid, uuid, boolean, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_add_book(text, uuid, uuid, integer, text, date, date)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_book_entry(text, uuid, text, uuid, integer, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_delete_task_structure(text, uuid, text, uuid, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_settings(text, uuid, text, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_web_removal(text, uuid, text, uuid)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_integration_switch(text, uuid, text, boolean)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_weekly_goal(text, uuid, date, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_dashboard_counter(text, uuid, text, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_nutrition_plan(text, uuid, text, date, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_reorder_tasks(text, uuid, uuid[])'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_duplicate_task(text, uuid, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_bulk_tasks(text, uuid, uuid[], text, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_reschedule_tasks(text, uuid, uuid[], date, date)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_write_mobile_task(text, uuid, text, uuid, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_feed_reaction(text, uuid, text, text, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_oauth_state(text, uuid, text, boolean, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_workout_routine(text, uuid, uuid, uuid)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_save_routine(text, uuid, text, uuid, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_live_editor(text, uuid, text, uuid, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_letterboxd(text, uuid, text, uuid, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_disconnect_provider(text, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_disconnect_whoop(text, uuid)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_disconnect_health(text, uuid)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_connect_health(text, uuid)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_health_batch(text, uuid, uuid, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_connector_recipe(text, text, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_connector_food(text, text, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_connector_watch(text, text, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_connector_whoop(text, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_connector_measurements(text, text, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_connector_workouts(text, text, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_connector_private_log(text, text, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_connector_access(text, boolean)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_app_recipe_files(text, uuid, uuid, text, uuid, uuid, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_app_picture(text, uuid, uuid, text, text, uuid, uuid, text, boolean)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_app_entry(text, uuid, uuid, uuid, text, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_app_plan(text, uuid, uuid, text, date, jsonb, integer, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_app_workout_action(text, uuid, text, uuid, uuid, timestamp, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_app_edit(text, uuid, uuid, uuid, text, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_app_live(text, uuid, text, uuid, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_app_progress_photo(text, uuid, text, uuid, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_app_check(text, uuid, text, uuid, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_app_post(text, uuid)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_app_comment(text, uuid, text, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_app_report(text, uuid, uuid, jsonb, uuid, text, integer)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_app_relationship(text, uuid, text, text, uuid, text, integer)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_app_watching(text, uuid, text, uuid, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_app_import(text, uuid, text, text, uuid, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_app_reading(text, uuid, integer, text, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_import_upload(text, uuid, text, uuid, text, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_import_page(text, uuid, text, uuid, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_import_command(text, uuid, text, uuid, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_connector(text, text, text, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_phone_lists(text, uuid, uuid, text, text, uuid, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_phone_task(text, uuid, uuid, text, text, uuid, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_task_actions(text, uuid, text, uuid, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_task_sync_page(text, uuid, jsonb, integer)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_task_thread(text, uuid, uuid, uuid, text, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_mobile_picture(text, uuid, text, uuid, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_mobile_settings(text, uuid, text, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_device_status(text, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_mobile_sync(text, uuid, text, timestamptz)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_push_device(text, uuid, text, text, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_own_picture(text, uuid, text, uuid, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_profile_names(text, uuid, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_manual_activity(text, uuid, uuid, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_workout_log(text, uuid, text, uuid, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_app_fitness(text, uuid, text, uuid, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_save_recipe(text, uuid, text, uuid, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_copy_recipe(text, uuid, uuid)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_mobile_recipe(text, uuid, text, uuid, uuid, timestamp, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_mobile_recipe_photo(text, uuid, uuid, text, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_goodreads(text, uuid, text, uuid, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_set_book_status(text, uuid, integer, uuid, text, date, date, integer, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_correct_read(text, uuid, integer, uuid, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_mobile_book_import(text, uuid, text, uuid, jsonb, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_mobile_music_sharing(text, uuid, text, uuid, text)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_nutrition_batch(text, uuid, text, date, integer, jsonb)'::regprocedure, 'jsonb'::regtype, true),
           ('public.kamille_api_feed_owner(text, text)'::regprocedure, 'text'::regtype, false),
           ('public.kamille_api_reserve_import(text, uuid, text, jsonb)'::regprocedure, 'jsonb'::regtype, false),
           ('public.kamille_api_recipe_round(double precision)'::regprocedure, 'numeric'::regtype, false),
           ('public.kamille_api_claim_web(text, uuid)'::regprocedure, 'void'::regtype, false),
           ('public.kamille_api_copy_task(text, uuid, text, uuid)'::regprocedure, 'jsonb'::regtype, false),
           ('public.kamille_api_begin_mobile(text, uuid, uuid, text, integer, uuid)'::regprocedure, 'jsonb'::regtype, false),
           ('public.kamille_api_finish_mobile(text, uuid, text, integer, uuid)'::regprocedure, 'jsonb'::regtype, false)
           -- Existing private deployments can start before the direct-only
           -- migration and grant. Once callable, check the same owner and ACL.
           UNION ALL
           SELECT * FROM (VALUES
             (to_regprocedure('public.kamille_api_operation(uuid, jsonb)'), 'boolean'::regtype, true),
             (to_regprocedure('public.kamille_api_operation_result(uuid)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_view_file(text, uuid, text)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_direct_settings(text, uuid, text, jsonb)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_local_task(text, uuid, text, uuid, jsonb)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_edit_web_entry(text, uuid, uuid, jsonb)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_enqueue(text, uuid, text)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_read_check_in(text, uuid, uuid)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_week_counters(text, date, text)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_local_target(text, uuid, date, integer)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_task_structure(text, uuid, text, uuid, jsonb)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_todoist_credential(text, uuid)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_todoist_refresh(text, uuid, uuid, jsonb)'), 'boolean'::regtype, true),
             (to_regprocedure('public.kamille_api_todoist_stats(text, uuid, uuid, jsonb)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_direct_plan(text, uuid, date, jsonb, integer, jsonb)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_direct_program(text, uuid, date, uuid, text, text, text, jsonb)'), 'uuid'::regtype, true),
             (to_regprocedure('public.kamille_api_pending_check_in(text, uuid, uuid, date, integer, integer, integer, integer, numeric, jsonb)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_direct_upload(text, uuid, uuid, text, jsonb)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_nutrition_image(text, uuid, text, uuid, uuid, integer, timestamptz)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_picture_choice(text, uuid, text, uuid, text, boolean, text)'), 'uuid'::regtype, true),
             (to_regprocedure('public.kamille_api_avatars(text, text[], boolean)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_social(text, uuid, text, jsonb)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_provider_food(text, uuid, jsonb)'), 'uuid'::regtype, true),
             (to_regprocedure('public.kamille_api_issue_muse(text, uuid, text, text, text)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_social_activities(text, text, timestamp, timestamp, uuid, integer)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_manual_replay(text, uuid)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_direct_consent(text, text, text, text, jsonb)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_copy_recipe(text, uuid, uuid, jsonb)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_direct_weather(text, uuid, text, jsonb)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_feed_rows(text, date, date, text)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_feed_related(text, text, text[])'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_social_report(text, uuid, jsonb)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_queue_sync(text, uuid, text, boolean)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_fitness_effect(text, uuid, uuid, text)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_social_provider(text, uuid, jsonb)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_fitness_details(text, uuid, text)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_provider_job(text, uuid, text, text, jsonb)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_media_job(text, uuid, text, jsonb)'), 'boolean'::regtype, true),
             (to_regprocedure('public.kamille_api_media_result(text, uuid)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_fitness_progress(text, uuid, uuid, date, text, jsonb, uuid[])'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_media_upload(text, uuid, uuid, text, jsonb)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_fitness_change(text, uuid, text, uuid, jsonb)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_calendar_page(text, date, date, text)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_fitness_copy(text, uuid, text, uuid, uuid)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_media_edit(text, uuid, uuid, text, jsonb, date)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_mail_job(text, uuid, text, boolean)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_strava_report(text)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_media_watch(text, uuid, uuid, text, jsonb)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_music_cache(text, text, text, text[], text, bigint, integer)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_picture_change(text, uuid, uuid, text, jsonb)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_task_job(text, uuid, text, uuid, jsonb)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_notice_page(text, uuid, integer, text)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_notice_subjects(text, uuid[])'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_resolved_servings(text, uuid, date, integer, jsonb, text[])'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_keep_streak(text, uuid)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_travel(text, uuid, text, jsonb)'), 'jsonb'::regtype, true),
             (to_regprocedure('public.kamille_api_ensure_inbox(text, uuid)'), 'uuid'::regtype, true)
           ) direct_writers(id, result, exposed)
           WHERE $1 OR has_function_privilege(id, 'EXECUTE')
         )
         SELECT current_user = session_user
           AND current_setting('transaction_read_only') = 'off'
           AND current_setting('transaction_isolation') = 'read committed'
           AND NOT pg_is_in_recovery()
           AND login.rolcanlogin AND NOT writer.rolcanlogin
           AND login.rolname <> 'kamille_api_reader'
           AND pg_has_role(login.oid, writer.oid, 'USAGE')
           AND NOT EXISTS (
             SELECT FROM pg_roles reader WHERE reader.rolname = 'kamille_api_reader'
               AND (pg_has_role(reader.oid, writer.oid, 'MEMBER')
                    OR EXISTS (SELECT FROM expected e
                               WHERE has_function_privilege(reader.oid, e.id, 'EXECUTE')))
           )
           AND NOT EXISTS (
             SELECT FROM pg_roles r
             WHERE r.oid IN (login.oid, writer.oid)
               AND (r.rolsuper OR r.rolcreaterole OR r.rolcreatedb
                    OR r.rolbypassrls OR r.rolreplication)
           )
           -- Reject every other membership, including NOINHERIT reader grants.
           -- A PG16 role creator can hold ADMIN alone without access to the login.
           AND NOT EXISTS (
             SELECT FROM pg_auth_members m
             WHERE (m.member IN (login.oid, writer.oid)
                    AND (m.roleid <> writer.oid OR m.admin_option))
                OR (m.roleid = login.oid AND (m.inherit_option OR m.set_option))
           )
           AND has_schema_privilege('public', 'USAGE')
           AND NOT has_schema_privilege('public', 'USAGE WITH GRANT OPTION')
           AND NOT has_database_privilege(current_database(), 'CREATE')
           AND NOT EXISTS (
             SELECT FROM pg_database WHERE datname = current_database()
               AND datdba IN (login.oid, writer.oid)
           )
           AND NOT EXISTS (
             SELECT FROM app_schemas s
             WHERE s.nspowner IN (login.oid, writer.oid)
                OR has_schema_privilege(s.oid, 'CREATE')
                OR (s.nspname <> 'public' AND has_schema_privilege(s.oid, 'USAGE'))
           )
           AND NOT EXISTS (
             SELECT FROM expected e LEFT JOIN pg_proc p ON p.oid = e.id
             WHERE (
               p.prokind = 'f' AND p.prosecdef = e.exposed
               AND p.provolatile = 'v' AND NOT p.proisstrict
               AND p.prorettype = e.result AND NOT p.proretset
               AND 'search_path=pg_catalog, pg_temp' = ANY(p.proconfig)
               AND p.proowner NOT IN (login.oid, writer.oid)
               AND (p.proname = 'kamille_api_mark_notifications_read' OR p.proowner = (
                 SELECT proowner FROM pg_proc WHERE oid = 'public.kamille_api_claim_web(text, uuid)'::regprocedure
               ))
               AND has_function_privilege(p.proowner, p.oid, 'EXECUTE')
               AND has_function_privilege(writer.oid, p.oid, 'EXECUTE') = e.exposed
               AND has_function_privilege(p.oid, 'EXECUTE') = e.exposed
               AND NOT has_function_privilege(p.oid, 'EXECUTE WITH GRANT OPTION')
               AND NOT EXISTS (
                 SELECT FROM aclexplode(coalesce(p.proacl, acldefault('f', p.proowner))) a
                 WHERE a.grantee <> p.proowner
                   AND (a.grantee <> writer.oid OR a.is_grantable OR NOT e.exposed)
               )
             ) IS NOT TRUE
           )
           AND NOT EXISTS (
             SELECT FROM pg_proc p JOIN app_schemas s ON s.oid = p.pronamespace
             WHERE NOT EXISTS (SELECT FROM expected e WHERE e.exposed AND e.id = p.oid)
               AND (p.proowner IN (login.oid, writer.oid)
                    OR EXISTS (SELECT FROM aclexplode(p.proacl) a
                               WHERE a.grantee IN (login.oid, writer.oid))
                    OR ((p.prosecdef OR starts_with(p.proname, 'kamille_api_'))
                        AND has_function_privilege(p.oid, 'EXECUTE')))
               -- A deploy grants the next version's functions while this one
               -- still serves. Accept only the form that the grant SQL allows.
               AND (
                 s.nspname = 'public' AND starts_with(p.proname, 'kamille_api_')
                 AND p.prokind = 'f' AND p.prosecdef
                 AND 'search_path=pg_catalog, pg_temp' = ANY(p.proconfig)
                 AND p.proowner NOT IN (login.oid, writer.oid)
                 AND p.proowner = (
                   SELECT proowner FROM pg_proc WHERE oid = 'public.kamille_api_claim_web(text, uuid)'::regprocedure
                 )
                 AND NOT EXISTS (
                   SELECT FROM aclexplode(coalesce(p.proacl, acldefault('f', p.proowner))) a
                   WHERE a.grantee <> p.proowner AND (a.grantee <> writer.oid OR a.is_grantable)
                 )
               ) IS NOT TRUE
           )
           -- The web request ID must still arbitrate concurrent inserts.
           AND EXISTS (
               SELECT FROM pg_index i
               WHERE i.indexrelid = to_regclass('public.nutrition_water_logs_request_unique')
                 AND i.indrelid = 'public.nutrition_water_logs'::regclass
                 AND i.indisunique AND i.indisvalid AND i.indisready AND i.indimmediate
                 AND i.indnkeyatts = 2
                 AND pg_get_indexdef(i.indexrelid, 1, false) = 'user_id'
                 AND pg_get_indexdef(i.indexrelid, 2, false) = 'client_request_id'
                 AND pg_get_expr(i.indpred, i.indrelid) = '(client_request_id IS NOT NULL)'
           )
           -- Required ON CONFLICT targets and domain uniqueness checks.
           AND NOT EXISTS (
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
           )
           -- PL/pgSQL resolves these columns only when the function runs.
           AND NOT EXISTS (
             SELECT FROM (VALUES
               ('kamille_api_write_claims', 'operation_id'), ('kamille_api_write_claims', 'expires_at'),
               ('notifications', 'id'), ('notifications', 'user_id'), ('notifications', 'actor_id'),
               ('notifications', 'kind'), ('notifications', 'dedupe_key'),
               ('notifications', 'read_at'), ('notifications', 'data'),
               ('user_blocks', 'blocker_id'), ('user_blocks', 'blocked_id'),
               ('user_blocks', 'created_at'),
               ('user_reports', 'id'), ('user_reports', 'reporter_id'), ('user_reports', 'reported_user_id'),
               ('user_reports', 'target_kind'), ('user_reports', 'target_id'), ('user_reports', 'post_id'),
               ('user_reports', 'reason'), ('user_reports', 'note'), ('user_reports', 'snapshot'),
               ('user_reports', 'status'), ('user_reports', 'hidden_by'), ('user_reports', 'created_at'),
               ('activities', 'id'), ('activities', 'user_id'), ('activities', 'source'),
               ('activities', 'status'), ('activities', 'deleted_at'),
               ('activities', 'provider_slug'), ('activities', 'visibility'),
               ('activities', 'likes_count'), ('activities', 'comments_count'), ('activities', 'updated_at'),
               ('fitness_live_workouts', 'id'), ('fitness_live_workouts', 'user_id'),
               ('fitness_live_workouts', 'version'), ('fitness_live_workouts', 'title'),
               ('fitness_live_workouts', 'notes'), ('fitness_live_workouts', 'started_at'),
               ('fitness_live_workouts', 'routine_id'), ('fitness_live_workouts', 'activity_id'),
               ('fitness_live_workouts', 'document'), ('fitness_live_workouts', 'client_id'),
               ('fitness_live_workouts', 'client_base_version'), ('fitness_live_workouts', 'updated_at'),
               ('activities', 'start_time'), ('activities', 'created_at'),
               ('activities','elevation_gain_m'), ('activities','rpe'), ('activities','max_hr'),
               ('activities', 'entry_method'), ('activities', 'sport'), ('activities', 'title'),
               ('activities', 'notes'), ('activities', 'duration_sec'), ('activities', 'end_time'),
               ('activities', 'avg_hr'), ('activities', 'distance_m'), ('activities', 'hidden_by_admin_at'),
               ('activity_sets', 'exercise_name'), ('hevy_workout_exports', 'user_id'),
               ('hevy_workout_exports', 'status'), ('hevy_workout_exports', 'revision'),
               ('activity_sets', 'activity_id'), ('activity_sets', 'exercise_id'),
               ('activity_sets', 'set_type'), ('activity_sets', 'weight_kg'),
               ('activity_sets', 'reps'), ('activity_sets', 'duration_sec'),
               ('activity_sets', 'distance_m'), ('activity_sets', 'order_index'),
               ('hevy_workout_exports', 'activity_id'),
               ('hevy_workout_exports', 'claimed_at'), ('hevy_workout_exports', 'claim_token'),
               ('hevy_workout_exports', 'permanent'), ('hevy_workout_exports', 'hevy_workout_id'),
               ('hevy_workout_exports', 'updated_at'), ('integration_accounts', 'last_error'),
               ('integration_credentials', 'account_id'), ('integration_sync_state', 'account_id'),
               ('spotify_playlist_updates', 'id'), ('spotify_playlist_updates', 'account_id'),
               ('activity_comments', 'id'), ('activity_comments', 'activity_id'),
               ('activity_comments', 'user_id'), ('activity_comments', 'likes_count'),
               ('activity_comments', 'body'), ('activity_comments', 'parent_comment_id'),
               ('activity_comments', 'created_at'), ('activity_comments', 'updated_at'),
               ('activity_likes', 'activity_id'), ('activity_likes', 'user_id'),
               ('activity_likes', 'created_at'), ('activity_likes', 'updated_at'),
               ('reading_entries', 'import_source'),
               ('watch_logs', 'import_source'),
               ('watch_episode_plays', 'watched_on'),
               ('feed_update_comments', 'id'),
               ('feed_update_comments', 'update_key'),
               ('feed_update_comments', 'owner_id'),
               ('feed_update_comments', 'user_id'),
               ('feed_update_comments', 'body'),
               ('feed_update_comments', 'created_at'),
               ('feed_update_comments', 'updated_at'),
               ('feed_update_likes', 'id'),
               ('feed_update_likes', 'update_key'),
               ('feed_update_likes', 'owner_id'),
               ('feed_update_likes', 'user_id'),
               ('feed_update_likes', 'created_at'),
               ('feed_update_comment_likes', 'id'),
               ('feed_update_comment_likes', 'comment_id'),
               ('feed_update_comment_likes', 'user_id'),
               ('feed_update_comment_likes', 'created_at'),
               ('comment_likes', 'comment_id'), ('comment_likes', 'user_id'),
               ('comment_likes', 'created_at'), ('comment_likes', 'updated_at'),
               ('follows', 'follower_id'), ('follows', 'followed_id'),
               ('follows', 'created_at'), ('follows', 'updated_at'),
               ('follow_requests', 'id'), ('follow_requests', 'status'),
               ('follow_requests', 'follower_id'), ('follow_requests', 'followed_id'),
               ('follow_requests', 'created_at'), ('follow_requests', 'updated_at'),
               ('user_social_settings', 'user_id'), ('user_social_settings', 'profile_visibility'),
               ('user_social_settings', 'bio'), ('user_social_settings', 'location'), ('user_social_settings', 'website'),
               ('user_social_settings', 'recipes_visibility'), ('user_social_settings', 'watching_visibility'),
               ('user_social_settings', 'created_at'), ('user_social_settings', 'updated_at'),
               ('recipes', 'id'), ('recipes', 'user_id'), ('recipes', 'visibility'),
               ('recipes', 'photo_width'), ('recipes', 'photo_height'), ('recipes', 'updated_at'),
               ('fitness_progress_photos', 'file_id'), ('books', 'cover_file_id'),
               ('nutrition_food_pictures', 'id'), ('nutrition_food_pictures', 'source'), ('nutrition_food_pictures', 'code'),
               ('nutrition_user_food_pictures', 'user_id'), ('nutrition_user_food_pictures', 'food_key'),
               ('nutrition_user_food_pictures', 'choice'), ('nutrition_user_food_pictures', 'picture_id'),
               ('nutrition_user_food_pictures', 'own_width'), ('nutrition_user_food_pictures', 'own_height'),
               ('nutrition_user_food_pictures', 'updated_at'),
               ('nutrition_food_pictures', 'file_id'), ('nutrition_user_food_pictures', 'own_file_id'),
               ('activity_media', 'file_id'), ('strava_activity_photos', 'file_id'),
               ('recipes', 'photo_file_id'), ('recipe_ingredients', 'recipe_id'),
               ('books', 'id'), ('books', 'hardcover_book_id'), ('books', 'default_edition_id'),
               ('reading_entries', 'id'), ('reading_entries', 'user_id'), ('reading_entries', 'created_at'),
               ('reading_entries', 'book_id'), ('reading_entries', 'deleted_at'),
               ('reading_entries', 'rating'), ('reading_entries', 'review_has_spoilers'),
               ('reading_entries', 'owned'), ('reading_entries', 'visibility'),
               ('reading_entries', 'hidden_by_admin_at'), ('reading_entries', 'added_at'),
               ('reading_entries', 'status'), ('reading_entries', 'version'), ('reading_entries', 'updated_at'),
               ('reading_sessions', 'id'), ('reading_sessions', 'user_id'), ('reading_sessions', 'entry_id'),
               ('reading_sessions', 'started_on'), ('reading_sessions', 'finished_on'),
               ('reading_sessions', 'finish_precision'), ('reading_sessions', 'paused_on'),
               ('reading_sessions', 'progress_pages'), ('reading_sessions', 'progress_seconds'),
               ('reading_sessions', 'progress_percent'), ('reading_sessions', 'edition_id'),
               ('reading_sessions', 'version'), ('reading_sessions', 'created_at'),
               ('reading_sessions', 'updated_at'), ('reading_sessions', 'deleted_at'),
               ('watch_logs', 'id'), ('watch_logs', 'user_id'), ('watch_logs', 'entry_id'),
               ('watch_logs', 'log_target'), ('watch_logs', 'season_number'), ('watch_logs', 'watched_on'),
               ('watch_logs', 'rating'), ('watch_logs', 'rewatch'), ('watch_logs', 'review'), ('watch_logs', 'tags'),
               ('watch_logs', 'created_at'), ('watch_logs', 'logged_at'),
               ('watch_logs', 'updated_at'), ('watch_logs', 'deleted_at'), ('watch_logs', 'version'),
               ('watch_episode_plays', 'entry_id'), ('watch_episode_plays', 'user_id'),
               ('watch_episode_plays', 'version'), ('watch_episode_plays', 'updated_at'),
               ('watch_episode_plays', 'deleted_at'), ('watch_episode_plays', 'id'),
               ('watch_episode_plays', 'created_at'), ('watch_episode_plays', 'episode_id'),
               ('screen_episodes', 'id'), ('screen_episodes', 'title_id'), ('screen_episodes', 'air_date'),
               ('screen_episodes', 'episode_number'), ('screen_episodes', 'season_number'),
               ('watch_season_ratings', 'id'), ('watch_season_ratings', 'user_id'),
               ('watch_season_ratings', 'entry_id'), ('watch_season_ratings', 'season_number'),
               ('watch_season_ratings', 'rating'), ('watch_season_ratings', 'version'),
               ('watch_season_ratings', 'created_at'), ('watch_season_ratings', 'updated_at'),
               ('watch_season_ratings', 'deleted_at'),
               ('screen_titles', 'id'), ('screen_titles', 'kind'),
               ('watch_entries', 'id'), ('watch_entries', 'title_id'), ('watch_entries', 'kind'),
               ('watch_entries', 'status'), ('watch_entries', 'rating'), ('watch_entries', 'liked'),
               ('watch_entries', 'favourite_position'), ('watch_entries', 'updated_at'), ('watch_entries', 'created_at'),
               ('watch_entries', 'user_id'), ('watch_entries', 'visibility'), ('watch_entries', 'version'),
               ('watch_entries', 'deleted_at'), ('watch_entries', 'hidden_by_admin_at'),
               ('api_idempotency_keys', 'user_id'), ('api_idempotency_keys', 'key'),
               ('api_idempotency_keys', 'request_hash'), ('api_idempotency_keys', 'status'),
               ('api_idempotency_keys', 'result'), ('api_idempotency_keys', 'created_at'),
               ('weather_locations', 'id'), ('weather_locations', 'user_id'),
               ('weather_locations', 'effective_from'), ('weather_locations', 'name'),
               ('weather_locations', 'latitude_tenths'), ('weather_locations', 'longitude_tenths'),
               ('weather_locations', 'created_at'), ('weather_locations', 'updated_at'),
               ('user_preferences', 'id'), ('user_preferences', 'user_id'), ('user_preferences', 'preferences'),
               ('user_preferences', 'fitness_weight_unit'), ('user_preferences', 'fitness_distance_unit'),
               ('user_preferences', 'fitness_elevation_unit'), ('user_preferences', 'fitness_rest_seconds'),
               ('user_preferences', 'created_at'), ('user_preferences', 'updated_at'),
               ('nutrition_profiles', 'id'), ('nutrition_profiles', 'user_id'), ('nutrition_profiles', 'sex'),
               ('nutrition_profiles', 'birth_year'), ('nutrition_profiles', 'height_cm'), ('nutrition_profiles', 'activity_level'),
               ('nutrition_profiles', 'initial_expenditure_kcal'), ('nutrition_profiles', 'checkin_day_of_week'), ('nutrition_profiles', 'min_valid_day_kcal'),
               ('nutrition_profiles', 'timeline_start_hour'), ('nutrition_profiles', 'timeline_end_hour'), ('nutrition_profiles', 'created_at'),
               ('nutrition_profiles', 'updated_at'),
               ('nutrition_goals', 'id'), ('nutrition_goals', 'user_id'), ('nutrition_goals', 'goal_type'),
               ('nutrition_goals', 'target_rate_pct_per_week'), ('nutrition_goals', 'target_weight_kg'), ('nutrition_goals', 'started_on'),
               ('nutrition_goals', 'ended_on'), ('nutrition_goals', 'is_active'), ('nutrition_goals', 'created_at'),
               ('nutrition_goals', 'updated_at'),
               ('nutrition_programs', 'id'), ('nutrition_programs', 'user_id'), ('nutrition_programs', 'goal_id'),
               ('nutrition_programs', 'mode'), ('nutrition_programs', 'protein_level'), ('nutrition_programs', 'macro_split'),
               ('nutrition_programs', 'target_calories_kcal'), ('nutrition_programs', 'target_protein_g'), ('nutrition_programs', 'target_carbs_g'),
               ('nutrition_programs', 'target_fat_g'), ('nutrition_programs', 'target_fiber_g'), ('nutrition_programs', 'effective_from'),
               ('nutrition_programs', 'is_active'), ('nutrition_programs', 'created_at'), ('nutrition_programs', 'updated_at'),
               ('reading_imports', 'id'), ('reading_imports', 'user_id'), ('reading_imports', 'status'),
               ('reading_imports', 'rows'), ('reading_imports', 'progress'), ('reading_imports', 'summary'),
               ('reading_imports', 'created_at'), ('reading_imports', 'updated_at'),
               ('watching_imports', 'id'), ('watching_imports', 'user_id'), ('watching_imports', 'status'),
               ('watching_imports', 'counts'), ('watching_imports', 'file_name'), ('watching_imports', 'file_bytes'),
               ('watching_imports', 'status_entered_at'), ('watching_imports', 'progressed_at'),
               ('watching_imports', 'confirm_generation'), ('watching_imports', 'created_at'), ('watching_imports', 'updated_at'),
               ('watching_import_films', 'id'), ('watching_import_films', 'import_id'), ('watching_import_films', 'key'),
               ('watching_import_films', 'position'), ('watching_import_films', 'payload'), ('watching_import_films', 'decision'),
               ('watching_import_films', 'title_id'), ('watching_import_films', 'candidates'),
               ('watching_import_films', 'match_state'), ('watching_import_films', 'import_state'),
               ('watching_import_films', 'watches'), ('watching_import_films', 'favourite_position'),
               ('user', 'image'), ('user', 'updated_at'),
               ('profile_pictures', 'user_id'), ('profile_pictures', 'file_id'), ('profile_pictures', 'active'),
               ('profile_pictures', 'visibility'), ('profile_pictures', 'updated_at'),
               ('profile_pictures', 'id'), ('profile_pictures', 'created_at'),
               ('storage_file_variants', 'id'), ('storage_file_variants', 'file_id'), ('storage_file_variants', 'variant'),
               ('storage_file_variants', 'bucket'), ('storage_file_variants', 'region'), ('storage_file_variants', 'key'),
               ('storage_file_variants', 'content_type'), ('storage_file_variants', 's3_uri'), ('storage_file_variants', 'http_url'),
               ('storage_file_variants', 'cdn_url'), ('storage_file_variants', 'created_at'), ('storage_file_variants', 'updated_at'),
               ('storage_files', 'id'), ('storage_files', 'user_id'), ('storage_files', 'size_bytes'),
               ('nutrition_meal_photos', 'id'), ('nutrition_meal_photos', 'file_id'),
               ('nutrition_meal_photos', 'user_id'), ('nutrition_meal_photos', 'width'),
               ('nutrition_meal_photos', 'height'), ('nutrition_meal_photos', 'created_at'),
               ('nutrition_meal_photo_entries', 'entry_id'), ('nutrition_meal_photo_entries', 'photo_id'),
               ('nutrition_meal_photo_entries', 'created_at'),
               ('nutrition_meal_photo_uploads', 'id'), ('nutrition_meal_photo_uploads', 'user_id'),
               ('nutrition_meal_photo_uploads', 'file_id'), ('nutrition_meal_photo_uploads', 'entry_ids'),
               ('nutrition_meal_photo_uploads', 'status'), ('nutrition_meal_photo_uploads', 'photo_id'),
               ('nutrition_meal_photo_uploads', 'expires_at'), ('nutrition_meal_photo_uploads', 'processing_at'),
               ('nutrition_meal_photo_uploads', 'updated_at'), ('nutrition_meal_photo_uploads', 'created_at'),
               ('storage_erasures', 'file_id'), ('storage_erasures', 'bucket'),
               ('storage_erasures', 'keys'), ('storage_erasures', 'reason'),
               ('storage_erasures', 'not_before'), ('storage_erasures', 'created_at'),
               ('storage_erasures', 'updated_at'),
               ('push_devices', 'user_id'), ('push_devices', 'session_id'), ('push_devices', 'token'),
               ('push_devices', 'environment'), ('push_devices', 'enabled'), ('push_devices', 'registered_at'),
               ('session', 'id'), ('session', 'user_id'),
               ('integration_sync_runs', 'account_id'), ('integration_sync_runs', 'id'), ('integration_sync_runs', 'trigger'),
               ('integration_sync_runs', 'started_at'), ('integration_sync_runs', 'status'),
               ('storage_files', 'deleted_reason'), ('storage_files', 'etag'),
               ('storage_files', 'source'), ('storage_files', 'status'), ('storage_files', 'deleted_at'),
               ('storage_files', 'bucket'), ('storage_files', 'region'), ('storage_files', 'folder'), ('storage_files', 'key'),
               ('storage_files', 'filename'), ('storage_files', 'extension'), ('storage_files', 'content_type'),
               ('storage_files', 'is_public'), ('storage_files', 's3_uri'), ('storage_files', 'http_url'),
               ('storage_files', 'cdn_url'), ('storage_files', 'created_at'), ('storage_files', 'updated_at'),
               ('muse_connector_tokens', 'last_used_at'), ('muse_connector_tokens', 'created_at'),
               ('muse_connector_tokens', 'id'), ('muse_connector_tokens', 'user_id'), ('muse_connector_tokens', 'grant_id'), ('muse_connector_tokens', 'revoked_at'),
               ('oauth_grants', 'id'), ('oauth_grants', 'user_id'), ('oauth_grants', 'client_id'), ('oauth_grants', 'revoked_at'),
               ('oauth_authorization_codes', 'code_hash'), ('oauth_authorization_codes', 'redirect_uri'), ('oauth_authorization_codes', 'code_challenge'), ('oauth_authorization_codes', 'scopes'), ('oauth_authorization_codes', 'expires_at'), ('oauth_authorization_codes', 'created_at'),
               ('oauth_clients', 'id'), ('oauth_clients', 'redirect_uris'),
               ('oauth_authorization_codes', 'user_id'), ('oauth_authorization_codes', 'client_id'), ('oauth_authorization_codes', 'used_at'),
               ('integration_accounts', 'id'), ('integration_accounts', 'status'), ('integration_accounts', 'deleted_at'), ('integration_accounts', 'settings'), ('integration_accounts', 'updated_at'),
               ('spotify_feed_settings', 'account_id'), ('spotify_feed_settings', 'enabled_at'),
               ('spotify_liked_songs_feed', 'account_id'), ('spotify_liked_songs_feed', 'enabled'), ('spotify_liked_songs_feed', 'enabled_at'),
               ('account_feature_flags', 'user_id'), ('account_feature_flags', 'flag'),
               ('bowel_movements', 'user_id'), ('bowel_movements', 'occurred_at'), ('bowel_movements', 'created_at'), ('bowel_movements', 'updated_at'), ('bowel_movements', 'client_request_id'), ('bowel_movements', 'request_hash'), ('bowel_movements', 'note'), ('bowel_movements', 'bristol_type'),
               ('nutrition_water_logs', 'id'), ('nutrition_water_logs', 'user_id'),
               ('nutrition_water_logs', 'deleted_at'), ('nutrition_water_logs', 'updated_at'),
               ('nutrition_water_logs', 'local_date'), ('nutrition_water_logs', 'logged_hour'),
               ('nutrition_water_logs', 'logged_minute'), ('nutrition_water_logs', 'volume_ml'),
               ('nutrition_water_logs', 'client_request_id'), ('nutrition_water_logs', 'created_at'),
               ('nutrition_days', 'user_id'), ('nutrition_days', 'local_date'),
               ('nutrition_days', 'status'), ('nutrition_days', 'notes'),
               ('nutrition_days', 'created_at'), ('nutrition_days', 'updated_at'),
               ('nutrition_log_entries', 'id'), ('nutrition_log_entries', 'user_id'),
               ('nutrition_log_entries', 'local_date'), ('nutrition_log_entries', 'logged_hour'),
               ('nutrition_log_entries', 'logged_minute'), ('nutrition_log_entries', 'entry_kind'),
               ('nutrition_log_entries', 'food_id'), ('nutrition_log_entries', 'food_name'),
               ('nutrition_log_entries', 'brand'), ('nutrition_log_entries', 'serving_label'),
               ('nutrition_log_entries', 'serving_quantity'), ('nutrition_log_entries', 'gram_weight'),
               ('nutrition_log_entries', 'calories_kcal'), ('nutrition_log_entries', 'protein_g'),
               ('nutrition_log_entries', 'carbs_g'), ('nutrition_log_entries', 'fat_g'),
               ('nutrition_log_entries', 'fiber_g'), ('nutrition_log_entries', 'volume_ml'),
               ('nutrition_log_entries', 'food_key'), ('nutrition_log_entries', 'deleted_at'),
               ('nutrition_log_entries', 'sort_order'), ('nutrition_log_entries', 'created_at'),
               ('nutrition_log_entries', 'updated_at'), ('nutrition_log_entries', 'extra_nutrients'),
               ('nutrition_foods', 'id'), ('nutrition_foods', 'user_id'), ('nutrition_foods', 'source'),
               ('nutrition_foods', 'external_id'), ('nutrition_foods', 'name'),
               ('nutrition_foods', 'brand'), ('nutrition_foods', 'barcode'),
               ('nutrition_foods', 'calories_kcal'), ('nutrition_foods', 'protein_g'),
               ('nutrition_foods', 'carbs_g'), ('nutrition_foods', 'fat_g'), ('nutrition_foods', 'fiber_g'),
               ('nutrition_foods', 'servings'), ('nutrition_foods', 'extra_nutrients'),
               ('nutrition_foods', 'fluid_ml_per_100g'), ('nutrition_foods', 'cached_at'),
               ('nutrition_foods', 'created_at'), ('nutrition_foods', 'updated_at'),
               ('nutrition_foods', 'deleted_at'),
               ('exercises', 'id'), ('exercises', 'user_id'), ('exercises', 'source'),
               ('exercises', 'external_id'), ('exercises', 'name'), ('exercises', 'tracking_type'),
               ('exercises', 'equipment'), ('exercises', 'primary_muscles'),
               ('exercises', 'secondary_muscles'), ('exercises', 'instructions'),
               ('exercises', 'created_at'), ('exercises', 'updated_at'), ('exercises', 'deleted_at'),
               ('fitness_routines', 'id'), ('fitness_routines', 'user_id'),
               ('fitness_routines', 'provider_slug'), ('fitness_routines', 'external_id'),
               ('fitness_routines', 'folder_external_id'), ('fitness_routines', 'provider_data'),
               ('fitness_routines', 'name'), ('fitness_routines', 'notes'),
               ('fitness_routines', 'created_at'), ('fitness_routines', 'updated_at'),
               ('fitness_routines', 'deleted_at'),
               ('fitness_routine_items', 'id'), ('fitness_routine_items', 'routine_id'),
               ('fitness_routine_items', 'day_index'), ('fitness_routine_items', 'order_index'),
               ('fitness_routine_items', 'exercise_id'), ('fitness_routine_items', 'exercise_name'),
               ('fitness_routine_items', 'target_reps'), ('fitness_routine_items', 'target_weight_kg'),
               ('fitness_routine_items', 'duration_sec'), ('fitness_routine_items', 'rest_seconds'),
               ('fitness_routine_items', 'exercise_template_id'), ('fitness_routine_items', 'superset_id'),
               ('fitness_routine_items', 'notes'), ('fitness_routine_items', 'created_at'),
               ('fitness_routine_items', 'updated_at'),
               ('fitness_routine_sets', 'id'), ('fitness_routine_sets', 'item_id'),
               ('fitness_routine_sets', 'order_index'), ('fitness_routine_sets', 'set_type'),
               ('fitness_routine_sets', 'reps'), ('fitness_routine_sets', 'rep_range_start'),
               ('fitness_routine_sets', 'rep_range_end'), ('fitness_routine_sets', 'weight_kg'),
               ('fitness_routine_sets', 'distance_m'), ('fitness_routine_sets', 'duration_sec'),
               ('fitness_routine_sets', 'custom_metric'), ('fitness_routine_sets', 'created_at'),
               ('fitness_routine_sets', 'updated_at'),
               ('user', 'id'), ('user', 'name'), ('integration_accounts', 'user_id'),
               ('integration_accounts', 'provider_slug'), ('todoist_links', 'user_id'),
               ('task_projects', 'id'), ('task_projects', 'user_id'), ('task_projects', 'parent_project_id'),
               ('task_projects', 'name'), ('task_projects', 'description'), ('task_projects', 'color'),
               ('task_projects', 'view_style'), ('task_projects', 'child_order'), ('task_projects', 'default_order'),
               ('task_projects', 'is_inbox'), ('task_projects', 'is_favorite'), ('task_projects', 'is_collapsed'),
               ('task_projects', 'created_at'), ('task_projects', 'updated_at'), ('task_projects', 'archived_at'),
               ('task_projects', 'deleted_at'), ('task_projects', 'version'),
               ('task_sections', 'id'), ('task_sections', 'user_id'),
               ('task_sections', 'project_id'), ('task_sections', 'name'),
               ('task_sections', 'description'), ('task_sections', 'section_order'),
               ('task_sections', 'is_collapsed'), ('task_sections', 'archived_at'),
               ('task_sections', 'deleted_at'), ('task_sections', 'created_at'),
               ('task_sections', 'updated_at'), ('task_sections', 'version'),
               ('task_view_options', 'user_id'), ('task_view_options', 'view_key'),
               ('task_view_options', 'grouped_by'), ('task_view_options', 'sorted_by'),
               ('task_view_options', 'sort_order'), ('task_view_options', 'show_completed'),
               ('task_view_options', 'priority_filter'), ('task_view_options', 'label_filter'),
               ('task_view_options', 'created_at'), ('task_view_options', 'updated_at'),
               ('task_view_options', 'version'),
               ('fitness_progress_entries', 'id'), ('fitness_progress_entries', 'user_id'),
               ('fitness_progress_entries', 'recorded_at'), ('fitness_progress_entries', 'notes'),
               ('fitness_progress_entries', 'origin'), ('fitness_progress_entries', 'provider_slug'),
               ('fitness_progress_entries', 'external_id'), ('fitness_progress_entries', 'provider_data'),
               ('fitness_progress_entries', 'created_at'), ('fitness_progress_entries', 'updated_at'),
               ('fitness_progress_entries', 'deleted_at'), ('fitness_progress_photos', 'entry_id'),
               ('fitness_progress_measurements', 'entry_id'), ('fitness_progress_measurements', 'name'),
               ('fitness_progress_measurements', 'kind'), ('fitness_progress_measurements', 'value'),
               ('fitness_progress_measurements', 'unit'), ('fitness_progress_measurements', 'created_at'),
               ('task_labels', 'id'), ('task_labels', 'user_id'), ('task_labels', 'name'),
               ('task_labels', 'color'), ('task_labels', 'item_order'), ('task_labels', 'is_favorite'),
               ('task_labels', 'created_at'), ('task_labels', 'updated_at'),
               ('task_labels', 'deleted_at'), ('task_labels', 'version'),
               ('task_filters', 'id'), ('task_filters', 'user_id'), ('task_filters', 'name'),
               ('task_filters', 'query'), ('task_filters', 'color'), ('task_filters', 'item_order'),
               ('task_filters', 'is_favorite'), ('task_filters', 'version'),
               ('task_filters', 'created_at'), ('task_filters', 'updated_at'), ('task_filters', 'deleted_at'),
               ('tasks', 'id'), ('tasks', 'user_id'), ('tasks', 'labels'), ('tasks', 'version'),
               ('tasks', 'project_id'), ('tasks', 'section_id'), ('tasks', 'client_request_id'),
               ('tasks', 'content'), ('tasks', 'description'), ('tasks', 'priority'),
               ('tasks', 'child_order'), ('tasks', 'day_order'), ('tasks', 'created_at'),
               ('tasks', 'is_collapsed'), ('tasks', 'is_uncompletable'),
               ('tasks', 'deleted_at'), ('tasks', 'updated_at'),
               ('tasks', 'parent_task_id'), ('tasks', 'checked'), ('tasks', 'completed_at'),
               ('tasks', 'link_kind'), ('tasks', 'link_ref'), ('tasks', 'auto_complete'),
               ('tasks', 'due_date'), ('tasks', 'due_time'), ('tasks', 'due_timezone'),
               ('tasks', 'due_string'), ('tasks', 'due_is_recurring'), ('tasks', 'due_repeat'),
               ('tasks', 'due_lang'), ('tasks', 'deadline_date'), ('tasks', 'deadline_lang'),
               ('tasks', 'duration_amount'), ('tasks', 'duration_unit'),
               ('task_completions', 'id'), ('task_completions', 'user_id'),
               ('task_completions', 'task_id'), ('task_completions', 'content'),
               ('task_completions', 'completed_at'), ('task_completions', 'closed'),
               ('task_completions', 'due_date'), ('task_completions', 'due_time'),
               ('task_completions', 'due_timezone'), ('task_completions', 'due_string'),
               ('task_completions', 'due_repeat'), ('task_completions', 'next_due_date'),
               ('task_completions', 'next_due_time'), ('task_completions', 'parent_completion_id'),
               ('task_completions', 'reset_subtask_ids'), ('task_completions', 'source'),
               ('task_completions', 'undone_at'), ('task_completions', 'created_at'),
               ('streak_days', 'user_id'), ('streak_days', 'day'),
               ('travel_maps', 'user_id'), ('travel_maps', 'visibility'),
               ('travel_places', 'id'), ('travel_places', 'user_id'), ('travel_places', 'name'),
               ('travel_places', 'country'), ('travel_places', 'region'),
               ('travel_places', 'latitude_tenths'), ('travel_places', 'longitude_tenths'),
               ('travel_places', 'year'), ('travel_places', 'month'),
               ('travel_places', 'created_at'), ('travel_places', 'updated_at'),
               ('travel_marks', 'user_id'), ('travel_marks', 'code'),
               ('task_changes', 'user_id'), ('task_changes', 'revision'),
               ('task_sync_log', 'user_id'), ('task_sync_log', 'xid'),
               ('task_sync_log', 'kind'), ('task_sync_log', 'key'), ('task_sync_log', 'changed_at')
             ) AS required(tbl, col)
             WHERE NOT EXISTS (
               SELECT FROM pg_class c JOIN pg_attribute a ON a.attrelid = c.oid
               WHERE c.relnamespace = 'public'::regnamespace AND c.relname = required.tbl
                 AND c.relkind IN ('r', 'p') AND a.attname = required.col AND NOT a.attisdropped
                 -- A mobile read creation stores SQL NULL for its 201 receipt.
                 AND ((required.tbl, required.col) <> ('api_idempotency_keys', 'result') OR NOT a.attnotnull)
                 -- Explicit clears must remain distinct from absent fields.
                 AND (NOT a.attnotnull OR (required.tbl, required.col) NOT IN (
                   ('nutrition_profiles', 'initial_expenditure_kcal'), ('nutrition_goals', 'target_weight_kg'),
                   ('spotify_liked_songs_feed', 'enabled'),
                   ('reading_entries', 'rating'), ('user_social_settings', 'bio'),
                   ('user_social_settings', 'location'), ('user_social_settings', 'website')
                 ))
                 AND (a.atthasdef OR (required.tbl, required.col) NOT IN (
                   ('nutrition_profiles', 'id'), ('nutrition_goals', 'id'), ('nutrition_programs', 'id'),
                   ('api_idempotency_keys', 'created_at'), ('reading_sessions', 'version'),
                   ('user_preferences', 'id'), ('user_preferences', 'preferences'),
                   ('user_social_settings', 'recipes_visibility'), ('user_social_settings', 'watching_visibility'),
                   ('task_completions', 'id'), ('task_completions', 'reset_subtask_ids'),
                   ('task_sync_log', 'changed_at')
                 ))
             )
           )
           -- Parent locks serialize concurrent child inserts through these FKs.
           -- Copies also need active checks for food and exercise references.
           AND NOT EXISTS (
             SELECT FROM (VALUES
               ('public.follows'::regclass, 'follower_id', 'public.user'::regclass),
               ('public.follows'::regclass, 'followed_id', 'public.user'::regclass),
               ('public.follow_requests'::regclass, 'follower_id', 'public.user'::regclass),
               ('public.follow_requests'::regclass, 'followed_id', 'public.user'::regclass),
               ('public.user_blocks'::regclass, 'blocker_id', 'public.user'::regclass),
               ('public.user_blocks'::regclass, 'blocked_id', 'public.user'::regclass),
               ('public.user_reports'::regclass, 'reporter_id', 'public.user'::regclass),
               ('public.user_reports'::regclass, 'reported_user_id', 'public.user'::regclass),
               ('public.activity_comments'::regclass, 'activity_id', 'public.activities'::regclass),
               ('public.activity_comments'::regclass, 'user_id', 'public.user'::regclass),
               ('public.comment_likes'::regclass, 'comment_id', 'public.activity_comments'::regclass),
               ('public.feed_update_comment_likes'::regclass, 'comment_id', 'public.feed_update_comments'::regclass),
               ('public.api_idempotency_keys'::regclass, 'user_id', 'public.user'::regclass),
               ('public.reading_entries'::regclass, 'user_id', 'public.user'::regclass),
               ('public.reading_entries'::regclass, 'book_id', 'public.books'::regclass),
               ('public.reading_sessions'::regclass, 'user_id', 'public.user'::regclass),
               ('public.reading_sessions'::regclass, 'entry_id', 'public.reading_entries'::regclass),
               ('public.user_social_settings'::regclass, 'user_id', 'public.user'::regclass),
               ('public.user_preferences'::regclass, 'user_id', 'public.user'::regclass),
               ('public.task_projects'::regclass, 'user_id', 'public.user'::regclass),
               ('public.task_projects'::regclass, 'parent_project_id', 'public.task_projects'::regclass),
               ('public.task_sections'::regclass, 'user_id', 'public.user'::regclass),
               ('public.task_sections'::regclass, 'project_id', 'public.task_projects'::regclass),
               ('public.tasks'::regclass, 'project_id', 'public.task_projects'::regclass),
               ('public.tasks'::regclass, 'section_id', 'public.task_sections'::regclass),
               ('public.tasks'::regclass, 'user_id', 'public.user'::regclass),
               ('public.tasks'::regclass, 'parent_task_id', 'public.tasks'::regclass),
               ('public.task_completions'::regclass, 'user_id', 'public.user'::regclass),
               ('public.task_completions'::regclass, 'task_id', 'public.tasks'::regclass),
               ('public.task_completions'::regclass, 'parent_completion_id', 'public.task_completions'::regclass),
               ('public.task_changes'::regclass, 'user_id', 'public.user'::regclass),
               ('public.nutrition_user_food_pictures'::regclass, 'user_id', 'public.user'::regclass),
               ('public.nutrition_user_food_pictures'::regclass, 'picture_id', 'public.nutrition_food_pictures'::regclass),
               ('public.nutrition_user_food_pictures'::regclass, 'own_file_id', 'public.storage_files'::regclass),
               ('public.recipes'::regclass, 'photo_file_id', 'public.storage_files'::regclass),
               ('public.recipes'::regclass, 'user_id', 'public.user'::regclass),
               ('public.recipe_ingredients'::regclass, 'recipe_id', 'public.recipes'::regclass),
               ('public.watch_entries'::regclass, 'user_id', 'public.user'::regclass),
               ('public.watch_logs'::regclass, 'entry_id', 'public.watch_entries'::regclass),
               ('public.watch_episode_plays'::regclass, 'entry_id', 'public.watch_entries'::regclass),
               ('public.watch_episode_plays'::regclass, 'user_id', 'public.user'::regclass),
               ('public.watch_episode_plays'::regclass, 'episode_id', 'public.screen_episodes'::regclass),
               ('public.screen_episodes'::regclass, 'title_id', 'public.screen_titles'::regclass),
               ('public.hevy_workout_exports'::regclass, 'activity_id', 'public.activities'::regclass),
               ('public.watch_season_ratings'::regclass, 'user_id', 'public.user'::regclass),
               ('public.watch_season_ratings'::regclass, 'entry_id', 'public.watch_entries'::regclass),
               ('public.nutrition_log_entries'::regclass, 'user_id', 'public.user'::regclass),
               ('public.nutrition_log_entries'::regclass, 'food_id', 'public.nutrition_foods'::regclass),
               ('public.activities'::regclass, 'user_id', 'public.user'::regclass),
               ('public.activity_sets'::regclass, 'activity_id', 'public.activities'::regclass),
               ('public.activity_sets'::regclass, 'exercise_id', 'public.exercises'::regclass),
               ('public.hevy_workout_exports'::regclass, 'user_id', 'public.user'::regclass),
               ('public.fitness_live_workouts'::regclass, 'user_id', 'public.user'::regclass),
               ('public.fitness_live_workouts'::regclass, 'routine_id', 'public.fitness_routines'::regclass),
               ('public.fitness_routines'::regclass, 'user_id', 'public.user'::regclass),
               ('public.fitness_routine_items'::regclass, 'routine_id', 'public.fitness_routines'::regclass),
               ('public.fitness_routine_items'::regclass, 'exercise_id', 'public.exercises'::regclass),
               ('public.fitness_routine_sets'::regclass, 'item_id', 'public.fitness_routine_items'::regclass),
               ('public.integration_credentials'::regclass, 'account_id', 'public.integration_accounts'::regclass),
               ('public.integration_sync_state'::regclass, 'account_id', 'public.integration_accounts'::regclass),
               ('public.integration_sync_runs'::regclass, 'account_id', 'public.integration_accounts'::regclass),
               ('public.spotify_playlist_updates'::regclass, 'account_id', 'public.integration_accounts'::regclass),
               ('public.spotify_playlist_snapshots'::regclass, 'account_id', 'public.integration_accounts'::regclass),
               ('public.spotify_playlist_additions'::regclass, 'account_id', 'public.integration_accounts'::regclass),
               ('public.spotify_feed_settings'::regclass, 'account_id', 'public.integration_accounts'::regclass),
               ('public.spotify_liked_songs_feed'::regclass, 'account_id', 'public.integration_accounts'::regclass),
               ('public.muse_connector_tokens'::regclass, 'grant_id', 'public.oauth_grants'::regclass),
               ('public.storage_file_variants'::regclass, 'file_id', 'public.storage_files'::regclass),
               ('public.nutrition_meal_photos'::regclass, 'file_id', 'public.storage_files'::regclass),
               ('public.nutrition_meal_photos'::regclass, 'user_id', 'public.user'::regclass),
               ('public.nutrition_meal_photo_entries'::regclass, 'photo_id', 'public.nutrition_meal_photos'::regclass),
               ('public.nutrition_meal_photo_entries'::regclass, 'entry_id', 'public.nutrition_log_entries'::regclass),
               ('public.nutrition_meal_photo_uploads'::regclass, 'photo_id', 'public.nutrition_meal_photos'::regclass),
               ('public.nutrition_meal_photo_uploads'::regclass, 'file_id', 'public.storage_files'::regclass),
               ('public.nutrition_meal_photo_uploads'::regclass, 'user_id', 'public.user'::regclass),
               ('public.profile_pictures'::regclass, 'file_id', 'public.storage_files'::regclass),
               ('public.profile_pictures'::regclass, 'user_id', 'public.user'::regclass),
               ('public.storage_files'::regclass, 'user_id', 'public.user'::regclass),
               ('public.watching_imports'::regclass, 'user_id', 'public.user'::regclass),
               ('public.watching_import_films'::regclass, 'import_id', 'public.watching_imports'::regclass),
               ('public.nutrition_profiles'::regclass, 'user_id', 'public.user'::regclass),
               ('public.nutrition_goals'::regclass, 'user_id', 'public.user'::regclass),
               ('public.nutrition_programs'::regclass, 'user_id', 'public.user'::regclass),
               ('public.nutrition_programs'::regclass, 'goal_id', 'public.nutrition_goals'::regclass),
               ('public.integration_accounts'::regclass, 'user_id', 'public.user'::regclass),
               ('public.todoist_links'::regclass, 'user_id', 'public.user'::regclass),
               ('public.fitness_progress_photos'::regclass, 'entry_id', 'public.fitness_progress_entries'::regclass),
               ('public.fitness_progress_measurements'::regclass, 'entry_id', 'public.fitness_progress_entries'::regclass)
             ) AS required(child, col, parent)
             WHERE NOT EXISTS (
               SELECT FROM pg_constraint fk
               JOIN pg_attribute src ON src.attrelid = fk.conrelid AND src.attname = required.col
               JOIN pg_attribute dst ON dst.attrelid = fk.confrelid AND dst.attname = 'id'
               WHERE fk.contype = 'f' AND fk.convalidated AND NOT fk.condeferrable
                 AND fk.conrelid = required.child AND fk.confrelid = required.parent
                 AND fk.conkey = ARRAY[src.attnum] AND fk.confkey = ARRAY[dst.attnum]
                 -- Hard deletes rely on the parent trigger to cascade to these children.
                 AND (required.child NOT IN (
                   'public.integration_credentials'::regclass,
                   'public.integration_sync_state'::regclass,
                   'public.integration_sync_runs'::regclass,
                   'public.spotify_playlist_updates'::regclass,
                   'public.spotify_playlist_snapshots'::regclass,
                   'public.spotify_playlist_additions'::regclass,
                   'public.watching_import_films'::regclass,
                   'public.fitness_routine_sets'::regclass, 'public.feed_update_comment_likes'::regclass, 'public.comment_likes'::regclass, 'public.recipe_ingredients'::regclass
                 ) OR (
                   fk.confdeltype = 'c' AND EXISTS (
                     SELECT FROM pg_trigger t
                     WHERE t.tgconstraint = fk.oid AND t.tgrelid = required.parent
                       AND t.tgisinternal AND t.tgenabled IN ('O', 'A')
                       AND t.tgtype = 9 -- AFTER ROW DELETE
                   )
                 ))
                 AND (SELECT count(DISTINCT t.tgtype) FROM pg_trigger t
                      WHERE t.tgconstraint = fk.oid AND t.tgrelid = required.child
                        AND t.tgisinternal AND t.tgenabled IN ('O', 'A')
                        AND t.tgtype IN (5, 17)) = 2 -- AFTER ROW INSERT and UPDATE
             )
           )
           -- Close, reopen, label renames and soft deletes all update tasks.
           -- Replica mode can bypass both sync triggers and FK checks.
           AND current_setting('session_replication_role') <> 'replica'
           AND NOT EXISTS (
             SELECT FROM (VALUES
               ('public.task_labels'::regclass, 'task_sync_log_insert', 'public.task_sync_log_rows()'::regprocedure),
               ('public.task_labels'::regclass, 'task_sync_log_update', 'public.task_sync_log_rows()'::regprocedure),
               ('public.task_filters'::regclass, 'task_sync_log_insert', 'public.task_sync_log_rows()'::regprocedure),
               ('public.task_filters'::regclass, 'task_sync_log_update', 'public.task_sync_log_rows()'::regprocedure),
               ('public.task_projects'::regclass, 'task_sync_log_insert', 'public.task_sync_log_rows()'::regprocedure),
               ('public.task_projects'::regclass, 'task_sync_log_update', 'public.task_sync_log_rows()'::regprocedure),
               ('public.task_sections'::regclass, 'task_sync_log_insert', 'public.task_sync_log_rows()'::regprocedure),
               ('public.task_sections'::regclass, 'task_sync_log_update', 'public.task_sync_log_rows()'::regprocedure),
               ('public.tasks'::regclass, 'task_sync_log_insert', 'public.task_sync_log_tasks()'::regprocedure),
               ('public.tasks'::regclass, 'task_sync_log_update', 'public.task_sync_log_tasks()'::regprocedure)
             ) AS required(tbl, trigger_name, fn)
             WHERE NOT EXISTS (
               SELECT FROM pg_trigger t JOIN pg_proc p ON p.oid = t.tgfoid
               WHERE t.tgrelid = required.tbl AND t.tgname = required.trigger_name
                 AND t.tgfoid = required.fn AND NOT p.prosecdef
                 AND t.tgenabled IN ('O', 'A') AND t.tgnewtable = 'after_rows'
                 AND t.tgtype = CASE t.tgname WHEN 'task_sync_log_insert' THEN 4 ELSE 16 END -- AFTER STATEMENT
                 AND (t.tgname = 'task_sync_log_insert' OR t.tgoldtable = 'before_rows')
             )
           )
           AND NOT EXISTS (
             SELECT FROM pg_class c JOIN app_schemas s ON s.oid = c.relnamespace
             WHERE CASE
               WHEN c.relowner IN (login.oid, writer.oid) THEN true
               WHEN c.relkind = 'S' THEN has_sequence_privilege(c.oid, 'USAGE,SELECT,UPDATE')
               WHEN c.relkind IN ('r', 'p', 'v', 'm', 'f') THEN
                 has_table_privilege(c.oid, 'INSERT,UPDATE,DELETE,TRUNCATE,REFERENCES,TRIGGER')
                 OR has_any_column_privilege(c.oid, 'INSERT,UPDATE,REFERENCES')
                 -- Only the original PUBLIC SELECT of these two extension views is ambient.
                 -- An application namesake, modified ACL or column grant remains forbidden.
                 OR ((has_table_privilege(c.oid, 'SELECT') OR has_any_column_privilege(c.oid, 'SELECT'))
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
                         THEN has_table_privilege(c.oid, 'MAINTAIN') ELSE false END
               ELSE false END
           )
         FROM pg_roles login, pg_roles writer
         WHERE login.rolname = current_user AND writer.rolname = 'kamille_api_writer'",
    )
    .bind(true)
    .persistent(false)
    .fetch_one(db)
    .await;
    matches!(check, Ok(true))
}
