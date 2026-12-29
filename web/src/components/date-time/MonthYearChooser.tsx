import { ChevronLeft } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";
import { cn } from "@/lib/utils";

const FIRST_YEAR = 1900;

/** As tall as the calendar it stands in for, so the picker doesn't jump. */
const CHOOSER_BOX = "flex h-[21.5rem] flex-col p-2 md:h-[19.75rem]";
const YEARS_AHEAD = 10;

const MONTH_NAMES = Array.from({ length: 12 }, (_, index) =>
  new Date(2000, index, 1).toLocaleDateString("en-US", { month: "short" })
);
const MONTH_FULL = Array.from({ length: 12 }, (_, index) =>
  new Date(2000, index, 1).toLocaleDateString("en-US", { month: "long" })
);

/**
 * Stands in for the calendar's day grid when its heading is clicked: first
 * a list of years, then that year's months. Choosing a month shows it in
 * the calendar, so a day years back is three taps away.
 */
export function MonthYearChooser({
  month,
  today,
  disablePast = false,
  onChoose,
  onCancel,
}: {
  /** The month the calendar shows. */
  month: Date;
  today: Date;
  disablePast?: boolean;
  /** The first day of the chosen month. */
  onChoose: (month: Date) => void;
  /** Back to the calendar without a change. */
  onCancel: () => void;
}) {
  const [year, setYear] = useState<number | null>(null);
  const shownYear = month.getFullYear();
  const thisYear = today.getFullYear();
  const first = Math.min(FIRST_YEAR, shownYear);
  const last = Math.max(thisYear + YEARS_AHEAD, shownYear);

  if (year === null) {
    return (
      <YearList
        disabled={(candidate) => disablePast && candidate < thisYear}
        first={first}
        last={last}
        onBack={onCancel}
        onPick={setYear}
        selected={shownYear}
        thisYear={thisYear}
      />
    );
  }

  const monthDisabled = (index: number) =>
    disablePast &&
    (year < thisYear || (year === thisYear && index < today.getMonth()));
  return (
    <div className={CHOOSER_BOX}>
      <ChooserHeading
        label={`${year}`}
        onBack={() => setYear(null)}
        spoken={`${year}. Back to years`}
      />
      <div
        aria-label={`Months of ${year}`}
        className="grid min-h-0 flex-1 grid-cols-3 grid-rows-4 gap-1 pt-1"
        role="group"
      >
        {MONTH_NAMES.map((name, index) => {
          const selected = year === shownYear && index === month.getMonth();
          const current = year === thisYear && index === today.getMonth();
          return (
            <ChoiceButton
              className="h-full md:h-full"
              current={current}
              disabled={monthDisabled(index)}
              focusOnMount={selected || (index === 0 && year !== shownYear)}
              key={name}
              label={`${MONTH_FULL[index]} ${year}`}
              onPick={() => onChoose(new Date(year, index, 1))}
              selected={selected}
            >
              {name}
            </ChoiceButton>
          );
        })}
      </div>
    </div>
  );
}

function YearList({
  first,
  last,
  selected,
  thisYear,
  disabled,
  onPick,
  onBack,
}: {
  first: number;
  last: number;
  selected: number;
  thisYear: number;
  disabled: (year: number) => boolean;
  onPick: (year: number) => void;
  onBack: () => void;
}) {
  const list = useRef<HTMLDivElement | null>(null);
  // Opens with the shown year in the middle of the list.
  useLayoutEffect(() => {
    const box = list.current;
    const target = box?.querySelector<HTMLElement>(`[data-year="${selected}"]`);
    if (box && target) {
      box.scrollTop =
        target.offsetTop - box.clientHeight / 2 + target.offsetHeight / 2;
    }
  }, [selected]);
  const years = Array.from(
    { length: last - first + 1 },
    (_, index) => first + index
  );
  return (
    <div className={CHOOSER_BOX}>
      <ChooserHeading
        label="Choose a year"
        onBack={onBack}
        spoken="Back to the calendar"
      />
      <div
        aria-label="Years"
        className="relative grid min-h-0 flex-1 auto-rows-min grid-cols-4 gap-1 overflow-y-auto overscroll-contain pt-1"
        ref={list}
        role="group"
      >
        {years.map((year) => (
          <ChoiceButton
            current={year === thisYear}
            data-year={year}
            disabled={disabled(year)}
            focusOnMount={year === selected}
            key={year}
            label={`${year}`}
            onPick={() => onPick(year)}
            selected={year === selected}
          >
            {year}
          </ChoiceButton>
        ))}
      </div>
    </div>
  );
}

function ChooserHeading({
  label,
  spoken,
  onBack,
}: {
  label: string;
  spoken: string;
  onBack: () => void;
}) {
  return (
    <div className="flex h-8 items-center">
      <button
        aria-label={spoken}
        className="inline-flex h-8 items-center gap-1 rounded-lg pr-2 pl-1 font-medium text-sm hover:bg-accent focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/40"
        onClick={onBack}
        type="button"
      >
        <ChevronLeft aria-hidden="true" className="size-4" />
        {label}
      </button>
    </div>
  );
}

function ChoiceButton({
  children,
  label,
  selected,
  current,
  disabled,
  focusOnMount,
  onPick,
  className,
  ...rest
}: {
  children: React.ReactNode;
  label: string;
  selected: boolean;
  current: boolean;
  disabled: boolean;
  focusOnMount: boolean;
  onPick: () => void;
  className?: string;
  "data-year"?: number;
}) {
  const ref = useRef<HTMLButtonElement | null>(null);
  // The heading that opened the chooser is gone, so focus moves here.
  useLayoutEffect(() => {
    if (focusOnMount) {
      ref.current?.focus({ preventScroll: true });
    }
  }, [focusOnMount]);
  return (
    <button
      aria-label={label}
      aria-pressed={selected}
      className={cn(
        "h-10 rounded-lg text-sm tabular-nums hover:bg-accent focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/40 disabled:pointer-events-none disabled:opacity-65 md:h-9",
        current && "font-semibold text-primary",
        selected && "bg-primary text-primary-foreground hover:bg-primary/90",
        className
      )}
      disabled={disabled}
      onClick={onPick}
      ref={ref}
      type="button"
      {...rest}
    >
      {children}
    </button>
  );
}
