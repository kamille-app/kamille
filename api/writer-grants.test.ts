/// <reference types="bun" />
import { expect, test } from "bun:test";
import reader from "./reader.json";
import retired from "./retired.json";

function generate() {
  const script = import.meta.path.replace(/\.test\.ts$/, ".ts");
  const result = Bun.spawnSync([process.execPath, "--no-env-file", script], {
    env: {},
  });
  expect(result.stderr.toString()).toBe("");
  expect(result.exitCode).toBe(0);
  return result.stdout.toString();
}

test("grants only schema usage and the exact writer signatures", () => {
  const sql = generate();
  const grants = sql.match(/^[ \t]*GRANT\s+[^;]+;/gim);
  expect(grants?.map((grant) => grant.trim())).toEqual([
    "GRANT USAGE ON SCHEMA public TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_operation(uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_operation_result(uuid) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_view_file(text, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_direct_settings(text, uuid, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_local_task(text, uuid, text, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_edit_web_entry(text, uuid, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_enqueue(text, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_read_check_in(text, uuid, uuid) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_week_counters(text, date, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_local_target(text, uuid, date, integer) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_task_structure(text, uuid, text, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_todoist_credential(text, uuid) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_todoist_refresh(text, uuid, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_todoist_stats(text, uuid, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_direct_plan(text, uuid, date, jsonb, integer, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_direct_program(text, uuid, date, uuid, text, text, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_pending_check_in(text, uuid, uuid, date, integer, integer, integer, integer, numeric, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_direct_upload(text, uuid, uuid, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_nutrition_image(text, uuid, text, uuid, uuid, integer, timestamptz) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_picture_choice(text, uuid, text, uuid, text, boolean, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_avatars(text, text[], boolean) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_social(text, uuid, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_provider_food(text, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_issue_muse(text, uuid, text, text, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_social_activities(text, text, timestamp, timestamp, uuid, integer) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_manual_replay(text, uuid) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_direct_consent(text, text, text, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_copy_recipe(text, uuid, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_direct_weather(text, uuid, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_feed_rows(text, date, date, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_feed_related(text, text, text[]) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_social_report(text, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_queue_sync(text, uuid, text, boolean) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_fitness_effect(text, uuid, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_social_provider(text, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_fitness_details(text, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_provider_job(text, uuid, text, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_media_job(text, uuid, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_media_result(text, uuid) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_fitness_progress(text, uuid, uuid, date, text, jsonb, uuid[]) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_media_upload(text, uuid, uuid, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_fitness_change(text, uuid, text, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_calendar_page(text, date, date, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_fitness_copy(text, uuid, text, uuid, uuid) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_media_edit(text, uuid, uuid, text, jsonb, date) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_mail_job(text, uuid, text, boolean) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_strava_report(text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_media_watch(text, uuid, uuid, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_music_cache(text, text, text, text[], text, bigint, integer) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_picture_change(text, uuid, uuid, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_task_job(text, uuid, text, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_notice_page(text, uuid, integer, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_notice_subjects(text, uuid[]) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_resolved_servings(text, uuid, date, integer, jsonb, text[]) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_keep_streak(text, uuid) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_ensure_inbox(text, uuid) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_mark_notifications_read(text, uuid, boolean, boolean, uuid[]) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_clear_weather(text, uuid, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_set_water_deleted(text, uuid, uuid, boolean, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_log_water(text, uuid, uuid, date, integer, integer, integer, text, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_task_label(text, uuid, text, uuid, text, text, integer, boolean, double precision, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_task_filter(text, uuid, text, uuid, text, text, text, integer, boolean, double precision, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_custom_food(text, uuid, text, uuid, text, text, text, text, double precision, integer, integer, integer, integer, integer, integer, boolean, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_exercise(text, uuid, text, uuid, text, text, boolean, text, text[], text[], boolean, text, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_like(text, uuid, uuid, uuid, boolean) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_fitness_preferences(text, uuid, text, text, text, integer, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_notification_preferences(text, uuid, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_task_project(text, uuid, text, uuid, text, text, text, text, boolean, boolean, boolean, double precision, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_body_check(text, uuid, text, uuid, date, boolean, text, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_fluid_goal(text, uuid, integer, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_entry(text, uuid, text, uuid, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_task_section(text, uuid, text, uuid, uuid, text, text, boolean, double precision, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_task_view_options(text, uuid, text, text, text, text, boolean, integer, text, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_nutrition_day(text, uuid, date, text, boolean, text, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_task_create(text, uuid, uuid, uuid, text, text, integer, text, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_sharing(text, uuid, text, text, boolean, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_quick_add(text, uuid, uuid, date, integer, integer, text, integer, integer, integer, integer, integer, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_task_update(text, uuid, uuid, text, text, integer, double precision, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_top_picks(text, uuid, text, uuid[], uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_reading_progress(text, uuid, uuid, integer, integer, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_watch_log(text, uuid, text, uuid, jsonb, integer, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_save_weather_place(text, uuid, date, text, integer, integer, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_season_rating(text, uuid, uuid, integer, integer, integer, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_entry_copies(text, uuid, date, integer, integer, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_routine(text, uuid, text, uuid, uuid, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_delete_watch_entry(text, uuid, uuid, integer, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_patch_nutrition_entry(text, uuid, uuid, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_delete_workout(text, uuid, text, uuid, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_change_friendship(text, uuid, text, text, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_block(text, uuid, text, boolean, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_person_report(text, uuid, text, uuid, text, text, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_comment(text, uuid, text, uuid, uuid, text, text, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_delete_task(text, uuid, uuid, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_delete_recipe(text, uuid, uuid, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_log_watch(text, uuid, uuid, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_add_watch_entry(text, uuid, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_mark_episodes(text, uuid, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_mobile_watching(text, uuid, text, uuid, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_profile_photo(text, uuid, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_reserve_meal(text, uuid, uuid, uuid[], jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_upload(text, uuid, uuid, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_task_comments(text, uuid, text, uuid, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_workout_integration(text, uuid, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_select_calendars(text, uuid, text[]) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_provider_connection(text, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_manual_sync(text, uuid, text, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_consent(text, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_muse_capacity(text, uuid) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_nutrition_photo(text, uuid, uuid, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_mobile_photo(text, uuid, text, uuid, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_mobile_plan(text, uuid, text, uuid, date, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_patch_watch_entry(text, uuid, uuid, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_reading_session(text, uuid, text, uuid, integer, uuid, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_task_state(text, uuid, uuid, boolean, integer, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_undo_completion(text, uuid, uuid) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_remove_entries(text, uuid, uuid[]) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_food_picture(text, uuid, text, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_recipe_photo(text, uuid, uuid, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_file_visibility(text, uuid, uuid, boolean, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_add_book(text, uuid, uuid, integer, text, date, date) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_book_entry(text, uuid, text, uuid, integer, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_delete_task_structure(text, uuid, text, uuid, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_settings(text, uuid, text, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_web_removal(text, uuid, text, uuid) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_integration_switch(text, uuid, text, boolean) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_weekly_goal(text, uuid, date, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_dashboard_counter(text, uuid, text, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_nutrition_plan(text, uuid, text, date, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_reorder_tasks(text, uuid, uuid[]) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_duplicate_task(text, uuid, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_bulk_tasks(text, uuid, uuid[], text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_reschedule_tasks(text, uuid, uuid[], date, date) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_write_mobile_task(text, uuid, text, uuid, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_feed_reaction(text, uuid, text, text, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_oauth_state(text, uuid, text, boolean, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_workout_routine(text, uuid, uuid, uuid) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_save_routine(text, uuid, text, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_live_editor(text, uuid, text, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_letterboxd(text, uuid, text, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_disconnect_provider(text, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_disconnect_whoop(text, uuid) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_disconnect_health(text, uuid) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_connect_health(text, uuid) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_health_batch(text, uuid, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_connector_recipe(text, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_connector_food(text, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_connector_watch(text, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_connector_whoop(text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_connector_measurements(text, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_connector_workouts(text, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_connector_private_log(text, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_connector_access(text, boolean) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_app_recipe_files(text, uuid, uuid, text, uuid, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_app_picture(text, uuid, uuid, text, text, uuid, uuid, text, boolean) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_app_entry(text, uuid, uuid, uuid, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_app_plan(text, uuid, uuid, text, date, jsonb, integer, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_app_workout_action(text, uuid, text, uuid, uuid, timestamp, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_app_edit(text, uuid, uuid, uuid, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_app_live(text, uuid, text, uuid, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_app_progress_photo(text, uuid, text, uuid, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_app_check(text, uuid, text, uuid, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_app_post(text, uuid) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_app_comment(text, uuid, text, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_app_report(text, uuid, uuid, jsonb, uuid, text, integer) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_app_relationship(text, uuid, text, text, uuid, text, integer) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_app_watching(text, uuid, text, uuid, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_app_import(text, uuid, text, text, uuid, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_app_reading(text, uuid, integer, text, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_import_upload(text, uuid, text, uuid, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_import_page(text, uuid, text, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_import_command(text, uuid, text, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_connector(text, text, text, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_phone_lists(text, uuid, uuid, text, text, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_phone_task(text, uuid, uuid, text, text, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_task_actions(text, uuid, text, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_task_sync_page(text, uuid, jsonb, integer) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_task_thread(text, uuid, uuid, uuid, text, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_mobile_picture(text, uuid, text, uuid, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_mobile_settings(text, uuid, text, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_device_status(text, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_mobile_sync(text, uuid, text, timestamptz) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_push_device(text, uuid, text, text, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_own_picture(text, uuid, text, uuid, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_profile_names(text, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_manual_activity(text, uuid, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_workout_log(text, uuid, text, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_app_fitness(text, uuid, text, uuid, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_save_recipe(text, uuid, text, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_copy_recipe(text, uuid, uuid) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_mobile_recipe(text, uuid, text, uuid, uuid, timestamp, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_mobile_recipe_photo(text, uuid, uuid, text, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_goodreads(text, uuid, text, uuid, jsonb) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_set_book_status(text, uuid, integer, uuid, text, date, date, integer, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_correct_read(text, uuid, integer, uuid, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_mobile_book_import(text, uuid, text, uuid, jsonb, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_mobile_music_sharing(text, uuid, text, uuid, text) TO kamille_api_writer;",
    "GRANT EXECUTE ON FUNCTION public.kamille_api_nutrition_batch(text, uuid, text, date, integer, jsonb) TO kamille_api_writer;",
  ]);
  expect(sql).not.toMatch(/\b(?:REVOKE|ALTER ROLE|PASSWORD)\b/i);
});

