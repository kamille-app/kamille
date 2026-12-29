import { describe, expect, it } from "vitest";
import {
  describeHistoryEntry,
  filterForEvent,
  formatActivityDue,
  HISTORY_FILTERS,
  type HistoryEntryLike,
  historyCsv,
  historySentenceText,
  parseHistoryFilters,
  todoistEventType,
} from "@/lib/tasks/history-events";

const TODAY = "2026-12-16";

function entry(overrides: Partial<HistoryEntryLike>): HistoryEntryLike {
  return {
    event: "task:completed",
    content: "Vacuum apartment",
    parentContent: null,
    change: null,
    project: { name: "Chores" },
    ...overrides,
  };
}

const say = (overrides: Partial<HistoryEntryLike>) =>
  historySentenceText(describeHistoryEntry(entry(overrides), TODAY));

describe("describeHistoryEntry", () => {
  it("words each task event like Todoist", () => {
    expect(say({ event: "task:added" })).toBe("You added Vacuum apartment");
    expect(say({ event: "task:completed" })).toBe(
      "You completed Vacuum apartment"
    );
    expect(say({ event: "task:uncompleted" })).toBe(
      "You uncompleted Vacuum apartment"
    );
    expect(say({ event: "task:deleted" })).toBe("You deleted Vacuum apartment");
    expect(say({ event: "task:moved" })).toBe(
      "You moved Vacuum apartment to Chores"
    );
    expect(say({ event: "task:updated" })).toBe("You updated Vacuum apartment");
  });

  it("says what an update changed", () => {
    expect(
      say({
        event: "task:updated",
        change: { kind: "renamed", from: "Vacuum" },
      })
    ).toBe("You renamed Vacuum to Vacuum apartment");
    expect(
      say({ event: "task:updated", change: { kind: "due", to: "2026-12-17" } })
    ).toBe("You changed the date of Vacuum apartment to Tomorrow");
    expect(
      say({ event: "task:updated", change: { kind: "due", to: null } })
    ).toBe("You removed the date of Vacuum apartment");
    const described = describeHistoryEntry(
      entry({
        event: "task:updated",
        change: { kind: "description", to: "Under the bed too", added: true },
      }),
      TODAY
    );
    expect(historySentenceText(described)).toBe(
      "You added a description to Vacuum apartment"
    );
    expect(described.note).toBe("Under the bed too");
    expect(
      say({
        event: "task:updated",
        change: { kind: "description", to: "Rugs", added: false },
      })
    ).toBe("You changed the description of Vacuum apartment");
  });

  it("puts a comment's text under the task it's on", () => {
    const comment = describeHistoryEntry(
      entry({
        event: "comment:added",
        content: "Bought new bags",
        parentContent: "Vacuum apartment",
      }),
      TODAY
    );
    expect(historySentenceText(comment)).toBe(
      "You commented on Vacuum apartment"
    );
    expect(comment.note).toBe("Bought new bags");
    expect(
      say({ event: "comment:deleted", content: "", parentContent: null })
    ).toBe("You deleted a comment on a task");
  });

  it("words project and section events", () => {
    expect(say({ event: "project:added", content: "Chores" })).toBe(
      "You added project Chores"
    );
    expect(say({ event: "project:archived", content: "Chores" })).toBe(
      "You archived project Chores"
    );
    expect(say({ event: "project:shared", content: "Family" })).toBe(
      "You joined project Family"
    );
    expect(
      say({
        event: "project:updated",
        content: "Home",
        change: { kind: "renamed", from: "Chores" },
      })
    ).toBe("You renamed project Chores to Home");
    expect(say({ event: "section:added", content: "Weekly" })).toBe(
      "You added section Weekly"
    );
  });
});

describe("filters", () => {
  it("map to Todoist's raw event types", () => {
    expect(todoistEventType("task:completed")).toBe("item:completed");
    expect(todoistEventType("task:moved")).toBe("item:moved");
    expect(todoistEventType("comment:added")).toBe("note:added");
    expect(todoistEventType("project:renamed")).toBe("project:updated");
    expect(todoistEventType("project:joined")).toBe("project:shared");
  });

  it("read from the query and match events back", () => {
    expect(
      parseHistoryFilters("task:added,nope,task:added,comment:added")
    ).toEqual(["task:added", "comment:added"]);
    expect(parseHistoryFilters(undefined)).toEqual([]);
    expect(filterForEvent("project:updated")).toBe("project:renamed");
    expect(filterForEvent("project:shared")).toBe("project:joined");
    expect(filterForEvent("task:moved")).toBe("task:moved");
    expect(filterForEvent("section:added")).toBeNull();
    expect(HISTORY_FILTERS).toHaveLength(14);
  });
});

describe("formatActivityDue", () => {
  it("reads a date, a floating time and a UTC time", () => {
    expect(formatActivityDue("2026-12-16", TODAY)).toBe("Today");
    expect(formatActivityDue("2026-12-17T15:30:00", TODAY)).toBe(
      "Tomorrow 3:30 PM"
    );
    const utc = new Date(2026, 11, 20, 9, 0).toISOString();
    expect(formatActivityDue(utc, TODAY)).toBe("Sunday 9 AM");
    expect(formatActivityDue("someday", TODAY)).toBe("someday");
  });
});

describe("historyCsv", () => {
  it("writes each row's sentence, quotes what needs it and defuses formulas", () => {
    expect(
      historyCsv(
        [
          {
            ...entry({ content: 'Call "Mum", then shop' }),
            at: "2026-12-16T12:00:00.000Z",
            via: "Kamille",
          },
          {
            ...entry({
              event: "comment:added",
              content: "=SUM(A1)",
              parentContent: "Budget",
              project: null,
            }),
            at: "2026-12-15T12:00:00.000Z",
            via: null,
          },
        ],
        TODAY
      )
    ).toBe(
      'Date,Action,What,Project,Via\r\n2026-12-16T12:00:00.000Z,"You completed Call ""Mum"", then shop",,Chores,Kamille\r\n2026-12-15T12:00:00.000Z,You commented on Budget,\'=SUM(A1),,\r\n'
    );
  });
});
