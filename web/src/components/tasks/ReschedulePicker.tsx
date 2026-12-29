import { useState } from "react";
import { toast } from "sonner";
import { DatePickerShell } from "@/components/date-time/DatePicker";
import { taskApi, useTaskMutation } from "@/components/tasks/api";
import { TaskDatePanel } from "@/components/tasks/TaskDatePicker";
import { Button } from "@/components/ui/button";
import type { TaskItem } from "@/lib/tasks/types";
import { formatDay } from "@/lib/tasks/view";

function plural(count: number): string {
  return `${count} ${count === 1 ? "task" : "tasks"}`;
}

/**
 * Todoist's Reschedule on the Overdue section: one pick moves every task in
 * it. The time of day stays, and a repeating task keeps its repeat.
 */
export function ReschedulePicker({
  tasks,
  today,
}: {
  tasks: TaskItem[];
  today: string;
}) {
  const [open, setOpen] = useState(false);
  const move = useTaskMutation((date: string | null) =>
    taskApi.rescheduleTasks({
      taskIds: tasks.map((task) => task.id),
      date,
      today,
    })
  );

  const choose = (date: string | null) => {
    if (date === null) {
      const repeating = tasks.filter((task) => task.due?.isRecurring).length;
      if (
        repeating > 0 &&
        !window.confirm(
          `Remove the date from ${plural(tasks.length)}? ${repeating} of them ${
            repeating === 1 ? "repeats" : "repeat"
          }, and the repeat goes too.`
        )
      ) {
        return;
      }
    }
    setOpen(false);
    move.mutate(date, {
      onSuccess: ({ tasks: moved, skipped }) => {
        const what =
          date === null
            ? `Removed the date from ${plural(moved.length)}`
            : `Moved ${plural(moved.length)} to ${formatDay(date, today)}`;
        toast.success(
          skipped > 0
            ? `${what}. ${skipped} had already changed, so I left ${
                skipped === 1 ? "it" : "them"
              }.`
            : what
        );
      },
    });
  };

  return (
    <DatePickerShell
      align="end"
      description={`Moves ${plural(tasks.length)} from Overdue.`}
      onOpenChange={setOpen}
      open={open}
      title={`Reschedule ${plural(tasks.length)}`}
      trigger={
        <Button
          className="-my-1 h-7 px-2.5 text-primary hover:text-primary"
          disabled={move.isPending || tasks.length === 0}
          size="sm"
          variant="ghost"
        >
          {move.isPending ? "Rescheduling..." : "Reschedule"}
        </Button>
      }
    >
      <TaskDatePanel disablePast onPick={choose} today={today} value={null} />
    </DatePickerShell>
  );
}