const name = (signature: string) => signature.slice(7, signature.indexOf("("));
const isRetired = (signature: string) =>
  retired.functions.includes(name(signature));

test("the API does not name what is retired, and its rights stay", async () => {
  const sql = generate();
  for (const old of retired.functions)
    expect(sql).toContain(`('public.${old}(`);
  const seen: Record<string, string[]> = reader;
  const views = Object.entries(retired.columns);
  for (const [view, columns] of views)
    expect(seen[view]).toEqual(expect.arrayContaining(columns));
  // A view of which nothing is left has no reader. Of another one, no file that reads it
  // names the column.
  const gone = views.filter(([view, columns]) =>
    seen[view].every((column) => columns.includes(column))
  );
  const names = [...retired.functions, ...gone.map(([view]) => view)];
  const found: string[] = [];
  let files = 0;
  for (const file of new Bun.Glob("{server,crates}/**/*.rs").scanSync(
    import.meta.dir
  )) {
    files++;
    const text = await Bun.file(`${import.meta.dir}/${file}`).text();
    const words = new Set(text.match(/\w+/g));
    for (const old of names) if (words.has(old)) found.push(`${file} ${old}`);
    for (const [view, columns] of views)
      if (words.has(view))
        for (const column of columns)
          if (words.has(column)) found.push(`${file} ${view}.${column}`);
  }
  expect(found).toEqual([]);
  expect(files).toBeGreaterThan(300);
});

