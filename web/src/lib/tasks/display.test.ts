import { describe, expect, it } from "vitest";
import {
  changedDisplayCount,
  DEFAULT_TASK_DISPLAY,
  displayChoices,
  displayViewKey,
  effectiveDisplay,
  filterTasks,
  flattenTaskTree,
  groupAddDefaults,
  groupTaskTree,
  parseDisplayViewKey,
  projectOrder,
  sortTaskTree,
} from "@/lib/tasks/display";
import type { TaskItem, TaskLabel, TaskProject } from "@/lib/tasks/types";
import { buildTaskTree } from "@/lib/tasks/view";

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
    createdAt: "2026-12-01T12:00:00.000Z",
    updatedAt: "2026-12-01T12:00:00.000Z",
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

function project(overrides: Partial<TaskProject>): TaskProject {
  return {
    id: "p",
    parentProjectId: null,
    name: "Project",
    description: "",
    color: "charcoal",
    viewStyle: "list",
    childOrder: 1,
    defaultOrder: 0,
    isInbox: false,
    isFavorite: false,
    isCollapsed: false,
    isArchived: false,
    openTaskCount: 0,
    createdAt: "2026-12-01T00:00:00.000Z",
    updatedAt: "2026-12-01T00:00:00.000Z",
    version: 1,
    ...overrides,
  };
}

function label(name: string, itemOrder: number): TaskLabel {
  return {
    id: name,
    name,
    color: "charcoal",
    itemOrder,
    isFavorite: false,
    version: 1,
  } as TaskLabel;
}

const ids = (items: TaskItem[]) => items.map((item) => item.id);
const context = { projectOrder: new Map<string, number>() };

describe("view keys", () => {
  it("round-trips every kind of view", () => {
    expect(displayViewKey({ kind: "today" })).toBe("today");
    expect(displayViewKey({ kind: "project", projectId: "a1" })).toBe(
      "project:a1"
    );
    expect(displayViewKey({ kind: "label", label: "home:work" })).toBe(
      "label:home:work"
    );
    expect(parseDisplayViewKey("label:home:work")).toEqual({
      kind: "label",
      name: "home:work",
    });
    expect(parseDisplayViewKey("filter:f1")).toEqual({
      kind: "filter",
      id: "f1",
    });
    expect(parseDisplayViewKey("history")).toBeNull();
    expect(parseDisplayViewKey("project:")).toBeNull();
  });
});

describe("choices", () => {
  it("keeps Upcoming by day and leaves project grouping out of a project", () => {
    expect(displayChoices("upcoming").groupings).toEqual([]);
    expect(displayChoices("project").groupings).not.toContain("project");
    expect(displayChoices("today").groupings).toContain("project");
    expect(displayChoices("today").completed).toBe(false);
  });

  it("drops a stored choice the view doesn't offer", () => {
    const display = {
      ...DEFAULT_TASK_DISPLAY,
      groupedBy: "project" as const,
      sortedBy: "project" as const,
      showCompleted: true,
    };
    expect(effectiveDisplay(display, "inbox")).toMatchObject({
      groupedBy: null,
      sortedBy: null,
      showCompleted: true,
    });
    expect(effectiveDisplay(display, "today").showCompleted).toBe(false);
  });

  it("counts the choices that differ from the defaults", () => {
    expect(changedDisplayCount(DEFAULT_TASK_DISPLAY)).toBe(0);
    expect(
      changedDisplayCount({
        ...DEFAULT_TASK_DISPLAY,
        groupedBy: "priority",
        label: "home",
      })
    ).toBe(2);
  });
});

describe("filterTasks", () => {
  const items = [
    task({ id: "a", priority: 4, labels: ["Home"] }),
    task({ id: "b", priority: 1, labels: ["home"] }),
    task({ id: "c", priority: 4 }),
  ];

  it("keeps tasks with the priority and the label, in any case", () => {
    expect(ids(filterTasks(items, { priority: 4, label: null }))).toEqual([
      "a",
      "c",
    ]);
    expect(ids(filterTasks(items, { priority: null, label: "HOME" }))).toEqual([
      "a",
      "b",
    ]);
    expect(ids(filterTasks(items, { priority: 4, label: "home" }))).toEqual([
      "a",
    ]);
  });
});

