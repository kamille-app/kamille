import { CalendarCheck2, History } from "lucide-react";
import { type ReactElement, useRef, useState } from "react";
import { addDays, parsePastDate } from "@/lib/dates/typed-date";
import { dayFromDate } from "./clock";
import {
  DatePickerPanel,
  type DatePickerPanelProps,
  DatePickerShell,
  type QuickPick,
} from "./DatePicker";
import { TimeField, type TimeFieldHandle } from "./TimeField";

/**
 * The shared date picker for things that already happened: a book started
 * or finished, a workout, a measurement, a film watched. Its quick picks
 * are Today and Yesterday, and typed dates look back ("fri" is last Friday,
 * "dec 3" the last December 3).
 */

/** Today in the browser's own calendar, YYYY-MM-DD. */
export function localToday(): string {
  return dayFromDate(new Date());
}

export function pastQuickPicks(today: string): QuickPick[] {
  return [
    {
      key: "today",
      label: "Today",
      date: today,
      icon: <CalendarCheck2 className="size-4 text-success" />,
    },
    {
      key: "yesterday",
      label: "Yesterday",
      date: addDays(today, -1),
      icon: <History className="size-4 text-warning" />,
    },
  ];
}

/** "Mon, Dec 14", with the year when it isn't this one. */
export function pastShortDay(day: string, today: string): string {
  const [year, month, date] = day.split("-").map(Number);
  return new Date(Date.UTC(year, month - 1, date)).toLocaleDateString("en-US", {
    weekday: "short",
    month: "short",
    day: "numeric",
    year: day.slice(0, 4) === today.slice(0, 4) ? undefined : "numeric",
    timeZone: "UTC",
  });
}

export const PAST_DATE_HINT =
  'Try "yesterday", "last fri", "dec 3" or "12/3/2025".';

export function PastDatePanel({
  today,
  ...props
}: Omit<
  DatePickerPanelProps,
  "quickPicks" | "parseTyped" | "describeDay" | "typedHint"
>) {
  return (
    <DatePickerPanel
      describeDay={(day) => pastShortDay(day, today)}
      parseTyped={(text) => parsePastDate(text, today)}
      quickPicks={pastQuickPicks(today)}
      today={today}
      typedHint={PAST_DATE_HINT}
      {...props}
    />
  );
}

/**
 * A past date behind the page's own field: `trigger` is that field, a
 * button that shows the date. Picking a day closes the picker and calls
 * `onChange` when the day is new. `clearable` offers "No date" while a day
 * is set; leave it off for a date that must be given.
 */
export function PastDatePicker({
  value,
  onChange,
  title,
  trigger,
  clearable = false,
  today: givenToday,
  align = "start",
  side = "bottom",
}: {
  /** YYYY-MM-DD, or null for none. */
  value: string | null;
  onChange: (day: string | null) => void;
  /** Names the picker, and heads the phone sheet. */
  title: string;
  trigger: ReactElement;
  clearable?: boolean;
  today?: string;
  align?: "start" | "center" | "end";
  /** Where the popover opens on wider screens; beside a field in a side panel fits more. */
  side?: "top" | "right" | "bottom" | "left";
}) {
  const [open, setOpen] = useState(false);
  const today = givenToday ?? localToday();
  return (
    <DatePickerShell
      align={align}
      modal
      onOpenChange={setOpen}
      open={open}
      side={side}
      title={title}
      trigger={trigger}
    >
      <PastDatePanel
        clearLabel={clearable && value ? "No date" : null}
        onPick={(day) => {
          setOpen(false);
          if (day !== value) {
            onChange(day);
          }
        }}
        today={today}
        value={value}
      />
    </DatePickerShell>
  );
}

/**
 * A question about a past day, asked before something is saved, such as
 * "When did you finish?" It is open while it is on the page, unless `open`
 * says otherwise, and the owner closes it once `onPick` or `onDismiss` is
 * called.
 */
export function PastDayPrompt({
  title,
  unknownLabel,
  onPick,
  onDismiss,
  trigger,
  open = true,
  today = localToday(),
  align = "start",
  side = "bottom",
}: {
  /** The question. Names the picker, and heads the phone sheet. */
  title: string;
  /** The answer when there's no day to give, such as "I don't remember". */
  unknownLabel: string;
  /** YYYY-MM-DD, or null for `unknownLabel`. */
  onPick: (day: string | null) => void;
  /** Closed with no answer: nothing should be saved. */
  onDismiss: () => void;
  /** What the popover opens beside, on wider screens. */
  trigger: ReactElement;
  open?: boolean;
  today?: string;
  align?: "start" | "center" | "end";
  side?: "top" | "right" | "bottom" | "left";
}) {
  return (
    <DatePickerShell
      align={align}
      modal
      onOpenChange={(next) => {
        if (!next) {
          onDismiss();
        }
      }}
      open={open}
      side={side}
      title={title}
      trigger={trigger}
    >
      <p className="hidden px-3.5 pt-3 pb-1 font-medium text-sm sm:block">
        {title}
      </p>
      <PastDatePanel
        clearLabel={unknownLabel}
        onPick={onPick}
        today={today}
        value={null}
      />
    </DatePickerShell>
  );
}

/**
 * A time behind the page's own field, such as a workout's start time: the
 * time field alone, in the same popover or sheet as the date picker. A pick
 * from the list, or Enter, sets it and closes; typed text also counts when
 * the picker closes.
 */
export function TimePicker({
  value,
  onChange,
  title,
  trigger,
  align = "start",
}: {
  /** HH:MM on a 24-hour clock. */
  value: string;
  onChange: (time: string) => void;
  title: string;
  trigger: ReactElement;
  align?: "start" | "center" | "end";
}) {
  const [open, setOpen] = useState(false);
  const field = useRef<TimeFieldHandle | null>(null);
  return (
    <DatePickerShell
      align={align}
      modal
      onOpenChange={(next) => {
        if (!next) {
          // A time still being typed counts, as leaving its field would.
          field.current?.flush();
        }
        setOpen(next);
      }}
      open={open}
      title={title}
      trigger={trigger}
    >
      <div className="p-2">
        <TimeField
          autoFocus={!coarsePointer()}
          label={title}
          onChange={(next) => {
            if (next !== null && next !== value) {
              onChange(next);
            }
            setOpen(false);
          }}
          onEnter={() => setOpen(false)}
          ref={field}
          required
          selectOnFocus
          value={value || null}
        />
      </div>
    </DatePickerShell>
  );
}

function coarsePointer(): boolean {
  return (
    typeof window !== "undefined" &&
    Boolean(window.matchMedia?.("(pointer: coarse)")?.matches)
  );
}