test("readiness requires every granted writer with its declared return type", async () => {
  const sql = generate();
  const ready = await Bun.file(
    new URL("./server/src/writer_db.rs", import.meta.url)
  ).text();
  const granted = [
    ...sql.matchAll(/GRANT EXECUTE ON FUNCTION (.+) TO kamille_api_writer;/g),
  ];
  expect(granted).toHaveLength(197);
  const writers = granted.filter(([, signature]) => !isRetired(signature));
  expect(writers).toHaveLength(169);
  // Direct-only functions can be absent from an older private deployment.
  const normalized = ready.replaceAll(
    /to_regprocedure\(('([^']+)')\)/g,
    "$1::regprocedure"
  );
  const exposed = [
    ...normalized.matchAll(
      /\('([^']+)'::regprocedure, '[^']+'::regtype, true\)/g
    ),
  ];
  expect(exposed.map(([, signature]) => signature).sort()).toEqual(
    writers.map(([, signature]) => signature).sort()
  );
  for (const [, signature] of writers) {
    const result =
      signature.includes("todoist_refresh") ||
      signature.includes("kamille_api_operation(") ||
      signature.includes("kamille_api_media_job(")
        ? "boolean"
        : /kamille_api_(ensure_inbox|direct_program|picture_choice|provider_food)\(/.test(
              signature
            )
          ? "uuid"
          : signature.includes("mark_notifications_read") ||
              signature.includes("muse_capacity")
            ? "integer"
            : "jsonb";
    const pair = `'${signature}'::regprocedure, '${result}'::regtype`;
    expect(sql).toContain(`(${pair})`);
    expect(normalized).toContain(`(${pair}, true)`);
  }
});

test("custom food and exercise writes require scoped columns and conflict indexes", async () => {
  const ready = await Bun.file(
    new URL("./server/src/writer_db.rs", import.meta.url)
  ).text();
  const columns = {
    nutrition_foods: [
      "id",
      "user_id",
      "source",
      "external_id",
      "name",
      "brand",
      "barcode",
      "calories_kcal",
      "protein_g",
      "carbs_g",
      "fat_g",
      "fiber_g",
      "servings",
      "extra_nutrients",
      "fluid_ml_per_100g",
      "cached_at",
      "created_at",
      "updated_at",
      "deleted_at",
    ],
    exercises: [
      "id",
      "user_id",
      "source",
      "external_id",
      "name",
      "tracking_type",
      "equipment",
      "primary_muscles",
      "secondary_muscles",
      "instructions",
      "created_at",
      "updated_at",
      "deleted_at",
    ],
  };
  for (const [table, fields] of Object.entries(columns)) {
    for (const field of fields) {
      expect(ready).toContain(`('${table}', '${field}')`);
    }
  }
  for (const sql of [generate(), ready]) {
    expect(sql).toContain("'public.nutrition_foods_pkey', ARRAY['id'], NULL");
    expect(sql).toContain("'public.exercises_pkey', ARRAY['id'], NULL");
    expect(sql).toContain("'public.exercises_owner_source_external_unique'");
    expect(sql).toContain(
      "ARRAY['user_id', 'source', 'external_id'], '(user_id IS NOT NULL)'"
    );
    expect(sql).toContain("'public.exercises_custom_name_unique'");
    expect(sql).toContain(
      "ARRAY['user_id', 'lower(name)'], '((source = ''custom''::text) AND (deleted_at IS NULL))'"
    );
    expect(sql).toContain("i.indexrelid = to_regclass(required.idx)");
    expect(sql).toContain(
      "pg_get_expr(i.indpred, i.indrelid) IS NOT DISTINCT FROM required.predicate"
    );
  }
});

test("like writes require visibility, counter and conflict checks", async () => {
  const ready = await Bun.file(
    new URL("./server/src/writer_db.rs", import.meta.url)
  ).text();
  const columns = {
    activities: [
      "id",
      "user_id",
      "status",
      "deleted_at",
      "provider_slug",
      "visibility",
      "likes_count",
      "updated_at",
    ],
    activity_comments: [
      "id",
      "activity_id",
      "user_id",
      "likes_count",
      "updated_at",
    ],
    activity_likes: ["activity_id", "user_id", "created_at", "updated_at"],
    comment_likes: ["comment_id", "user_id", "created_at", "updated_at"],
    follows: ["follower_id", "followed_id"],
    user_social_settings: ["user_id", "profile_visibility"],
    user_blocks: ["blocker_id", "blocked_id"],
  };
  for (const [table, fields] of Object.entries(columns)) {
    for (const field of fields) {
      expect(ready).toContain(`('${table}', '${field}')`);
    }
  }
  for (const source of [generate(), ready]) {
    const sql = source.replace(/\s+/g, " ");
    expect(sql).toContain(
      "('public.activity_likes'::regclass, 'public.activity_likes_activity_id_user_id_unique', ARRAY['activity_id', 'user_id'], NULL)"
    );
    expect(sql).toContain(
      "('public.comment_likes'::regclass, 'public.comment_likes_comment_id_user_id_unique', ARRAY['comment_id', 'user_id'], NULL)"
    );
  }
});

test("preference writes require the owner conflict index and patch columns", async () => {
  const ready = await Bun.file(
    new URL("./server/src/writer_db.rs", import.meta.url)
  ).text();
  for (const field of [
    "id",
    "user_id",
    "preferences",
    "fitness_weight_unit",
    "fitness_distance_unit",
    "fitness_elevation_unit",
    "fitness_rest_seconds",
    "created_at",
    "updated_at",
  ]) {
    expect(ready).toContain(`('user_preferences', '${field}')`);
  }
  for (const source of [generate(), ready]) {
    expect(source.replace(/\s+/g, " ")).toContain(
      "('public.user_preferences'::regclass, 'public.user_preferences_user_id_unique', ARRAY['user_id'], NULL)"
    );
  }
});

test("profile fields and book ratings support explicit clears", async () => {
  const ready = await Bun.file(
    new URL("./server/src/writer_db.rs", import.meta.url)
  ).text();
  const nullable = ready
    .split("NOT a.attnotnull OR (required.tbl, required.col) NOT IN (")[1]
    ?.split("))")[0];
  expect(nullable).toContain("('reading_entries', 'rating')");
  for (const field of ["bio", "location", "website"]) {
    expect(nullable).toContain(`('user_social_settings', '${field}')`);
  }
});

