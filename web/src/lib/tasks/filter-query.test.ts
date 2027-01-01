import { describe, expect, it } from "vitest";
import { expectLinearTime, SPEED_TEST_TIMEOUT } from "@/test/growth";
import {
  type FilterContext,
  type FilterTask,
  filterQueryError,
  nameMatcher,
  parseFilterDate,
  parseFilterQuery,
  runFilterQuery,
} from "@/lib/tasks/filter-query";

type Task = FilterTask & { id: string; childOrder: number };

let next = 0;
function task(overrides: Partial<Task>): Task {
  next += 1;
  return {
    id: `t${next}`,
    projectId: "inbox",
    sectionId: null,
    parentTaskId: null,
    content: "Task",
    priority: 1,
    labels: [],
    due: null,
    deadline: null,
    createdAt: "2026-12-01T12:00:00.000Z",
    childOrder: next,
    ...overrides,
  };
}

const context: FilterContext = {
  today: "2026-12-16",
  projects: [
    { id: "inbox", name: "Inbox", parentProjectId: null },
    { id: "work", name: "Work 😎", parentProjectId: null },
    { id: "code", name: "Code", parentProjectId: "work" },
    { id: "life", name: "Life", parentProjectId: null },
  ],
  sections: [{ id: "s1", name: "Errands" }],
};

const due = (date: string, extra: Partial<NonNullable<Task["due"]>> = {}) => ({
  date,
  time: null,
  isRecurring: false,
  ...extra,
});

function ids(query: string, tasks: Task[]): string[][] {
  return runFilterQuery(query, tasks, context).map((group) =>
    group.tasks.map((t) => t.id)
  );
}

describe("parseFilterQuery", () => {
  it("splits lists on commas and keeps each one's text as its title", () => {
    expect(
      parseFilterQuery("today | overdue, #Life").map((g) => g.title)
    ).toEqual(["today | overdue", "#Life"]);
  });

  it("names a term it doesn't understand", () => {
    expect(filterQueryError("today | banana")).toBe(
      'Kamille doesn\'t understand "banana" yet.'
    );
  });

  it("reports unbalanced parentheses and dangling operators", () => {
    expect(filterQueryError("(today | overdue")).toBe(
      "A parenthesis isn't closed."
    );
    expect(filterQueryError("today |")).toBe(
      "The query ends where a term was expected."
    );
    expect(filterQueryError("today)")).toBe(
      "There's a closing parenthesis without an opening one."
    );
    expect(filterQueryError("")).toBe("Write a query, like today | overdue.");
  });

  it("takes at most 32 lists and 100 terms", () => {
    const lists = (count: number) => Array(count).fill("p4").join(",");
    const terms = (count: number) => Array(count).fill("p4").join("|");
    expect(parseFilterQuery(lists(32))).toHaveLength(32);
    expect(filterQueryError(lists(33))).toBe(
      "A query can have at most 32 lists."
    );
    expect(filterQueryError(`${lists(31)}, @a\\,b`)).toBeNull();
    expect(filterQueryError(terms(100))).toBeNull();
    expect(filterQueryError(terms(101))).toBe(
      "A query can have at most 100 terms."
    );
    expect(filterQueryError(`${terms(50)}, ${terms(51)}`)).toBe(
      "A query can have at most 100 terms."
    );
  });

  it("reads common Todoist filter queries", () => {
    for (const query of [
      "#Inbox",
      "#Team1 | #Team2 | #Team3 | #Team4 | #Team5A | #Team6 | #Team7",
      "assigned to: me",
      "assigned to: others",
      "priority 1",
      "priority 2",
      "priority 3",
      "priority 4",
      "view all",
      "no date",
    ]) {
      expect(filterQueryError(query), query).toBeNull();
    }
  });
});

