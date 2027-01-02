import { Check, Plus, Repeat } from "lucide-react";
import { useState, type FormEvent } from "react";
import { Button } from "@/components/ui/button";
import { readQuickAdd, type SampleTask } from "./quick-add";
import { Tile } from "./Tile";

const SAMPLE: SampleTask[] = [
  {
    id: "parcel",
    name: "Collect the parcel",
    project: "Errands",
    due: "Today",
  },
  {
    id: "plants",
    name: "Water the plants",
    project: "Home",
    repeat: "Every 3 days",
    next: "Friday, May 15",
  },
  {
    id: "dentist",
    name: "Book the dentist",
    project: "Errands",
    due: "Today",
    urgent: true,
  },
  {
    id: "rent",
    name: "Pay the rent",
    project: "Home",
    repeat: "Every month",
    next: "Friday, June 12",
  },
  { id: "photos", name: "Print the holiday photos", project: "Home" },
];

const VIEWS = ["All", "Home", "Errands"] as const;

export function TaskTile() {
  const [tasks, setTasks] = useState(SAMPLE);
  const [done, setDone] = useState<ReadonlySet<string>>(
    () => new Set(["photos"])
  );
  const [view, setView] = useState<(typeof VIEWS)[number]>("All");
  const [text, setText] = useState("");
  const shown = tasks.filter((task) => view === "All" || task.project === view);
  const count = shown.filter((task) => done.has(task.id)).length;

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
      aside={
        <output className="tile-count">
          {count} of {shown.length} done
        </output>
      }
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