test("body check-ins require ownership, provenance, measurement and photo columns", async () => {
  const ready = await Bun.file(
    new URL("./server/src/writer_db.rs", import.meta.url)
  ).text();
  const columns = {
    fitness_progress_entries: [
      "id",
      "user_id",
      "recorded_at",
      "notes",
      "origin",
      "provider_slug",
      "external_id",
      "provider_data",
      "created_at",
      "updated_at",
      "deleted_at",
    ],
    fitness_progress_measurements: [
      "entry_id",
      "name",
      "kind",
      "value",
      "unit",
      "created_at",
    ],
    fitness_progress_photos: ["entry_id"],
  };
  for (const [table, fields] of Object.entries(columns)) {
    for (const field of fields) {
      expect(ready).toContain(`('${table}', '${field}')`);
    }
  }
  for (const source of [generate(), ready]) {
    expect(source.replace(/\s+/g, " ")).toContain(
      "('public.fitness_progress_entries'::regclass, 'public.fitness_progress_entries_pkey', ARRAY['id'], NULL)"
    );
  }
});

test("nutrition entry writes, patches and bulk removals, sections and views require their columns and unique keys", async () => {
  const ready = await Bun.file(
    new URL("./server/src/writer_db.rs", import.meta.url)
  ).text();
  expect(ready).toContain(
    "current_setting('transaction_isolation') = 'read committed'"
  );
  const columns = {
    nutrition_foods: ["id", "user_id"],
    nutrition_log_entries: [
      "id",
      "user_id",
      "local_date",
      "logged_hour",
      "logged_minute",
      "sort_order",
      "entry_kind",
      "food_id",
      "food_name",
      "brand",
      "serving_label",
      "serving_quantity",
      "gram_weight",
      "calories_kcal",
      "protein_g",
      "carbs_g",
      "fat_g",
      "fiber_g",
      "extra_nutrients",
      "volume_ml",
      "food_key",
      "created_at",
      "deleted_at",
      "updated_at",
    ],
    task_sections: [
      "id",
      "user_id",
      "project_id",
      "name",
      "description",
      "section_order",
      "is_collapsed",
      "archived_at",
      "deleted_at",
      "created_at",
      "updated_at",
      "version",
    ],
    task_view_options: [
      "user_id",
      "view_key",
      "grouped_by",
      "sorted_by",
      "sort_order",
      "show_completed",
      "priority_filter",
      "label_filter",
      "created_at",
      "updated_at",
      "version",
    ],
  };
  for (const [table, fields] of Object.entries(columns)) {
    for (const field of fields) {
      expect(ready).toContain(`('${table}', '${field}')`);
    }
  }
  for (const source of [generate(), ready]) {
    const sql = source.replace(/\s+/g, " ");
    expect(sql).toContain(
      "('public.kamille_api_write_claims'::regclass, 'public.kamille_api_write_claims_pkey', ARRAY['operation_id'], NULL)"
    );
    expect(sql).toContain(
      "('public.api_idempotency_keys'::regclass, 'public.api_idempotency_keys_pk', ARRAY['user_id', 'key'], NULL)"
    );
    expect(sql).toContain(
      "('public.nutrition_log_entries'::regclass, 'public.nutrition_log_entries_pkey', ARRAY['id'], NULL)"
    );
    expect(sql).toContain(
      "('public.task_sections'::regclass, 'public.task_sections_pkey', ARRAY['id'], NULL)"
    );
    expect(sql).toContain(
      "('public.task_view_options'::regclass, 'public.task_view_options_user_view_idx', ARRAY['user_id', 'view_key'], NULL)"
    );
  }
});

test("nutrition day, task creation, task edits and sharing require their columns and unique keys", async () => {
  const ready = await Bun.file(
    new URL("./server/src/writer_db.rs", import.meta.url)
  ).text();
  const columns = {
    nutrition_days: [
      "user_id",
      "local_date",
      "status",
      "notes",
      "created_at",
      "updated_at",
    ],
    tasks: [
      "id",
      "user_id",
      "project_id",
      "section_id",
      "parent_task_id",
      "content",
      "description",
      "priority",
      "labels",
      "child_order",
      "day_order",
      "is_collapsed",
      "is_uncompletable",
      "checked",
      "completed_at",
      "link_kind",
      "link_ref",
      "auto_complete",
      "due_date",
      "due_time",
      "due_timezone",
      "due_string",
      "due_is_recurring",
      "due_repeat",
      "due_lang",
      "deadline_date",
      "deadline_lang",
      "duration_amount",
      "duration_unit",
      "client_request_id",
      "created_at",
      "updated_at",
      "deleted_at",
      "version",
    ],
    task_changes: ["user_id", "revision"],
    user_social_settings: [
      "user_id",
      "profile_visibility",
      "bio",
      "location",
      "website",
      "recipes_visibility",
      "watching_visibility",
      "created_at",
      "updated_at",
    ],
    recipes: ["user_id", "visibility"],
    watch_entries: [
      "user_id",
      "visibility",
      "version",
      "deleted_at",
      "hidden_by_admin_at",
    ],
  };
  for (const [table, fields] of Object.entries(columns)) {
    for (const field of fields) {
      expect(ready).toContain(`('${table}', '${field}')`);
    }
  }
  for (const source of [generate(), ready]) {
    const sql = source.replace(/\s+/g, " ");
    expect(sql).toContain(
      "('public.nutrition_days'::regclass, 'public.nutrition_days_user_date_unique', ARRAY['user_id', 'local_date'], NULL)"
    );
    expect(sql).toContain(
      "('public.tasks'::regclass, 'public.tasks_pkey', ARRAY['id'], NULL)"
    );
    expect(sql).toContain(
      "('public.tasks'::regclass, 'public.tasks_user_client_request_unique', ARRAY['user_id', 'client_request_id'], '(client_request_id IS NOT NULL)')"
    );
    expect(sql).toContain(
      "('public.user_social_settings'::regclass, 'public.user_social_settings_pkey', ARRAY['user_id'], NULL)"
    );
  }
});