describe("runFilterQuery", () => {
  it("matches projects by name, without case, and with sub-projects on ##", () => {
    const tasks = [
      task({ id: "a", projectId: "inbox" }),
      task({ id: "b", projectId: "work" }),
      task({ id: "c", projectId: "code" }),
    ];
    expect(ids("#inbox", tasks)).toEqual([["a"]]);
    expect(ids("#Work 😎", tasks)).toEqual([["b"]]);
    expect(ids("##Work*", tasks)).toEqual([["b", "c"]]);
    expect(ids("#Nope | #Missing", tasks)).toEqual([[]]);
  });

  it("maps p1 to Todoist's most urgent priority", () => {
    const tasks = [
      task({ id: "urgent", priority: 4 }),
      task({ id: "normal", priority: 1 }),
    ];
    expect(ids("priority 1", tasks)).toEqual([["urgent"]]);
    expect(ids("p4", tasks)).toEqual([["normal"]]);
    expect(ids("no priority", tasks)).toEqual([["normal"]]);
  });

  it("handles dates", () => {
    const tasks = [
      task({ id: "late", due: due("2026-12-10") }),
      task({ id: "now", due: due("2026-12-16", { time: "09:00" }) }),
      task({ id: "soon", due: due("2026-12-20", { isRecurring: true }) }),
      task({ id: "none" }),
    ];
    expect(ids("today | overdue", tasks)).toEqual([["late", "now"]]);
    expect(ids("no date", tasks)).toEqual([["none"]]);
    expect(ids("!no date", tasks)).toEqual([["late", "now", "soon"]]);
    expect(ids("7 days", tasks)).toEqual([["now", "soon"]]);
    expect(ids("due before: Dec 20", tasks)).toEqual([["late", "now"]]);
    expect(ids("date after: today", tasks)).toEqual([["soon"]]);
    expect(ids("recurring", tasks)).toEqual([["soon"]]);
    expect(ids("no time", tasks)).toEqual([["late", "soon"]]);
    expect(ids("2026-12-20", tasks)).toEqual([["soon"]]);
  });

  it("combines with & before |, and with parentheses", () => {
    const tasks = [
      task({ id: "a", priority: 4, labels: ["home"] }),
      task({ id: "b", priority: 1, labels: ["home"] }),
      task({ id: "c", priority: 4 }),
    ];
    expect(ids("p1 & @home | p4", tasks)).toEqual([["a", "b"]]);
    expect(ids("p1 & (@home | p4)", tasks)).toEqual([["a"]]);
    expect(ids("!@home", tasks)).toEqual([["c"]]);
    expect(ids("no labels", tasks)).toEqual([["c"]]);
  });

  it("finds sections, words and subtasks", () => {
    const tasks = [
      task({ id: "a", sectionId: "s1", content: "Buy milk" }),
      task({ id: "b", parentTaskId: "a", content: "Oat milk" }),
    ];
    expect(ids("/errands", tasks)).toEqual([["a"]]);
    expect(ids("search: milk", tasks)).toEqual([["a", "b"]]);
    expect(ids("subtask", tasks)).toEqual([["b"]]);
  });

  it("matches nothing for assignees, since Kamille tasks have none", () => {
    const tasks = [task({ id: "a" })];
    expect(ids("assigned to: me", tasks)).toEqual([[]]);
    expect(ids("assigned to: others", tasks)).toEqual([[]]);
    expect(ids("view all", tasks)).toEqual([["a"]]);
  });

  it("orders by priority, then due date and time, undated last", () => {
    const tasks = [
      task({ id: "plain" }),
      task({ id: "later", due: due("2026-12-18") }),
      task({ id: "sooner", due: due("2026-12-17", { time: "10:00" }) }),
      task({ id: "sooner-all-day", due: due("2026-12-17") }),
      task({ id: "urgent", priority: 4 }),
    ];
    expect(ids("view all", tasks)).toEqual([
      ["urgent", "sooner", "sooner-all-day", "later", "plain"],
    ]);
  });

  it("takes escaped characters literally", () => {
    const tasks = [task({ id: "a", labels: ["rock&roll"] })];
    expect(ids("@rock\\&roll", tasks)).toEqual([["a"]]);
  });
});

