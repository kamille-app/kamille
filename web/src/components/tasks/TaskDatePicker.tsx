import { CalendarArrowUp, CalendarCheck2, Sofa, Sun } from "lucide-react";
import type { ReactNode } from "react";
import {
  DatePickerPanel,
  type DatePickerPanelProps,
  type QuickPick,
} from "@/components/date-time/DatePicker";
import {
  parseTypedDate,
  type QuickDate,
  quickDates,
  shortDay,
} from "@/lib/tasks/reschedule";

const QUICK_ICONS: Record<QuickDate["key"], ReactNode> = {
  today: <CalendarCheck2 className="size-4 text-success" />,
  tomorrow: <Sun className="size-4 text-warning" />,
  weekend: <Sofa className="size-4 text-sky-600 dark:text-sky-400" />,
  nextWeek: (
    <CalendarArrowUp className="size-4 text-violet-600 dark:text-violet-400" />
  ),
};

/** Todoist's quick picks: Today, Tomorrow, the weekend and next week. */
export function taskQuickPicks(today: string): QuickPick[] {
  return quickDates(today).map((quick) => ({
    ...quick,
    icon: QUICK_ICONS[quick.key],
  }));
}

/**
 * The shared date picker with the Tasks page's quick picks and typed
 * dates ("fri", "next week", "dec 20"). Past days can be picked unless
 * `disablePast` (Reschedule only moves tasks forward).
 */
export function TaskDatePanel({
  today,
  disablePast = false,
  ...props
}: Omit<
  DatePickerPanelProps,
  "quickPicks" | "parseTyped" | "describeDay" | "typedHint"
>) {
  return (
    <DatePickerPanel
      describeDay={(day) => shortDay(day, today)}
      disablePast={disablePast}
      parseTyped={(text) =>
        parseTypedDate(text, today, { allowPast: !disablePast })
      }
      quickPicks={taskQuickPicks(today)}
      today={today}
      typedHint={'Try "fri", "next week", "in 3 days" or "dec 20".'}
      {...props}
    />
  );
}