describe("sortTaskTree", () => {
  it("leaves the view's order alone with no sorting", () => {
    const nodes = buildTaskTree([task({ id: "a" }), task({ id: "b" })]);
    expect(sortTaskTree(nodes, DEFAULT_TASK_DISPLAY, context)).toBe(nodes);
  });

  it("sorts by name, keeping subtasks under their parent", () => {
    const nodes = buildTaskTree(
      [
        task({ id: "p", content: "beta", childOrder: 1 }),
        task({ id: "a", content: "Alpha", childOrder: 2 }),
        task({ id: "c2", content: "z", parentTaskId: "p", childOrder: 1 }),
        task({ id: "c1", content: "y", parentTaskId: "p", childOrder: 2 }),
      ],
      { keepOrder: true }
    );
    const sorted = sortTaskTree(
      nodes,
      { sortedBy: "alphabetically", sortOrder: null },
      context
    );
    expect(ids(flattenTaskTree(sorted))).toEqual(["a", "p", "c1", "c2"]);
  });

  it("puts P1 first by default and P4 first when ascending", () => {
    const nodes = buildTaskTree(
      [
        task({ id: "low", priority: 1, childOrder: 1 }),
        task({ id: "high", priority: 4, childOrder: 2 }),
      ],
      { keepOrder: true }
    );
    expect(
      ids(
        flattenTaskTree(
          sortTaskTree(
            nodes,
            { sortedBy: "priority", sortOrder: null },
            context
          )
        )
      )
    ).toEqual(["high", "low"]);
    expect(
      ids(
        flattenTaskTree(
          sortTaskTree(
            nodes,
            { sortedBy: "priority", sortOrder: "asc" },
            context
          )
        )
      )
    ).toEqual(["low", "high"]);
  });

  it("puts undated tasks last, all-day before timed, and keeps ties", () => {
    const nodes = buildTaskTree(
      [
        task({ id: "none", childOrder: 1 }),
        task({ id: "timed", due: due("2026-12-17", "09:00"), childOrder: 2 }),
        task({ id: "allday", due: due("2026-12-17"), childOrder: 3 }),
        task({ id: "early", due: due("2026-12-16"), childOrder: 4 }),
        task({ id: "allday2", due: due("2026-12-17"), childOrder: 5 }),
      ],
      { keepOrder: true }
    );
    const sorted = sortTaskTree(
      nodes,
      { sortedBy: "due_date", sortOrder: null },
      context
    );
    expect(ids(flattenTaskTree(sorted))).toEqual([
      "early",
      "allday",
      "allday2",
      "timed",
      "none",
    ]);
  });

  it("sorts by project in sidebar order", () => {
    const projects = [
      project({ id: "b", childOrder: 2 }),
      project({ id: "a", childOrder: 1 }),
      project({ id: "a1", parentProjectId: "a", childOrder: 1 }),
      project({ id: "inbox", isInbox: true, childOrder: 9 }),
    ];
    const order = projectOrder(projects);
    expect([...order.keys()]).toEqual(["inbox", "a", "a1", "b"]);
    const nodes = buildTaskTree(
      [
        task({ id: "t1", projectId: "b", childOrder: 1 }),
        task({ id: "t2", projectId: "a1", childOrder: 2 }),
        task({ id: "t3", projectId: "inbox", childOrder: 3 }),
      ],
      { keepOrder: true }
    );
    const sorted = sortTaskTree(
      nodes,
      { sortedBy: "project", sortOrder: null },
      { projectOrder: order }
    );
    expect(ids(flattenTaskTree(sorted))).toEqual(["t3", "t2", "t1"]);
  });
});