test("top picks require live title and favourite position uniqueness", async () => {
  const ready = await Bun.file(
    new URL("./server/src/writer_db.rs", import.meta.url)
  ).text();
  const columns = {
    screen_titles: ["id", "kind"],
    watch_entries: [
      "id",
      "user_id",
      "title_id",
      "kind",
      "deleted_at",
      "favourite_position",
      "version",
      "updated_at",
    ],
  };
  for (const [table, fields] of Object.entries(columns)) {
    for (const field of fields) {
      expect(ready).toContain(`('${table}', '${field}')`);
    }
  }
  for (const source of [generate(), ready]) {
    const sql = source.replace(/\s+/g, " ");
    expect(sql).toContain(
      "('public.screen_titles'::regclass, 'public.screen_titles_pkey', ARRAY['id'], NULL)"
    );
    expect(sql).toContain(
      "('public.watch_entries'::regclass, 'public.watch_entries_pkey', ARRAY['id'], NULL)"
    );
    expect(sql).toContain(
      "('public.watch_entries'::regclass, 'public.watch_entries_user_title_unique', ARRAY['user_id', 'title_id'], '(deleted_at IS NULL)')"
    );
    expect(sql).toContain(
      "('public.watch_entries'::regclass, 'public.watch_entries_favourite_unique', ARRAY['user_id', 'kind', 'favourite_position'], '((deleted_at IS NULL) AND (favourite_position IS NOT NULL))')"
    );
  }
});

test("book entries, reading sessions and progress, diary edits and weather saves require owner-scoped targets", async () => {
  const ready = await Bun.file(
    new URL("./server/src/writer_db.rs", import.meta.url)
  ).text();
  const required = ready.split(") AS required(tbl, col)")[0];
  const columns = {
    books: ["id", "hardcover_book_id", "default_edition_id"],
    reading_entries: [
      "id",
      "created_at",
      "user_id",
      "book_id",
      "rating",
      "review_has_spoilers",
      "owned",
      "visibility",
      "hidden_by_admin_at",
      "added_at",
      "status",
      "version",
      "updated_at",
      "deleted_at",
    ],
    reading_sessions: [
      "id",
      "user_id",
      "entry_id",
      "started_on",
      "finished_on",
      "finish_precision",
      "paused_on",
      "progress_pages",
      "progress_seconds",
      "progress_percent",
      "edition_id",
      "version",
      "created_at",
      "updated_at",
      "deleted_at",
    ],
    watch_logs: [
      "id",
      "user_id",
      "entry_id",
      "log_target",
      "season_number",
      "watched_on",
      "rating",
      "rewatch",
      "review",
      "tags",
      "updated_at",
      "deleted_at",
      "version",
    ],
    weather_locations: [
      "id",
      "user_id",
      "effective_from",
      "name",
      "latitude_tenths",
      "longitude_tenths",
      "created_at",
      "updated_at",
    ],
  };
  for (const [table, fields] of Object.entries(columns)) {
    for (const field of fields)
      expect(required).toContain(`('${table}', '${field}')`);
  }
  for (const source of [generate(), ready]) {
    const sql = source.replace(/\s+/g, " ");
    for (const table of Object.keys(columns)) {
      expect(sql).toContain(
        `('public.${table}'::regclass, 'public.${table}_pkey', ARRAY['id'], NULL)`
      );
    }
    expect(sql).toContain(
      "('public.books'::regclass, 'public.books_hardcover_book_id_unique', ARRAY['hardcover_book_id'], NULL)"
    );
    expect(sql).toContain(
      "('public.reading_entries'::regclass, 'public.reading_entries_user_book_unique', ARRAY['user_id', 'book_id'], '(deleted_at IS NULL)')"
    );
    expect(sql).toContain(
      "('public.reading_sessions'::regclass, 'public.reading_sessions_one_open', ARRAY['entry_id'], '((finished_on IS NULL) AND (deleted_at IS NULL))')"
    );
    expect(sql).toContain(
      "('public.weather_locations'::regclass, 'public.weather_locations_user_day_unique', ARRAY['user_id', 'effective_from'], NULL)"
    );
  }
});

test("season ratings and routine copies require their columns and unique keys", async () => {
  const ready = await Bun.file(
    new URL("./server/src/writer_db.rs", import.meta.url)
  ).text();
  const columns = {
    watch_season_ratings: [
      "id",
      "user_id",
      "entry_id",
      "season_number",
      "rating",
      "version",
      "created_at",
      "updated_at",
      "deleted_at",
    ],
    fitness_routines: [
      "id",
      "user_id",
      "provider_slug",
      "external_id",
      "folder_external_id",
      "provider_data",
      "name",
      "notes",
      "created_at",
      "updated_at",
      "deleted_at",
    ],
    fitness_routine_items: [
      "id",
      "routine_id",
      "day_index",
      "order_index",
      "exercise_id",
      "exercise_name",
      "target_reps",
      "target_weight_kg",
      "duration_sec",
      "rest_seconds",
      "exercise_template_id",
      "superset_id",
      "notes",
      "created_at",
      "updated_at",
    ],
    fitness_routine_sets: [
      "id",
      "item_id",
      "order_index",
      "set_type",
      "reps",
      "rep_range_start",
      "rep_range_end",
      "weight_kg",
      "distance_m",
      "duration_sec",
      "custom_metric",
      "created_at",
      "updated_at",
    ],
  };
  for (const [table, fields] of Object.entries(columns)) {
    for (const field of fields) {
      expect(ready).toContain(`('${table}', '${field}')`);
    }
  }
  for (const source of [generate(), ready]) {
    const sql = source.replace(/\s+/g, " ");
    for (const table of Object.keys(columns)) {
      expect(sql).toContain(
        `('public.${table}'::regclass, 'public.${table}_pkey', ARRAY['id'], NULL)`
      );
    }
    expect(sql).toContain(
      "('public.watch_season_ratings'::regclass, 'public.watch_season_ratings_entry_season_unique', ARRAY['entry_id', 'season_number'], '(deleted_at IS NULL)')"
    );
  }
});

