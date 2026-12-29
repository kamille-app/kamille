import { ChevronDown } from "lucide-react";
import { useId, useState } from "react";
import { DatePickerShell } from "@/components/date-time/DatePicker";
import { DateStepper, dayLabel } from "@/components/nutrition/DateStepper";
import { Button } from "@/components/ui/button";

/** "8 AM": an hour in a heading or a sentence. */
export function shortHour(hour: number): string {
  return `${hour % 12 || 12} ${hour < 12 ? "AM" : "PM"}`;
}

/** "Today", "Yesterday" or "Wed, Dec 9". */
export function shortDay(day: string, today: string): string {
  return dayLabel(day, today).replace(/^(Today|Yesterday), .*/, "$1");
}

/** The day and hour food is logged to: "Today, 8 AM", with both to change. */
export function WhenPicker({
  date,
  hour,
  today,
  onChange,
}: {
  date: string;
  hour: number;
  today: string;
  onChange: (next: { date: string; hour: number }) => void;
}) {
  const [open, setOpen] = useState(false);
  const hourId = useId();
  const label = `${shortDay(date, today)}, ${shortHour(hour)}`;
  return (
    <DatePickerShell
      align="end"
      modal
      onOpenChange={setOpen}
      open={open}
      title="Log to"
      trigger={
        <Button
          aria-label={`${label}. Change the day or hour`}
          size="sm"
          type="button"
          variant="outline"
        >
          {label}
          <ChevronDown className="size-3.5" />
        </Button>
      }
    >
      <div className="space-y-3 p-3">
        <DateStepper
          date={date}
          onDateChange={(next) => onChange({ date: next, hour })}
          today={today}
        />
        <label
          className="flex items-center gap-3 px-2 text-sm"
          htmlFor={hourId}
        >
          <span className="text-muted-foreground">Hour</span>
          <select
            className="field-control h-9 flex-1 px-2"
            id={hourId}
            onChange={(event) =>
              onChange({ date, hour: Number(event.target.value) })
            }
            value={hour}
          >
            {Array.from({ length: 24 }, (_, value) => (
              <option key={value} value={value}>
                {shortHour(value)}
              </option>
            ))}
          </select>
        </label>
        <Button className="w-full" onClick={() => setOpen(false)} type="button">
          Done
        </Button>
      </div>
    </DatePickerShell>
  );
}
