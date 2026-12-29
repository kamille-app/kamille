import { CalendarDays, Repeat } from "lucide-react";
import { type DueTone, dueTone, formatDue, localTime } from "@/lib/tasks/view";
import { cn } from "@/lib/utils";

/** Todoist's date colours: red, green, orange, purple, then grey. */
export const DUE_TONE_CLASS: Record<DueTone, string> = {
  overdue: "text-destructive",
  today: "text-success",
  tomorrow: "text-warning",
  week: "text-violet-600 dark:text-violet-400",
  later: "text-muted-foreground",
};

/**
 * A task's due date on a row, with a small calendar icon, coloured by how
 * soon it is. A completed task's date stays grey.
 */
export function DueDate({
  due,
  today,
  checked = false,
  now,
  className,
}: {
  due: { date: string; time: string | null; isRecurring?: boolean };
  today: string;
  checked?: boolean;
  /** Local time as HH:MM; read from the clock when left out. */
  now?: string;
  className?: string;
}) {
  const tone = checked ? "later" : dueTone(due, today, now ?? localTime());
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1",
        DUE_TONE_CLASS[tone],
        className
      )}
      data-tone={tone}
    >
      <CalendarDays aria-hidden="true" className="size-3 shrink-0" />
      {formatDue(due, today)}
      {due.isRecurring ? (
        <Repeat aria-label="Repeats" className="size-3" />
      ) : null}
    </span>
  );
}