test("watch and workout deletes require scoped rows and export lookup keys", async () => {
  const ready = await Bun.file(
    new URL("./server/src/writer_db.rs", import.meta.url)
  ).text();
  const childFields = [
    "entry_id",
    "user_id",
    "version",
    "updated_at",
    "deleted_at",
  ];
  const columns = {
    watch_logs: childFields,
    watch_episode_plays: childFields,
    watch_season_ratings: childFields,
    fitness_live_workouts: [
      "id",
      "user_id",
      "version",
      "title",
      "notes",
      "started_at",
      "routine_id",
      "activity_id",
      "document",
      "client_id",
      "client_base_version",
      "updated_at",
    ],
    activity_sets: [
      "activity_id",
      "exercise_id",
      "set_type",
      "weight_kg",
      "reps",
      "duration_sec",
      "distance_m",
      "order_index",
    ],
    activities: [
      "id",
      "user_id",
      "source",
      "provider_slug",
      "status",
      "deleted_at",
      "updated_at",
    ],
    hevy_workout_exports: ["activity_id"],
  };
  for (const [table, fields] of Object.entries(columns)) {
    for (const field of fields) {
      expect(ready).toContain(`('${table}', '${field}')`);
    }
  }
  for (const source of [generate(), ready]) {
    const sql = source.replace(/\s+/g, " ");
    for (const table of [
      "watch_episode_plays",
      "fitness_live_workouts",
      "activities",
    ]) {
      expect(sql).toContain(
        `('public.${table}'::regclass, 'public.${table}_pkey', ARRAY['id'], NULL)`
      );
    }
    expect(sql).toContain(
      "('public.fitness_live_workouts'::regclass, 'public.fitness_live_workouts_user_unique', ARRAY['user_id'], NULL)"
    );
    expect(sql).toContain(
      "('public.hevy_workout_exports'::regclass, 'public.hevy_workout_exports_pkey', ARRAY['activity_id'], NULL)"
    );
  }
});

test("social writes require scoped pairs, visible reports and workout comments", async () => {
  const ready = await Bun.file(
    new URL("./server/src/writer_db.rs", import.meta.url)
  ).text();
  const columns = {
    user: ["id", "name"],
    follows: ["follower_id", "followed_id", "created_at", "updated_at"],
    follow_requests: [
      "id",
      "follower_id",
      "followed_id",
      "status",
      "created_at",
      "updated_at",
    ],
    user_blocks: ["blocker_id", "blocked_id", "created_at"],
    user_reports: [
      "id",
      "reporter_id",
      "reported_user_id",
      "target_kind",
      "target_id",
      "post_id",
      "reason",
      "note",
      "snapshot",
      "status",
      "hidden_by",
      "created_at",
    ],
    activities: [
      "id",
      "user_id",
      "status",
      "deleted_at",
      "provider_slug",
      "visibility",
      "comments_count",
      "updated_at",
    ],
    user_social_settings: ["user_id", "profile_visibility"],
    activity_comments: [
      "id",
      "activity_id",
      "user_id",
      "body",
      "parent_comment_id",
      "likes_count",
      "created_at",
      "updated_at",
    ],
  };
  for (const [table, fields] of Object.entries(columns)) {
    for (const field of fields) {
      expect(ready).toContain(`('${table}', '${field}')`);
    }
  }
  for (const source of [generate(), ready]) {
    const sql = source.replace(/\s+/g, " ");
    for (const table of [
      "follow_requests",
      "user_reports",
      "activities",
      "activity_comments",
    ]) {
      expect(sql).toContain(
        `('public.${table}'::regclass, 'public.${table}_pkey', ARRAY['id'], NULL)`
      );
    }
    for (const table of ["follows", "follow_requests"]) {
      expect(sql).toContain(
        `('public.${table}'::regclass, 'public.${table}_follower_id_followed_id_unique', ARRAY['follower_id', 'followed_id'], NULL)`
      );
    }
    expect(sql).toContain(
      "('public.user_blocks'::regclass, 'public.user_blocks_pk', ARRAY['blocker_id', 'blocked_id'], NULL)"
    );
    expect(sql).toContain(
      "('public.user_reports'::regclass, 'public.user_reports_open_unique', ARRAY['reporter_id', 'target_kind', 'target_id'], '((status = ''open''::text) AND (hidden_by IS NULL))')"
    );
  }
});

test("task and recipe deletes and shelf edits require scoped targets", async () => {
  const ready = await Bun.file(
    new URL("./server/src/writer_db.rs", import.meta.url)
  ).text();
  const columns = {
    tasks: [
      "id",
      "user_id",
      "project_id",
      "section_id",
      "parent_task_id",
      "deleted_at",
      "updated_at",
      "version",
    ],
    task_changes: ["user_id", "revision"],
    recipes: ["id", "user_id", "photo_file_id"],
    recipe_ingredients: ["recipe_id"],
    nutrition_foods: [
      "user_id",
      "source",
      "external_id",
      "deleted_at",
      "updated_at",
    ],
    watch_entries: [
      "id",
      "user_id",
      "title_id",
      "kind",
      "status",
      "rating",
      "liked",
      "visibility",
      "hidden_by_admin_at",
      "version",
      "updated_at",
      "deleted_at",
    ],
  };
  for (const [table, fields] of Object.entries(columns)) {
    for (const field of fields) {
      expect(ready).toContain(`('${table}', '${field}')`);
    }
  }
  for (const source of [generate(), ready]) {
    expect(source.replace(/\s+/g, " ")).toContain(
      "('public.recipes'::regclass, 'public.recipes_pkey', ARRAY['id'], NULL)"
    );
  }
});

test("Letterboxd requires one active import, scoped film keys and unique upload reservations", async () => {
  const ready = await Bun.file(
    new URL("./server/src/writer_db.rs", import.meta.url)
  ).text();
  const grants = generate();
  expect(grants).not.toContain(
    "GRANT EXECUTE ON FUNCTION public.kamille_api_reserve_import"
  );
  for (const source of [grants, ready]) {
    const sql = source.replace(/\s+/g, " ");
    expect(sql).toContain(
      "('public.watching_imports'::regclass, 'public.watching_imports_one_active', ARRAY['user_id'], '(status = ANY (ARRAY[''matching''::text, ''preview''::text, ''running''::text]))')"
    );
    expect(sql).toContain(
      "('public.watching_import_films'::regclass, 'public.watching_import_films_import_key', ARRAY['import_id', 'key'], NULL)"
    );
    expect(sql).toContain(
      "('public.storage_files'::regclass, 'public.storage_files_bucket_key_unique', ARRAY['bucket', 'key'], NULL)"
    );
  }
});

