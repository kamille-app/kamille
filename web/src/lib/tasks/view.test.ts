import { describe, expect, it } from "vitest";
import type { TaskItem } from "@/lib/tasks/types";
import {
  addDays,
  buildTaskTree,
  dueTone,
  formatDay,
  formatDue,
  groupByDueDate,
  isOverdue,
  localTime,
} from "@/lib/tasks/view";

function task(overrides: Partial<TaskItem>): TaskItem {
  return {
    id: "t",
    projectId: "p",
    sectionId: null,
    parentTaskId: null,
    content: "Task",
    description: "",
    priority: 1,
    labels: [],
    due: null,
    deadline: null,
    duration: null,
    childOrder: 1,
    dayOrder: -1,
    isCollapsed: false,
    isUncompletable: false,
    checked: false,
    completedAt: null,
    createdAt: "2026-12-01T00:00:00.000Z",
    updatedAt: "2026-12-01T00:00:00.000Z",
    version: 1,
    subtasks: { total: 0, done: 0 },
    commentCount: 0,
    ...overrides,
  };
}

function due(date: string, time: string | null = null): TaskItem["due"] {
  return {
    date,
    time,
    timezone: null,
    string: date,
    isRecurring: false,
    lang: "en",
  };
}

describe("buildTaskTree", () => {
  it("nests subtasks in order and keeps orphans at the top", () => {
    const tree = buildTaskTree([
      task({ id: "b", childOrder: 2 }),
      task({ id: "a", childOrder: 1 }),
      task({ id: "a2", parentTaskId: "a", childOrder: 2 }),
      task({ id: "a1", parentTaskId: "a", childOrder: 1 }),
      task({ id: "orphan", parentTaskId: "missing", childOrder: 3 }),
    ]);
    expect(tree.map((node) => node.task.id)).toEqual(["a", "b", "orphan"]);
    expect(tree[0].children.map((node) => node.task.id)).toEqual(["a1", "a2"]);
  });
});

describe("formatting", () => {
  it("names nearby days and formats times", () => {
    const today = "2026-12-13";
    expect(formatDay("2026-12-13", today)).toBe("Today");
    expect(formatDay("2026-12-14", today)).toBe("Tomorrow");
    expect(formatDay("2026-12-12", today)).toBe("Yesterday");
    expect(formatDay("2026-12-16", today)).toBe("Wednesday");
    expect(formatDay("2026-12-25", today)).toBe("Dec 25");
    expect(formatDay("2027-01-25", today)).toBe("Jan 25, 2027");
    expect(formatDue(due("2026-12-13", "09:30")!, today)).toBe("Today 9:30 AM");
    expect(formatDue(due("2026-12-14", "18:00")!, today)).toBe("Tomorrow 6 PM");
  });

  it("marks open past-due tasks as overdue", () => {
    expect(isOverdue(task({ due: due("2026-12-10") }), "2026-12-13")).toBe(
      true
    );
    expect(
      isOverdue(task({ due: due("2026-12-10"), checked: true }), "2026-12-13")
    ).toBe(false);
    expect(isOverdue(task({ due: due("2026-12-13") }), "2026-12-13")).toBe(
      false
    );
  });

  it("colors a due date by how soon it is, like Todoist", () => {
    const today = "2026-12-13";
    const at = (date: string, time: string | null = null) => ({ date, time });
    expect(dueTone(at("2026-12-12"), today)).toBe("overdue");
    expect(dueTone(at("2026-12-13"), today)).toBe("today");
    expect(dueTone(at("2026-12-14"), today)).toBe("tomorrow");
    expect(dueTone(at("2026-12-15"), today)).toBe("week");
    expect(dueTone(at("2026-12-19"), today)).toBe("week");
    expect(dueTone(at("2026-12-20"), today)).toBe("later");
    // A time earlier today has passed: red, though it stays in Today.
    expect(dueTone(at(today, "09:30"), today, "10:00")).toBe("overdue");
    expect(dueTone(at(today, "09:30:00"), today, "10:00")).toBe("overdue");
    expect(dueTone(at(today, "21:00"), today, "10:00")).toBe("today");
    expect(dueTone(at(today, "09:30"), today)).toBe("today");
  });

  it("reads the local time as HH:MM", () => {
    expect(localTime(new Date(2026, 11, 13, 7, 5))).toBe("07:05");
  });

  it("adds days across a month end", () => {
    expect(addDays("2026-12-31", 1)).toBe("2027-01-01");
  });
});

describe("groupByDueDate", () => {
  it("groups in date order and skips undated tasks", () => {
    const groups = groupByDueDate([
      task({ id: "late", due: due("2026-12-20") }),
      task({ id: "none" }),
      task({ id: "soon", due: due("2026-12-15") }),
      task({ id: "soon2", due: due("2026-12-15") }),
    ]);
    expect(groups.map((group) => group.date)).toEqual([
      "2026-12-15",
      "2026-12-20",
    ]);
    expect(groups[0].tasks.map((item) => item.id)).toEqual(["soon", "soon2"]);
  });
});
