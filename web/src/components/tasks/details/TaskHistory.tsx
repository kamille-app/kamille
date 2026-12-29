import { ChevronDown, ChevronRight } from "lucide-react";
import { useState } from "react";
import {
  taskApi,
  useTaskCompletions,
  useTaskMutation,
} from "@/components/tasks/api";
import { Button } from "@/components/ui/button";
import { completionLine } from "./due";

/** When the task was completed, collapsed under "History", with Undo. */
export function TaskHistory({
  taskId,
  today,
}: {
  taskId: string;
  today: string;
}) {
  const history = useTaskCompletions(taskId);
  const [open, setOpen] = useState(false);
  const undo = useTaskMutation(
    (completionId: string) => taskApi.undoCompletion(completionId),
    { success: "Undone" }
  );
  const rows = history.data ?? [];
  if (rows.length === 0) {
    return null;
  }
  return (
    <section className="flex flex-col">
      <button
        aria-expanded={open}
        className="-ml-2 flex min-h-10 items-center gap-2 rounded-lg px-2 text-left focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/40"
        onClick={() => setOpen((value) => !value)}
        type="button"
      >
        {open ? (
          <ChevronDown
            aria-hidden="true"
            className="size-4 text-muted-foreground"
          />
        ) : (
          <ChevronRight
            aria-hidden="true"
            className="size-4 text-muted-foreground"
          />
        )}
        <span className="font-semibold text-sm">History</span>
        <span className="text-muted-foreground text-xs tabular-nums">
          {rows.length}
        </span>
      </button>
      {open ? (
        <ul className="flex flex-col">
          {rows.map((completion) => (
            <li
              className="flex min-h-10 items-center justify-between gap-2 border-border/60 border-b text-muted-foreground text-xs last:border-b-0"
              key={completion.id}
            >
              <span>{completionLine(completion, today)}</span>
              {completion.canUndo ? (
                <Button
                  disabled={undo.isPending}
                  onClick={() => undo.mutate(completion.id)}
                  size="sm"
                  variant="ghost"
                >
                  Undo
                </Button>
              ) : null}
            </li>
          ))}
        </ul>
      ) : null}
    </section>
  );
}