test("parent locks and copied references require active child foreign keys", async () => {
  const ready = await Bun.file(
    new URL("./server/src/writer_db.rs", import.meta.url)
  ).text();
  for (const table of ["integration_accounts", "todoist_links"]) {
    expect(ready).toContain(
      `('public.${table}'::regclass, 'user_id', 'public.user'::regclass)`
    );
  }
  for (const table of [
    "fitness_progress_photos",
    "fitness_progress_measurements",
  ]) {
    expect(ready).toContain(
      `('public.${table}'::regclass, 'entry_id', 'public.fitness_progress_entries'::regclass)`
    );
  }
  for (const [child, column, parent] of [
    ["follows", "follower_id", "user"],
    ["follows", "followed_id", "user"],
    ["follow_requests", "follower_id", "user"],
    ["follow_requests", "followed_id", "user"],
    ["user_blocks", "blocker_id", "user"],
    ["user_blocks", "blocked_id", "user"],
    ["user_reports", "reporter_id", "user"],
    ["user_reports", "reported_user_id", "user"],
    ["activity_comments", "activity_id", "activities"],
    ["activity_comments", "user_id", "user"],
    ["spotify_feed_settings", "account_id", "integration_accounts"],
    ["spotify_liked_songs_feed", "account_id", "integration_accounts"],
    ["muse_connector_tokens", "grant_id", "oauth_grants"],
    ["watching_imports", "user_id", "user"],
    ["storage_file_variants", "file_id", "storage_files"],
    ["profile_pictures", "file_id", "storage_files"],
    ["profile_pictures", "user_id", "user"],
    ["storage_files", "user_id", "user"],
    ["watching_import_films", "import_id", "watching_imports"],
    ["comment_likes", "comment_id", "activity_comments"],
    ["feed_update_comment_likes", "comment_id", "feed_update_comments"],
    ["api_idempotency_keys", "user_id", "user"],
    ["reading_entries", "user_id", "user"],
    ["reading_entries", "book_id", "books"],
    ["reading_sessions", "user_id", "user"],
    ["reading_sessions", "entry_id", "reading_entries"],
    ["user_social_settings", "user_id", "user"],
    ["user_preferences", "user_id", "user"],
    ["task_projects", "user_id", "user"],
    ["task_projects", "parent_project_id", "task_projects"],
    ["task_sections", "user_id", "user"],
    ["task_sections", "project_id", "task_projects"],
    ["tasks", "project_id", "task_projects"],
    ["tasks", "section_id", "task_sections"],
    ["tasks", "user_id", "user"],
    ["tasks", "parent_task_id", "tasks"],
    ["task_completions", "user_id", "user"],
    ["task_completions", "task_id", "tasks"],
    ["task_completions", "parent_completion_id", "task_completions"],
    ["task_changes", "user_id", "user"],
    ["nutrition_user_food_pictures", "user_id", "user"],
    ["nutrition_user_food_pictures", "own_file_id", "storage_files"],
    ["nutrition_user_food_pictures", "picture_id", "nutrition_food_pictures"],
    ["recipes", "photo_file_id", "storage_files"],
    ["recipes", "user_id", "user"],
    ["recipe_ingredients", "recipe_id", "recipes"],
    ["watch_entries", "user_id", "user"],
    ["watch_logs", "entry_id", "watch_entries"],
    ["watch_episode_plays", "entry_id", "watch_entries"],
    ["hevy_workout_exports", "activity_id", "activities"],
    ["watch_season_ratings", "user_id", "user"],
    ["watch_season_ratings", "entry_id", "watch_entries"],
    ["nutrition_log_entries", "user_id", "user"],
    ["nutrition_log_entries", "food_id", "nutrition_foods"],
    ["fitness_routines", "user_id", "user"],
    ["fitness_routine_items", "routine_id", "fitness_routines"],
    ["fitness_routine_items", "exercise_id", "exercises"],
    ["fitness_routine_sets", "item_id", "fitness_routine_items"],
  ]) {
    expect(ready).toContain(
      `('public.${child}'::regclass, '${column}', 'public.${parent}'::regclass)`
    );
  }
  expect(ready).toContain("fk.convalidated AND NOT fk.condeferrable");
  expect(ready).toContain(
    "fk.conkey = ARRAY[src.attnum] AND fk.confkey = ARRAY[dst.attnum]"
  );
  expect(ready).toContain("t.tgisinternal AND t.tgenabled IN ('O', 'A')");
  expect(ready.replace(/\s+/g, " ")).toContain(
    "required.child NOT IN ( 'public.integration_credentials'::regclass, 'public.integration_sync_state'::regclass, 'public.integration_sync_runs'::regclass, 'public.spotify_playlist_updates'::regclass, 'public.spotify_playlist_snapshots'::regclass, 'public.spotify_playlist_additions'::regclass, 'public.watching_import_films'::regclass, 'public.fitness_routine_sets'::regclass, 'public.feed_update_comment_likes'::regclass, 'public.comment_likes'::regclass, 'public.recipe_ingredients'::regclass ) OR ( fk.confdeltype = 'c' AND EXISTS ("
  );
  expect(ready).toContain("t.tgrelid = required.parent");
  expect(ready).toContain("t.tgtype = 9");
  expect(ready).toContain("t.tgtype IN (5, 17)) = 2");
});