describe("groupTaskTree", () => {
  const today = "2026-12-17";
  const options = {
    today,
    projects: [
      project({ id: "work", name: "Work", childOrder: 2 }),
      project({ id: "home", name: "Home", childOrder: 1 }),
    ],
    labels: [label("errand", 2), label("call", 1)],
    context: {
      projectOrder: projectOrder([
        project({ id: "work", childOrder: 2 }),
        project({ id: "home", childOrder: 1 }),
      ]),
    },
  };

  it("groups by date from overdue to later, undated last", () => {
    const nodes = buildTaskTree(
      [
        task({ id: "none" }),
        task({ id: "later", due: due("2027-01-05") }),
        task({ id: "late", due: due("2026-12-10") }),
        task({ id: "now", due: due(today) }),
      ],
      { keepOrder: true }
    );
    const groups = groupTaskTree(nodes, "due_date", options);
    expect(groups.map((g) => g.title)).toEqual([
      "Overdue",
      "Today",
      "Jan 5, 2027",
      "No date",
    ]);
    expect(groups[0]?.tone).toBe("destructive");
  });

  it("groups by priority from P1 down", () => {
    const nodes = buildTaskTree(
      [task({ id: "a", priority: 1 }), task({ id: "b", priority: 4 })],
      { keepOrder: true }
    );
    expect(
      groupTaskTree(nodes, "priority", options).map((g) => g.title)
    ).toEqual(["Priority 1", "Priority 4"]);
  });

  it("groups by project in sidebar order", () => {
    const nodes = buildTaskTree(
      [
        task({ id: "a", projectId: "work" }),
        task({ id: "b", projectId: "home" }),
      ],
      { keepOrder: true }
    );
    expect(
      groupTaskTree(nodes, "project", options).map((g) => g.title)
    ).toEqual(["Home", "Work"]);
  });

  it("shows a task under each of its labels, in label order", () => {
    const nodes = buildTaskTree(
      [
        task({ id: "both", labels: ["errand", "call"] }),
        task({ id: "bare" }),
        task({ id: "new", labels: ["zeta"] }),
      ],
      { keepOrder: true }
    );
    const groups = groupTaskTree(nodes, "label", options);
    expect(groups.map((g) => g.title)).toEqual([
      "call",
      "errand",
      "zeta",
      "No label",
    ]);
    expect(groups[0]?.nodes.map((n) => n.task.id)).toEqual(["both"]);
  });

  it("keeps subtasks with their parent", () => {
    const nodes = buildTaskTree(
      [
        task({ id: "p", priority: 4 }),
        task({ id: "c", priority: 1, parentTaskId: "p" }),
      ],
      { keepOrder: true }
    );
    const groups = groupTaskTree(nodes, "priority", options);
    expect(groups).toHaveLength(1);
    expect(ids(flattenTaskTree(groups[0]?.nodes ?? []))).toEqual(["p", "c"]);
  });
});

describe("groupAddDefaults", () => {
  it("starts a task in the group's project, priority, label or day", () => {
    expect(
      groupAddDefaults({ key: "project:abc", title: "Work" }, "project")
    ).toEqual({ projectId: "abc" });
    expect(
      groupAddDefaults({ key: "priority:4", title: "Priority 1" }, "priority")
    ).toEqual({ priority: 4 });
    expect(
      groupAddDefaults({ key: "label:bills", title: "Bills" }, "label")
    ).toEqual({ label: "Bills" });
    expect(
      groupAddDefaults({ key: "day:2026-12-21", title: "Dec 21" }, "due_date")
    ).toEqual({ dueDate: "2026-12-21" });
  });

  it("adds nothing of its own for other groups, and nothing under Overdue", () => {
    expect(
      groupAddDefaults({ key: "label:", title: "No label" }, "label")
    ).toEqual({});
    expect(
      groupAddDefaults({ key: "day:2026-12-21", title: "Dec 21" }, "deadline")
    ).toEqual({});
    expect(
      groupAddDefaults({ key: "none", title: "No date" }, "due_date")
    ).toEqual({});
    expect(
      groupAddDefaults({ key: "overdue", title: "Overdue" }, "due_date")
    ).toBeNull();
  });
});
