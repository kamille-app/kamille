import { describe, expect, it } from "vitest";
import { MUSE_CONNECTOR_PROMPT, MUSE_MCP_URL } from "./prompt";

describe("Muse connector prompt", () => {
  it("points Muse at the public endpoint and the secure credential flow", () => {
    expect(MUSE_MCP_URL).toBe(window.location.origin + "/mcp");
    expect(MUSE_CONNECTOR_PROMPT).toContain(MUSE_MCP_URL);
    expect(MUSE_CONNECTOR_PROMPT).toContain("Authorization: Bearer");
    expect(MUSE_CONNECTOR_PROMPT).toContain("whoami");
    expect(MUSE_CONNECTOR_PROMPT).toContain("get_workout");
    expect(MUSE_CONNECTOR_PROMPT).toContain("list_measurements");
    expect(MUSE_CONNECTOR_PROMPT).toContain("list_whoop_days");
    expect(MUSE_CONNECTOR_PROMPT).toContain("get_whoop_day");
    expect(MUSE_CONNECTOR_PROMPT).toContain("estimated calories burned");
    expect(MUSE_CONNECTOR_PROMPT).toContain("log_measurements");
    expect(MUSE_CONNECTOR_PROMPT).toContain("get_nutrition_summary");
    expect(MUSE_CONNECTOR_PROMPT).toContain("log_food_entry");
    expect(MUSE_CONNECTOR_PROMPT).toContain("update_food_entry");
    expect(MUSE_CONNECTOR_PROMPT).toContain("delete_food_entry");
    expect(MUSE_CONNECTOR_PROMPT).toContain("restore_food_entry");
    expect(MUSE_CONNECTOR_PROMPT).toContain("save_recipe_from_link");
    expect(MUSE_CONNECTOR_PROMPT).toContain("log_recipe");
    expect(MUSE_CONNECTOR_PROMPT).toContain("edit_recipe");
    expect(MUSE_CONNECTOR_PROMPT).toContain("secure credential flow");
  });
});
