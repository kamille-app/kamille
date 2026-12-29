import { describe, expect, it } from "vitest";
import { settleParents } from "@/lib/tasks/tree";
import type { TaskItem, TaskProject } from "@/lib/tasks/types";
import { buildTaskTree, projectOutline } from "@/lib/tasks/view";

function parents(entries: [string, string | null][]) {
  return new Map(entries);
}

describe("settleParents", () => {
  it("refuses the change that would close a loop and keeps the rest", () => {
    // Stored: b under a. Wanted: a under b (a loop), c under b (fine).
    const settled = settleParents(
      parents([
        ["a", null],
        ["b", "a"],
        ["c", null],
      ]),
      parents([
        ["a", "b"],
        ["c", "b"],
      ])
    );
    expect(settled).toEqual(
      parents([
        ["a", null],
        ["c", "b"],
      ])
    );
  });

  it("lets a move through that only loops halfway through the batch", () => {
    // Stored: a under b. Batch: b under a, and a out from under b.
    const settled = settleParents(
      parents([
        ["a", "b"],
        ["b", null],
      ]),
      parents([
        ["b", "a"],
        ["a", null],
      ])
    );
    expect(settled).toEqual(
      parents([
        ["b", "a"],
        ["a", null],
      ])
    );
  });

  it("breaks a loop made only of new rows, in batch order", () => {
    const stored = parents([
      ["a", null],
      ["b", null],
      ["c", null],
    ]);
    const wanted = parents([
      ["a", "c"],
      ["b", "a"],
      ["c", "b"],
    ]);
    expect(settleParents(stored, wanted)).toEqual(
      parents([
        ["a", null],
        ["b", "a"],
        ["c", "b"],
      ])
    );
  });

  it("moves a row out of a loop that was already stored", () => {
    const settled = settleParents(
      parents([
        ["a", "b"],
        ["b", "a"],
      ]),
      parents([["a", "b"]])
    );
    expect(settled).toEqual(parents([["a", null]]));
  });

  it("ignores a self-parent and a loop further up", () => {
    const settled = settleParents(
      parents([
        ["a", "b"],
        ["b", "a"],
        ["c", null],
        ["d", null],
      ]),
      parents([
        ["c", "a"],
        ["d", "d"],
      ])
    );
    // c hangs below the stored loop but is not in it.
    expect(settled).toEqual(
      parents([
        ["c", "a"],
        ["d", null],
      ])
    );
  });
});

function task(id: string, parentTaskId: string | null): TaskItem {
  return {
    id,
    parentTaskId,
    childOrder: id.charCodeAt(0),
    createdAt: "2026-12-01T00:00:00.000Z",
  } as TaskItem;
}

function ids(nodes: ReturnType<typeof buildTaskTree>): unknown[] {
  return nodes.map((node) =>
    node.children.length ? [node.task.id, ids(node.children)] : node.task.id
  );
}

describe("buildTaskTree with a stored parent loop", () => {
  it("still shows every task of a two- and three-task loop", () => {
    const tree = buildTaskTree([
      task("a", "b"),
      task("b", "a"),
      task("c", "e"),
      task("d", "c"),
      task("e", "d"),
      task("f", "a"),
      task("g", null),
    ]);
    expect(ids(tree)).toEqual([
      ["a", [["b"], "f"].flat()],
      ["c", [["d", ["e"]]]],
      "g",
    ]);
  });

  it("nests an ordinary tree as before", () => {
    const tree = buildTaskTree([
      task("b", "a"),
      task("a", null),
      task("c", "b"),
      task("x", "missing"),
    ]);
    expect(ids(tree)).toEqual([["a", [["b", ["c"]]]], "x"]);
  });
});

function project(id: string, parentProjectId: string | null): TaskProject {
  return { id, parentProjectId, isCollapsed: false } as TaskProject;
}

describe("projectOutline with a stored parent loop", () => {
  it("shows the looping projects at the top level, once each", () => {
    const outline = projectOutline([
      project("home", null),
      project("a", "b"),
      project("b", "a"),
      project("kid", "home"),
      project("orphan", "gone"),
    ]);
    expect(outline.map((row) => [row.project.id, row.depth])).toEqual([
      ["home", 0],
      ["kid", 1],
      ["a", 0],
      ["b", 1],
    ]);
  });
});
