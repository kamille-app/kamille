import { apiOrigin } from "@/lib/http/api";
// Connector credentials belong to the instance that issued them.
export const MUSE_MCP_URL =
  typeof window === "undefined"
    ? "/mcp"
    : (apiOrigin || window.location.origin) + "/mcp";

export const MUSE_CONNECTOR_PROMPT = `Build a custom connector to Kamille. Its MCP server is ${MUSE_MCP_URL}, an endpoint that speaks Streamable HTTP. It takes my token as an Authorization: Bearer header. Connect with the official MCP SDK, call whoami first, then test get_feed, list_workouts, fitness_summary, list_measurements, list_whoop_days, get_whoop_day, and get_nutrition_summary. list_whoop_days includes Whoop's estimated calories burned. Use an id from list_workouts with get_workout to read one workout, including its sets. Do not call log_activity, log_measurements, log_food_entry, log_quick_add, log_water, set_nutrition_day_status, update_food_entry, delete_food_entry, restore_food_entry, save_recipe_from_link, save_recipe, edit_recipe, or log_recipe until I ask. Save the integration as a reusable skill. Ask me for the token through the secure credential flow.`;
