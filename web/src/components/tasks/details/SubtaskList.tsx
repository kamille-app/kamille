import { ChevronDown, ChevronRight, CirclePlus } from "lucide-react";
import { useRef, useState } from "react";
import { taskApi, useSubtasks, useTaskMutation } from "@/components/tasks/api";
import { plainTaskText, TaskText } from "@/components/tasks/TaskText";
import {
  ignoreHeldEnter,
  SubtaskCount,
  TaskTick,
} from "@/components/tasks/TaskTree";
import { Button } from "@/components/ui/button";
import type { TaskItem } from "@/lib/tasks/types";
import { DueDate } from "@/components/tasks/DueDate";
import { cn } from "@/lib/utils";
import { INLINE_EDIT_ATTR } from "./EditableText";

/** A small ring that fills as subtasks get done, like Todoist's. */
function ProgressRing({ done, total }: { done: number; total: number }) {
  const share = total === 0 ? 0 : done / total;
  const radius = 6;
  const length = 2 * Math.PI * radius;
  return (
    <svg aria-hidden="true" className="size-4 -rotate-90" viewBox="0 0 16 16">
      <circle
        className="stroke-muted-foreground/40"
        cx="8"
        cy="8"
        fill="none"
        r={radius}
        strokeWidth="1.5"
      />
      <circle
        className="stroke-primary"
        cx="8"
        cy="8"
        fill="none"
        r={radius}
        strokeDasharray={`${length * share} ${length}`}
        strokeLinecap="round"
        strokeWidth="1.5"
      />
    </svg>
  );
}

/**
 * A task's subtasks, as in Todoist's task view: open ones in order, then a
 * quiet "Add subtask" row, then done ones struck through (hidden on
 * request). Ticking happens in place; tapping one opens it.
 */
export function SubtaskList({
  task,
  today,
  onOpen,
}: {
  task: TaskItem;
  today: string;
  onOpen: (subtask: TaskItem, siblings: TaskItem[]) => void;
}) {
  const subtasks = useSubtasks(task.id);
  const [collapsed, setCollapsed] = useState(false);
  const [hideDone, setHideDone] = useState(false);
  const items = subtasks.data ?? [];
  const open = items.filter((item) => !item.checked);
  const done = items.filter((item) => item.checked);
  const counts = subtasks.data
    ? { total: items.length, done: done.length }
    : task.subtasks;

  return (
    <section aria-labelledby={`subtasks-${task.id}`} className="flex flex-col">
      <div className="flex min-h-10 items-center gap-2 border-border/60 border-b">
        <button
          aria-expanded={!collapsed}
          className="-ml-2 flex min-h-10 min-w-0 flex-1 items-center gap-2 rounded-lg px-2 text-left focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/40"
          onClick={() => setCollapsed((value) => !value)}
          type="button"
        >
          {collapsed ? (
            <ChevronRight
              aria-hidden="true"
              className="size-4 text-muted-foreground"
            />
          ) : (
            <ChevronDown
              aria-hidden="true"
              className="size-4 text-muted-foreground"
            />
          )}
          <span className="font-semibold text-sm" id={`subtasks-${task.id}`}>
            Subtasks
          </span>
          {counts.total > 0 ? (
            <span className="inline-flex items-center gap-1 text-muted-foreground text-xs tabular-nums">
              <ProgressRing done={counts.done} total={counts.total} />
              <span aria-hidden="true">
                {counts.done}/{counts.total}
              </span>
              <span className="sr-only">
                {`${counts.done} of ${counts.total} ${counts.total === 1 ? "subtask" : "subtasks"} done`}
              </span>
            </span>
          ) : null}
        </button>
        {done.length > 0 && !collapsed ? (
          <button
            className="min-h-10 rounded-lg px-2 font-medium text-muted-foreground text-xs hover:text-foreground focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/40"
            onClick={() => setHideDone((value) => !value)}
            type="button"
          >
            {hideDone ? "Show completed" : "Hide completed"}
          </button>
        ) : null}
      </div>
      {collapsed ? null : (
        <>
          {subtasks.isPending && task.subtasks.total > 0 ? (
            <p className="py-3 text-muted-foreground text-sm">
              Loading subtasks...
            </p>
          ) : subtasks.isError ? (
            <p className="flex items-center gap-2 py-3 text-destructive text-sm">
              Couldn't load the subtasks.
              <Button
                onClick={() => void subtasks.refetch()}
                size="sm"
                variant="ghost"
              >
                Try again
              </Button>
            </p>
          ) : null}
          <ul className="flex flex-col">
            {open.map((item) => (
              <SubtaskRow
                key={item.id}
                onOpen={(row) => onOpen(row, items)}
                task={item}
                today={today}
              />
            ))}
            <li className="border-border/60 border-b">
              <AddSubtask parentId={task.id} />
            </li>
            {hideDone
              ? null
              : done.map((item) => (
                  <SubtaskRow
                    key={item.id}
                    onOpen={(row) => onOpen(row, items)}
                    task={item}
                    today={today}
                  />
                ))}
          </ul>
        </>
      )}
    </section>
  );
}

