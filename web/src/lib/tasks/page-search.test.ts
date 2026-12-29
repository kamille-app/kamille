import { isRedirect } from "@tanstack/react-router";
import { describe, expect, it } from "vitest";

import { Route as OldTasksRoute } from "@/routes/dashboard/tasks/index";
import {
  PRODUCTIVITY_PATH,
  compactSearch,
  parseProductivityTab,
  toTaskView,
  toTasksSearch,
  validateProductivitySearch,
} from "./page-search";

const PROJECT = "0b7c1d1e-6a52-4c9f-9a4b-3e1f8f0e2a11";
const TASK = "11111111-1111-4111-8111-111111111111";

describe("Productivity search", () => {
  it("keeps Tasks as the default tab and drops anything unknown", () => {
    expect(parseProductivityTab("github")).toBe("github");
    expect(parseProductivityTab("tasks")).toBe("tasks");
    expect(parseProductivityTab("admin")).toBe("tasks");
    expect(
      compactSearch(
        validateProductivitySearch({
          tab: "github",
          view: "project",
          projectId: PROJECT,
          task: "not-a-uuid",
        })
      )
    ).toEqual({ tab: "github", view: "project", projectId: PROJECT });
    expect(compactSearch(validateProductivitySearch({ tab: "tasks" }))).toEqual(
      {}
    );
  });

  it("round-trips a task view through the address", () => {
    for (const view of [
      { kind: "today" },
      { kind: "inbox" },
      { kind: "history" },
      { kind: "karma" },
      { kind: "project", projectId: PROJECT },
      { kind: "label", label: "home" },
    ] as const) {
      expect(toTaskView(toTasksSearch(view))).toEqual(view);
    }
  });
});

describe("the old Tasks address", () => {
  function redirectFor(search: Record<string, unknown>) {
    const options = OldTasksRoute.options as unknown as {
      validateSearch: (
        input: Record<string, unknown>
      ) => Record<string, unknown>;
      beforeLoad: (input: { search: Record<string, unknown> }) => unknown;
    };
    try {
      options.beforeLoad({ search: options.validateSearch(search) });
    } catch (error) {
      expect(isRedirect(error)).toBe(true);
      return (
        error as { options: { to: string; search: unknown; replace: boolean } }
      ).options;
    }
    throw new Error("No redirect");
  }

  it("sends a bookmark to Productivity with the same view and task", () => {
    expect(
      redirectFor({ view: "project", projectId: PROJECT, task: TASK })
    ).toEqual(
      expect.objectContaining({
        to: PRODUCTIVITY_PATH,
        search: { view: "project", projectId: PROJECT, task: TASK },
        replace: true,
      })
    );
    expect(redirectFor({})).toEqual(
      expect.objectContaining({ to: "/dashboard/productivity", search: {} })
    );
  });
});
