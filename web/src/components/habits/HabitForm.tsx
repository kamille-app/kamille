/** The parts that the two habit sheets share. */
import { Minus, Plus } from "lucide-react";
import type { ComponentProps, ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { usePhoneWidth } from "@/hooks/use-phone-width";
import type { AmountRange } from "@/components/habits/sources";
import {
  amountText,
  EVERY_DAY,
  type HabitSource,
  WEEKDAY_NAMES,
} from "@/lib/habits/habits";
import { cn } from "@/lib/utils";

/** From the right, or from below on a phone. */
export function SidePanel({
  children,
  ...props
}: ComponentProps<typeof Sheet>) {
  const phone = usePhoneWidth();
  return (
    <Sheet {...props}>
      <SheetContent
        className={cn(
          "gap-6 overflow-y-auto p-5",
          phone
            ? "max-h-[calc(100dvh-1rem)] pb-[max(1.25rem,env(safe-area-inset-bottom))]"
            : "sm:max-w-md"
        )}
        onOpenAutoFocus={(event) => {
          event.preventDefault();
          (event.currentTarget as HTMLElement).focus();
        }}
        side={phone ? "bottom" : "right"}
        tabIndex={-1}
      >
        {children}
      </SheetContent>
    </Sheet>
  );
}

/** ‹ − 5 days a week + › */
export function Stepper({
  label,
  children,
  onLess,
  onMore,
}: {
  label: string;
  children: ReactNode;
  /** Missing at the end of the range. */
  onLess?: () => void;
  onMore?: () => void;
}) {
  return (
    <div
      aria-label={label}
      className="flex items-center justify-between gap-3"
      role="group"
    >
      <span className="text-sm">{label}</span>
      <span className="flex items-center gap-1">
        <Button
          aria-label={`${label}: less`}
          disabled={!onLess}
          onClick={onLess}
          size="icon-sm"
          type="button"
          variant="outline"
        >
          <Minus />
        </Button>
        <output className="metric min-w-28 text-center font-medium text-sm">
          {children}
        </output>
        <Button
          aria-label={`${label}: more`}
          disabled={!onMore}
          onClick={onMore}
          size="icon-sm"
          type="button"
          variant="outline"
        >
          <Plus />
        </Button>
      </span>
    </div>
  );
}

/** What a recorded day needs. */
export function AmountStepper({
  source,
  amount,
  range: { step, min, max },
  onChange,
}: {
  source: HabitSource;
  amount: number;
  range: AmountRange;
  onChange: (amount: number) => void;
}) {
  return (
    <Stepper
      label="At least"
      onLess={amount > min ? () => onChange(amount - step) : undefined}
      onMore={amount < max ? () => onChange(amount + step) : undefined}
    >
      {amountText(source, amount)}
    </Stepper>
  );
}

/** M T W T F S S. At least one stays on. */
export function WeekdayPicker({
  value,
  onChange,
}: {
  value: readonly number[];
  onChange: (weekdays: number[]) => void;
}) {
  return (
    <div aria-label="On these days" className="grid gap-2" role="group">
      <span className="text-sm">On these days</span>
      <span className="flex justify-between gap-1">
        {EVERY_DAY.map((day) => {
          const on = value.includes(day);
          return (
            <button
              aria-label={WEEKDAY_NAMES[day]}
              aria-pressed={on}
              className={cn(
                "size-10 rounded-full font-medium text-sm outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring",
                on
                  ? "bg-primary text-primary-foreground"
                  : "bg-foreground/5 text-muted-foreground hover:bg-foreground/10"
              )}
              key={day}
              onClick={() => {
                const next = on
                  ? value.filter((other) => other !== day)
                  : [...value, day];
                if (next.length > 0) {
                  onChange(next);
                }
              }}
              type="button"
            >
              {WEEKDAY_NAMES[day][0]}
            </button>
          );
        })}
      </span>
    </div>
  );
}