test("session and task state writes require mobile receipts and completion history", async () => {
  const ready = await Bun.file(
    new URL("./server/src/writer_db.rs", import.meta.url)
  ).text();
  const required = ready.split(") AS required(tbl, col)")[0];
  const columns = {
    api_idempotency_keys: [
      "user_id",
      "key",
      "request_hash",
      "status",
      "result",
      "created_at",
    ],
    task_completions: [
      "id",
      "user_id",
      "task_id",
      "content",
      "completed_at",
      "closed",
      "due_date",
      "due_time",
      "due_timezone",
      "due_string",
      "due_repeat",
      "next_due_date",
      "next_due_time",
      "parent_completion_id",
      "reset_subtask_ids",
      "source",
      "undone_at",
      "created_at",
    ],
  };
  for (const [table, fields] of Object.entries(columns)) {
    for (const field of fields) {
      expect(required).toContain(`('${table}', '${field}')`);
    }
  }
  expect(ready).toContain(
    "('api_idempotency_keys', 'result') OR NOT a.attnotnull"
  );
  const defaults = ready
    .split("a.atthasdef OR (required.tbl, required.col) NOT IN (")[1]
    ?.split("))")[0];
  for (const [table, field] of [
    ["api_idempotency_keys", "created_at"],
    ["reading_sessions", "version"],
    ["user_preferences", "id"],
    ["user_preferences", "preferences"],
    ["user_social_settings", "recipes_visibility"],
    ["user_social_settings", "watching_visibility"],
    ["task_completions", "id"],
    ["task_completions", "reset_subtask_ids"],
    ["task_sync_log", "changed_at"],
  ]) {
    expect(defaults).toContain(`('${table}', '${field}')`);
  }
  for (const source of [generate(), ready]) {
    expect(source.replace(/\s+/g, " ")).toContain(
      "('public.task_completions'::regclass, 'public.task_completions_pkey', ARRAY['id'], NULL)"
    );
  }
});

test("task writes require owner scope and sync triggers", async () => {
  const ready = await Bun.file(
    new URL("./server/src/writer_db.rs", import.meta.url)
  ).text();
  const required = ready.split(") AS required(tbl, col)")[0];
  for (const table of [
    "task_projects",
    "task_sections",
    "task_labels",
    "task_filters",
    "tasks",
    "task_changes",
    "task_sync_log",
    "integration_accounts",
    "todoist_links",
  ]) {
    expect(required).toContain(`('${table}', 'user_id')`);
  }
  expect(ready).toContain("('integration_accounts', 'provider_slug')");
  for (const table of ["task_projects", "task_labels", "task_filters"]) {
    for (const column of [
      "id",
      "name",
      "color",
      ...(table === "task_projects"
        ? [
            "parent_project_id",
            "description",
            "view_style",
            "child_order",
            "default_order",
            "is_inbox",
            "is_collapsed",
            "archived_at",
          ]
        : ["item_order"]),
      "is_favorite",
      "version",
      "created_at",
      "updated_at",
      "deleted_at",
    ]) {
      expect(required).toContain(`('${table}', '${column}')`);
    }
  }
  for (const table of [
    "task_projects",
    "task_sections",
    "task_labels",
    "task_filters",
  ]) {
    for (const event of ["insert", "update"]) {
      expect(ready).toContain(
        `('public.${table}'::regclass, 'task_sync_log_${event}', 'public.task_sync_log_rows()'::regprocedure)`
      );
    }
  }
  for (const source of [generate(), ready]) {
    const sql = source.replace(/\s+/g, " ");
    expect(sql).toContain(
      "('public.task_projects'::regclass, 'public.task_projects_pkey', ARRAY['id'], NULL)"
    );
    expect(sql).toContain(
      "('public.streak_days'::regclass, 'public.streak_days_pk', ARRAY['user_id','day'], NULL)"
    );
    expect(sql).toContain(
      "('public.task_changes'::regclass, 'public.task_changes_pkey', ARRAY['user_id'], NULL)"
    );
    expect(sql).toContain(
      "('public.task_sync_log'::regclass, 'public.task_sync_log_pk', ARRAY['user_id', 'xid', 'kind', 'key'], NULL)"
    );
  }
  expect(ready).toContain("('task_filters', 'query')");
  expect(ready).toContain("('tasks', 'labels')");
  for (const event of ["insert", "update"]) {
    expect(ready).toContain(
      `('public.tasks'::regclass, 'task_sync_log_${event}', 'public.task_sync_log_tasks()'::regprocedure)`
    );
  }
  for (const column of ["xid", "kind", "key", "changed_at"]) {
    expect(required).toContain(`('task_sync_log', '${column}')`);
  }
  expect(ready).toContain(
    "current_setting('session_replication_role') <> 'replica'"
  );
  expect(ready).toContain("t.tgnewtable = 'after_rows'");
  expect(ready).toContain("t.tgoldtable = 'before_rows'");
  expect(ready).not.toContain(
    "('public.task_completions'::regclass, 'task_sync_log_"
  );
  expect(ready).toContain("t.tgenabled IN ('O', 'A')");
  expect(ready).toContain(
    "t.tgtype = CASE t.tgname WHEN 'task_sync_log_insert' THEN 4 ELSE 16 END"
  );
  expect(ready).not.toContain(
    "('public.task_view_options'::regclass, 'task_sync_log_"
  );
  expect(ready).toContain("NOT p.prosecdef");
});

test("keeps group creation, grants and safety checks in one transaction", () => {
  const sql = generate();
  expect(sql).toStartWith("BEGIN;\n");
  expect(sql).toContain("CREATE ROLE kamille_api_writer NOLOGIN;");
  expect(sql).toContain("RAISE EXCEPTION");
  expect(sql).toEndWith("COMMIT;\n");
  expect(sql.match(/\bCOMMIT;/gi)).toHaveLength(1);
});

test("provisioning and readiness use the same narrow monitoring view check", async () => {
  const ready = await Bun.file(
    new URL("./server/src/writer_db.rs", import.meta.url)
  ).text();
  const monitoringCheck = (source: string) => {
    const check = source.match(
      /-- Only the original PUBLIC SELECT[\s\S]*?(?=OR CASE WHEN current_setting)/
    )?.[0];
    expect(check).toBeDefined();
    return check!
      .replaceAll("r.oid, c.oid", "c.oid")
      .replace(/\s+/g, " ")
      .trim();
  };
  const sql = monitoringCheck(generate());
  expect(monitoringCheck(ready)).toBe(sql);
  expect(sql).toContain(
    "c.relname IN ('pg_stat_statements', 'pg_stat_statements_info')"
  );
  expect(sql).toContain("d.deptype = 'e'");
  expect(sql).toContain("i.initprivs = c.relacl");
  expect(sql).toContain("x.extname = 'pg_stat_statements'");
  expect(sql).toContain("a.grantee = 0");
  expect(sql).toContain("cardinality(a.attacl) > 0");
});
