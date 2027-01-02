import { Check, Plus, Repeat } from "lucide-react";
import { useState, type FormEvent } from "react";
import { Button } from "@/components/ui/button";
import { days } from "../sample-week";
import { readQuickAdd, type SampleTask } from "./quick-add";
import { Tile } from "./Tile";

/** What is still to do on Tuesday. The one-off tasks come from the sample week. */
const SAMPLE: SampleTask[] = [
  {
    id: "pasta",
    name: days[0].task,
    project: "Errands",
    due: "Today",
    urgent: true,
  },
  {
    id: "tomatoes",
    name: "Water the tomatoes",
    project: "Home",
    repeat: "Every 3 days",
    next: "Friday, May 15",
  },
  { id: "lunch", name: days[1].task, project: "Home", due: "Tomorrow" },
  { id: "tires", name: days[2].task, project: "Home", due: "Thursday" },
  { id: "book", name: days[6].task, project: "Errands", due: "Monday" },
  {
    id: "rent",
    name: "Pay the rent",
    project: "Home",
    repeat: "Every month",
    next: "Friday, June 12",
  },
];

const VIEWS = ["All", "Home", "Errands"] as const;

export function TaskTile() {
  const [tasks, setTasks] = useState(SAMPLE);
  const [done, setDone] = useState<ReadonlySet<string>>(
    () => new Set(["rent"])
  );
  const [view, setView] = useState<(typeof VIEWS)[number]>("All");
  const [text, setText] = useState("");
  const shown = tasks.filter((task) => view === "All" || task.project === view);
  const open = shown.filter((task) => !done.has(task.id)).length;

  function toggle(id: string) {
    setDone((current) => {
      const next = new Set(current);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  }

  function add(event: FormEvent) {
    event.preventDefault();
    if (!text.trim()) return;
    const task = readQuickAdd(text);
    setTasks((current) => [
      {
        ...task,
        id: `added-${current.length}`,
        project: task.project ?? (view === "All" ? "Inbox" : view),
      },
      ...current,
    ]);
    // Show the new task even when it went to another project.
    if (task.project && task.project !== view) setView("All");
    setText("");
  }

  return (
    <Tile
      id="tasks"
      title="Tasks"
      aside={<output className="tile-count">{open} to do</output>}
      note="Projects, labels, saved filters and tasks that repeat. Connect Todoist and changes go both ways."
    >
      <fieldset className="tile-segments">
        <legend className="sr-only">Which tasks to show</legend>
        {VIEWS.map((name) => (
          <label key={name}>
            <input
              type="radio"
              name="board-task-view"
              className="peer sr-only"
              checked={view === name}
              onChange={() => setView(name)}
            />
            <span>{name}</span>
          </label>
        ))}
      </fieldset>
      <ul className="task-list">
        {shown.map((task) => {
          const isDone = done.has(task.id);
          const moved = isDone && task.repeat;
          return (
            <li key={task.id}>
              <button
                type="button"
                aria-pressed={isDone}
                data-moved={moved ? "" : undefined}
                onClick={() => toggle(task.id)}
              >
                <span aria-hidden className="task-tick">
                  {isDone && <Check strokeWidth={3} />}
                </span>
                <strong>{task.name}</strong>
                <small>
                  {moved ? (
                    task.next ? (
                      `Done. Next: ${task.next}`
                    ) : (
                      "Done. Moved to its next date"
                    )
                  ) : (
                    <>
                      {task.urgent && <b>Priority 1</b>}
                      {task.repeat && (
                        <span>
                          <Repeat aria-hidden />
                          {task.repeat}
                        </span>
                      )}
                      {task.due && <span>{task.due}</span>}
                      {task.label && <span>@{task.label}</span>}
                      {task.project && <span>{task.project}</span>}
                    </>
                  )}
                </small>
              </button>
            </li>
          );
        })}
      </ul>
      <form className="task-add" onSubmit={add}>
        <input
          aria-label="Add a sample task"
          autoComplete="off"
          enterKeyHint="done"
          maxLength={60}
          onChange={(event) => setText(event.target.value)}
          placeholder="Buy basil tomorrow p1"
          value={text}
        />
        <Button type="submit" variant="secondary">
          <Plus aria-hidden />
          Add
        </Button>
      </form>
    </Tile>
  );
}
