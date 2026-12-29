import { useMemo, useState } from "react";
import { DateStepper } from "@/components/nutrition/DateStepper";
import { countFoods, useLogBatch } from "@/components/nutrition/log-batch";
import type { LogEntry } from "@/components/nutrition/types";
import { shortDay, shortHour } from "@/components/nutrition/WhenPicker";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  DropdownMenuItem,
  DropdownMenuSeparator,
} from "@/components/ui/dropdown-menu";
import { useLocalToday } from "@/hooks/use-local-today";
import { addCalendarDays } from "@/lib/nutrition/calendar";

/** The request that logs these entries again. Keep it for a second try. */
export function copyRequest(
  entries: readonly Pick<LogEntry, "id">[],
  to: { date: string; hour?: number }
) {
  return {
    url: "/api/nutrition/entries/copy",
    body: {
      localDate: to.date,
      ...(to.hour === undefined ? {} : { loggedHour: to.hour }),
      copies: entries.map(({ id }) => ({
        id: crypto.randomUUID(),
        entryId: id,
      })),
    },
  };
}

/** "today", "tomorrow" or "Fri, Dec 25", inside a sentence. */
function dayWords(day: string, today: string): string {
  if (day === addCalendarDays(today, 1)) {
    return "tomorrow";
  }
  return shortDay(day, today).replace(/^(Today|Yesterday)$/, (word) =>
    word.toLowerCase()
  );
}

/** What is copied: an hour of a day's log, or with no hour the whole day. */
export type CopySource = {
  date: string;
  hour: number | null;
  entries: LogEntry[];
};

/** The Copy items of an hour's menu. */
export function CopyMenuItems({
  date,
  hour,
  hourEntries,
  dayEntries,
  onPickDate,
}: {
  date: string;
  hour: number;
  hourEntries: LogEntry[];
  dayEntries: LogEntry[];
  /** Opens `CopyDialog` with this. */
  onPickDate: (source: CopySource) => void;
}) {
  const today = useLocalToday();
  const batch = useLogBatch(() => {});
  const quick = [
    { label: "Copy to today", day: today },
    { label: "Copy to tomorrow", day: addCalendarDays(today, 1) },
  ].filter(({ day }) => day !== date);
  return (
    <>
      {quick.map(({ label, day }) => (
        <DropdownMenuItem
          disabled={batch.pending}
          key={label}
          onSelect={() =>
            batch.send({
              ...copyRequest(hourEntries, { date: day }),
              done: `Copied ${countFoods(hourEntries.length)} to ${dayWords(day, today)}, ${shortHour(hour)}`,
            })
          }
        >
          {label}
        </DropdownMenuItem>
      ))}
      <DropdownMenuItem
        onSelect={() => onPickDate({ date, hour, entries: hourEntries })}
      >
        Copy to a date…
      </DropdownMenuItem>
      <DropdownMenuSeparator />
      <DropdownMenuItem
        onSelect={() => onPickDate({ date, hour: null, entries: dayEntries })}
      >
        Copy the whole day…
      </DropdownMenuItem>
    </>
  );
}

/** Asks which day, and for one meal which hour, to copy to. */
export function CopyDialog({
  source,
  onClose,
}: {
  source: CopySource | null;
  onClose: () => void;
}) {
  return (
    <Dialog onOpenChange={(open) => (open ? null : onClose())} open={!!source}>
      <DialogContent className="sm:max-w-sm">
        {source ? <CopyForm onClose={onClose} source={source} /> : null}
      </DialogContent>
    </Dialog>
  );
}

function CopyForm({
  source,
  onClose,
}: {
  source: CopySource;
  onClose: () => void;
}) {
  const today = useLocalToday();
  const [date, setDate] = useState(() =>
    source.date === today ? addCalendarDays(today, 1) : today
  );
  const [hour, setHour] = useState(source.hour);
  const batch = useLogBatch(onClose);
  // The same ids for a second try, new ones for another day or hour.
  const request = useMemo(
    () => copyRequest(source.entries, { date, hour: hour ?? undefined }),
    [source, date, hour]
  );
  const from = dayWords(source.date, today);
  const count = countFoods(source.entries.length);
  return (
    <form
      className="space-y-4"
      onSubmit={(event) => {
        event.preventDefault();
        batch.send({
          ...request,
          done: `Copied ${count} to ${dayWords(date, today)}${hour === null ? "" : `, ${shortHour(hour)}`}`,
        });
      }}
    >
      <DialogHeader>
        <DialogTitle>
          {source.hour === null
            ? `Copy all of ${from}`
            : `Copy ${shortHour(source.hour)} from ${from}`}
        </DialogTitle>
        <DialogDescription>
          {source.hour === null
            ? "Each food keeps its hour. Photos and plain water aren't copied."
            : "Photos aren't copied."}
        </DialogDescription>
      </DialogHeader>
      <div className="flex justify-center">
        <DateStepper date={date} onDateChange={setDate} today={today} />
      </div>
      {hour === null ? null : (
        <label className="flex items-center gap-3 text-sm">
          <span className="text-muted-foreground">Hour</span>
          <select
            className="field-control h-9 flex-1 px-2"
            onChange={(event) => setHour(Number(event.target.value))}
            value={hour}
          >
            {Array.from({ length: 24 }, (_, value) => (
              <option key={value} value={value}>
                {shortHour(value)}
              </option>
            ))}
          </select>
        </label>
      )}
      <DialogFooter>
        <Button onClick={onClose} type="button" variant="outline">
          Cancel
        </Button>
        <Button disabled={batch.pending} type="submit">
          Copy {count}
        </Button>
      </DialogFooter>
    </form>
  );
}