describe("parseFilterDate", () => {
  it("reads the forms Todoist accepts", () => {
    expect(parseFilterDate("today", "2026-12-16")).toBe("2026-12-16");
    expect(parseFilterDate("Jan 3", "2026-12-16")).toBe("2027-01-03");
    expect(parseFilterDate("3 January", "2026-12-16")).toBe("2027-01-03");
    expect(parseFilterDate("Dec 20", "2026-12-16")).toBe("2026-12-20");
    expect(parseFilterDate("12/20", "2026-12-16")).toBe("2026-12-20");
    expect(parseFilterDate("friday", "2026-12-16")).toBe("2026-12-18");
    expect(parseFilterDate("wednesday", "2026-12-16")).toBe("2026-12-16");
    expect(parseFilterDate("next wednesday", "2026-12-16")).toBe("2026-12-23");
    expect(parseFilterDate("2026-02-30", "2026-12-16")).toBeNull();
    expect(parseFilterDate("banana", "2026-12-16")).toBeNull();
  });
});

describe("nameMatcher", () => {
  const match = (pattern: string, name: string) => nameMatcher(pattern)(name);

  it("matches the start, the end, the middle and several pieces", () => {
    expect(match("work*", "Work stuff")).toBe(true);
    expect(match("work*", "Homework")).toBe(false);
    expect(match("*work", "Homework")).toBe(true);
    expect(match("*work", "Work stuff")).toBe(false);
    expect(match("*or*", "Work")).toBe(true);
    expect(match("*or*", "Life")).toBe(false);
    expect(match("h*m*w*k", "Homework")).toBe(true);
    expect(match("h*w*m*k", "Homework")).toBe(false);
    expect(match("a**b", "ab")).toBe(true);
    expect(match("a**b", "axyb")).toBe(true);
    expect(match("**", "anything")).toBe(true);
    expect(match("*", "")).toBe(true);
    expect(match("*", "Anything at all")).toBe(true);
  });

  it("matches whole names when there is no star", () => {
    expect(match("work", "Work")).toBe(true);
    expect(match("work", "Work stuff")).toBe(false);
    expect(match("work", "Homework")).toBe(false);
  });

  it("doesn't let the start and the end overlap", () => {
    expect(match("aba*aba", "aba")).toBe(false);
    expect(match("aba*aba", "ababa")).toBe(false);
    expect(match("aba*aba", "abaaba")).toBe(true);
    expect(match("a*a", "a")).toBe(false);
    expect(match("a*a", "aa")).toBe(true);
    expect(match("ab*b*ba", "aba")).toBe(false);
    expect(match("ab*b*ba", "abbba")).toBe(true);
  });

  it("takes regex characters literally", () => {
    expect(match("a.c*", "a.c d")).toBe(true);
    expect(match("a.c*", "abc d")).toBe(false);
    expect(match("(x)*[y]", "(x) and [y]")).toBe(true);
    expect(match("*$^+?|\\*", "a $^+?|\\ b")).toBe(true);
    expect(match("a+", "aa")).toBe(false);
  });

  it("ignores case and extra whitespace", () => {
    expect(match("  WORK   stuff* ", "work stuff here")).toBe(true);
    expect(match("work stuff*", "  Work\t\n Stuff  here ")).toBe(true);
    expect(match("*  here", "Work\nhere")).toBe(true);
  });

  it("matches text in any script, and emoji", () => {
    expect(match("дом*", "Домашние дела")).toBe(true);
    expect(match("*дела", "ДОМАШНИЕ ДЕЛА")).toBe(true);
    expect(match("仕事*", "仕事のこと")).toBe(true);
    expect(match("*😎", "Work 😎")).toBe(true);
    expect(match("*😎*", "Work")).toBe(false);
  });

  it("agrees with the RegExp it replaced", () => {
    // The old matcher: fine on short names, slow on long ones.
    const normal = (text: string) =>
      text.trim().toLowerCase().replace(/\s+/g, " ");
    const oldMatch = (pattern: string, name: string) => {
      const wanted = normal(pattern);
      if (!wanted.includes("*")) return normal(name) === wanted;
      const regex = new RegExp(
        `^${wanted
          .split("*")
          .map((part) => part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"))
          .join(".*")}$`,
        "u"
      );
      return regex.test(normal(name));
    };

    let seed = 20261216;
    const random = () => {
      seed = (seed * 1103515245 + 12345) % 2147483648;
      return seed / 2147483648;
    };
    const pick = (letters: string[], most: number) =>
      Array.from(
        { length: Math.floor(random() * (most + 1)) },
        () => letters[Math.floor(random() * letters.length)]
      ).join("");
    const letters = ["a", "b", "A", " ", ".", "я", "😎"];

    let matched = 0;
    for (let round = 0; round < 20000; round++) {
      const pattern = pick([...letters, "*", "*"], 7);
      const name = pick(letters, 8);
      const expected = oldMatch(pattern, name);
      expect(match(pattern, name), `${pattern} / ${name}`).toBe(expected);
      if (expected) matched++;
    }
    // Enough of both answers to mean something.
    expect(matched).toBeGreaterThan(1000);
    expect(matched).toBeLessThan(19000);
  });

  it(
    "stays fast with many stars and a long name",
    () => {
      const name = "a".repeat(400);
      const starred = (stars: number) =>
        Array.from({ length: stars + 1 }, () => "a").join("*");
      // A RegExp took minutes or more for these. The first of them shows that at
      // a small size, before the rest would hang.
      for (const stars of [4, 10, 50]) {
        for (const pattern of [
          `${starred(stars)}b`,
          `*${starred(stars)}*b*`,
          starred(stars),
        ]) {
          expectLinearTime(
            `${stars} stars and a longer name`,
            (times) => "a".repeat(25 * times),
            (longer) => match(pattern, longer)
          );
        }
      }
      for (const end of ["", "b", "*b*"]) {
        expectLinearTime(
          "more stars",
          (times) => `*${starred(3 * times)}${end}`,
          (pattern) => match(pattern, name)
        );
      }
      for (let stars = 10; stars <= 50; stars++) {
        expect(match(`${starred(stars)}b`, name)).toBe(false);
        expect(match(`*${starred(stars)}*b*`, name)).toBe(false);
        expect(match(starred(stars), name)).toBe(true);
      }
    },
    SPEED_TEST_TIMEOUT
  );

  it("matches names once per run, and again for a new context", () => {
    const tasks = [
      task({ id: "a", projectId: "inbox", sectionId: "s1", labels: ["x1"] }),
      task({ id: "b", projectId: "life", labels: ["y1"] }),
    ];
    const renamed: FilterContext = {
      ...context,
      projects: context.projects.map((project) =>
        project.id === "life" ? { ...project, name: "Inbox two" } : project
      ),
      sections: [{ id: "s1", name: "Shopping" }],
    };
    const run = (query: string, on: FilterContext) =>
      runFilterQuery(query, tasks, on)[0].tasks.map((t) => t.id);
    expect(run("#inbox*", context)).toEqual(["a"]);
    expect(run("#inbox*", renamed)).toEqual(["a", "b"]);
    expect(run("/err*", context)).toEqual(["a"]);
    expect(run("/err*", renamed)).toEqual([]);
    expect(run("@x*", context)).toEqual(["a"]);
    expect(run("@*1", renamed)).toEqual(["a", "b"]);
    expect(run("search: task", context)).toEqual(["a", "b"]);
  });
});