function SubtaskRow({
  task,
  today,
  onOpen,
}: {
  task: TaskItem;
  today: string;
  onOpen: (task: TaskItem) => void;
}) {
  const hasMeta = task.due !== null || task.subtasks.total > 0;
  return (
    <li className="flex items-start gap-3 border-border/60 border-b py-1 pl-1">
      <TaskTick
        className="mt-2.5"
        name={plainTaskText(task.content)}
        task={task}
        today={today}
      />
      <button
        className="flex min-h-10 min-w-0 flex-1 flex-col justify-center gap-0.5 rounded-lg py-1.5 pr-2 text-left focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/40"
        data-task-open=""
        onClick={() => onOpen(task)}
        onKeyDown={ignoreHeldEnter}
        type="button"
      >
        <span
          className={cn(
            "break-words text-sm",
            task.checked && "text-muted-foreground line-through"
          )}
        >
          <TaskText text={task.content} />
        </span>
        {hasMeta ? (
          <span className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs">
            <SubtaskCount counts={task.subtasks} />
            {task.due ? (
              <DueDate checked={task.checked} due={task.due} today={today} />
            ) : null}
          </span>
        ) : null}
      </button>
    </li>
  );
}

/** "Add subtask": a quiet row that turns into a field; Enter adds and stays. */
function AddSubtask({ parentId }: { parentId: string }) {
  const [adding, setAdding] = useState(false);
  const [name, setName] = useState("");
  const field = useRef<HTMLInputElement | null>(null);
  const add = useTaskMutation((content: string) =>
    taskApi.createTask({
      content,
      parentTaskId: parentId,
      clientRequestId: crypto.randomUUID(),
    })
  );

  if (!adding) {
    return (
      <button
        className="flex min-h-11 w-full items-center gap-3 rounded-lg pl-1 text-left text-muted-foreground text-sm hover:text-foreground focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/40"
        onClick={() => setAdding(true)}
        type="button"
      >
        <CirclePlus aria-hidden="true" className="size-5 text-primary" />
        Add subtask
      </button>
    );
  }

  return (
    <form
      className="flex items-center gap-3 py-1 pl-1"
      onSubmit={(event) => {
        event.preventDefault();
        const content = name.trim();
        if (!content || add.isPending) {
          return;
        }
        add.mutate(content, {
          onSuccess: () => {
            setName("");
            field.current?.focus();
          },
        });
      }}
    >
      <CirclePlus aria-hidden="true" className="size-5 shrink-0 text-primary" />
      <input
        aria-label="New subtask"
        autoFocus
        className="h-10 min-w-0 flex-1 bg-transparent text-base outline-none placeholder:text-muted-foreground md:text-sm"
        maxLength={500}
        onBlur={() => {
          if (!name.trim()) {
            setAdding(false);
          }
        }}
        onChange={(event) => setName(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Escape") {
            event.preventDefault();
            setName("");
            setAdding(false);
          }
        }}
        placeholder="Subtask name"
        ref={field}
        value={name}
        {...{ [INLINE_EDIT_ATTR]: "" }}
      />
      <Button
        disabled={!name.trim() || add.isPending}
        size="sm"
        type="submit"
        variant="ghost"
      >
        Add
      </Button>
    </form>
  );
}
