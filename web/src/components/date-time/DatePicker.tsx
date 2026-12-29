import { usePhoneWidth } from "@/hooks/use-phone-width";
import { Slot } from "@radix-ui/react-slot";
import {
  CalendarDays,
  ChevronDown,
  ChevronRight,
  CircleSlash,
  Clock,
  X,
} from "lucide-react";
import {
  type ComponentProps,
  type KeyboardEvent,
  type ReactElement,
  type ReactNode,
  type Ref,
  useEffect,
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
} from "react";
import { Button } from "@/components/ui/button";
import { Calendar } from "@/components/ui/calendar";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetTitle,
} from "@/components/ui/sheet";
import { cn } from "@/lib/utils";
import { dateFromDay, dayFromDate, dayInWords, formatClock } from "./clock";
import { MonthYearChooser } from "./MonthYearChooser";
import { TimeField, type TimeFieldHandle } from "./TimeField";

/**
 * The app's date picker: a typed date, quick picks, a calendar and, when
 * asked for, a time. A popover on wider screens and a bottom sheet on
 * phones. Pages bring their own quick picks and typed-date reading.
 */

export type QuickPick = {
  key: string;
  label: string;
  date: string;
  icon?: ReactNode;
};

/**
 * A setting under the calendar, such as a repeat rule: a compact row that
 * shows its value and opens its field when clicked.
 */
export type PanelSetting = {
  key: string;
  label: string;
  icon: ReactNode;
  /** The value in words, such as "None" or "every monday". */
  summary: ReactNode;
  /** The field, shown while the row is open. Enter in it calls `done`. */
  render: (done: () => void) => ReactNode;
};

export type DatePickerPanelHandle = {
  /** Takes in a time still being typed, as leaving its field would. */
  flush: () => void;
};

export type DatePickerPanelProps = {
  /** The chosen day, YYYY-MM-DD, or null. */
  value: string | null;
  today: string;
  /**
   * A day was picked (a quick pick, typed date or the calendar), or null
   * for the "no date" row. The owner closes the picker, as Todoist does.
   */
  onPick: (day: string | null) => void;
  quickPicks?: QuickPick[];
  /** Reads typed text into a day; without it there's no typing row. */
  parseTyped?: (text: string) => string | null;
  /** What typed text can say, shown when it can't be read. */
  typedHint?: string;
  /** A short note beside a quick pick, such as "Fri". */
  describeDay?: (day: string) => string;
  /** The row that takes the date away; null hides it. */
  clearLabel?: string | null;
  /** Days before today can't be picked. */
  disablePast?: boolean;
  /**
   * Adds a Time row. `day` is the day the time goes with: the chosen day,
   * or today when a time is set with no day yet. "No time" with no day
   * leaves the day empty (null).
   */
  time?: {
    value: string | null;
    onChange: (time: string | null, day: string | null) => void;
  };
  /** More rows after Time, such as Repeat. */
  settings?: PanelSetting[];
  /** The Done button, shown while a Time or other row is open. */
  onDone?: () => void;
  ref?: Ref<DatePickerPanelHandle>;
};

export function DatePickerPanel({
  value,
  today,
  onPick,
  quickPicks = [],
  parseTyped,
  typedHint = 'Try "fri", "next week" or "dec 20".',
  describeDay,
  clearLabel = "No date",
  disablePast = false,
  time,
  settings = [],
  onDone,
  ref,
}: DatePickerPanelProps) {
  const [typed, setTyped] = useState("");
  const [openRow, setOpenRow] = useState<string | null>(null);
  const timeField = useRef<TimeFieldHandle | null>(null);
  const end = useRef<HTMLDivElement | null>(null);
  // An opened row grows the picker: bring its field and Done into view.
  useEffect(() => {
    if (openRow) {
      const frame = requestAnimationFrame(() =>
        end.current?.scrollIntoView?.({ block: "nearest" })
      );
      return () => cancelAnimationFrame(frame);
    }
  }, [openRow]);
  const flush = () => timeField.current?.flush();
  useImperativeHandle(ref, () => ({ flush }));
  const done = () => {
    flush();
    onDone?.();
  };
  const rows: PanelSetting[] = [
    ...(time
      ? [
          {
            key: "time",
            label: "Time",
            icon: <Clock aria-hidden="true" className="size-4" />,
            summary: time.value ? formatClock(time.value) : "None",
            render: (finish: () => void) => (
              <TimeField
                autoFocus={!coarsePointer()}
                onChange={(next) =>
                  time.onChange(next, next === null ? value : (value ?? today))
                }
                onEnter={finish}
                ref={timeField}
                value={time.value}
              />
            ),
          },
        ]
      : []),
    ...settings,
  ];
  const typedDay = parseTyped && typed.trim() ? parseTyped(typed) : null;
  const [month, setMonth] = useState(() => dateFromDay(value ?? today));
  // The calendar heading opens a month and year chooser in its place.
  const [choosing, setChoosing] = useState(false);
  const calendarBox = useRef<HTMLDivElement | null>(null);
  const backToHeading = useRef(false);
  useEffect(() => {
    if (!choosing && backToHeading.current) {
      backToHeading.current = false;
      calendarBox.current
        ?.querySelector<HTMLElement>("[data-caption-button]")
        ?.focus({ preventScroll: true });
    }
  }, [choosing]);
  const calendarComponents = useMemo(
    () => ({
      CaptionLabel: ({ children }: { children?: ReactNode }) => (
        <CaptionButton onClick={() => setChoosing(true)}>
          {children}
        </CaptionButton>
      ),
    }),
    []
  );

  // Show the chosen day's month when the day changes from outside.
  useEffect(() => {
    setMonth(dateFromDay(value ?? today));
    setChoosing(false);
  }, [value, today]);

  return (
    <div className="flex flex-col" ref={calendarBox}>
      {parseTyped ? (
        <form
          className="border-border/60 border-b"
          onSubmit={(event) => {
            event.preventDefault();
            // The picker sits in a portal, but React still bubbles the
            // submit to a form the field is in, which must not send.
            event.stopPropagation();
            if (typedDay) {
              setTyped("");
              onPick(typedDay);
            }
          }}
        >
          <input
            aria-label="Type a date"
            autoComplete="off"
            className="h-11 w-full bg-transparent px-3 text-base outline-none placeholder:text-muted-foreground md:text-sm"
            onChange={(event) => setTyped(event.target.value)}
            placeholder="Type a date"
            value={typed}
          />
          {typed.trim() ? (
            typedDay ? (
              <PickRow
                hint={describeDay?.(typedDay)}
                icon={<CalendarDays className="size-4 text-primary" />}
                label={dayInWords(typedDay, today)}
                onPick={() => {
                  setTyped("");
                  onPick(typedDay);
                }}
              />
            ) : (
              <p className="px-3 pb-2.5 text-muted-foreground text-xs">
                {typedHint}
              </p>
            )
          ) : null}
        </form>
      ) : null}
      {quickPicks.length > 0 || clearLabel ? (
        <div className="border-border/60 border-b p-1">
          {quickPicks.map((quick) => (
            <PickRow
              hint={describeDay?.(quick.date)}
              icon={quick.icon}
              key={quick.key}
              label={quick.label}
              onPick={() => onPick(quick.date)}
              selected={quick.date === value}
            />
          ))}
          {clearLabel ? (
            <PickRow
              icon={<CircleSlash className="size-4 text-muted-foreground" />}
              label={clearLabel}
              onPick={() => onPick(null)}
            />
          ) : null}
        </div>
      ) : null}
      {choosing ? (
        <MonthYearChooser
          disablePast={disablePast}
          month={month}
          onCancel={() => {
            backToHeading.current = true;
            setChoosing(false);
          }}
          onChoose={(next) => {
            backToHeading.current = true;
            setMonth(next);
            setChoosing(false);
          }}
          today={dateFromDay(today)}
        />
      ) : (
        <Calendar
          className="w-full bg-transparent p-2 [--cell-size:--spacing(9)] md:[--cell-size:--spacing(8)]"
          classNames={{
            root: "mx-auto w-full max-w-80",
            // Today is marked by its number alone, so a chosen today shows
            // just the round highlight, with no square behind it.
            today: "font-semibold text-primary",
          }}
          components={calendarComponents}
          disabled={disablePast ? { before: dateFromDay(today) } : undefined}
          mode="single"
          month={month}
          onMonthChange={setMonth}
          onSelect={(picked) => {
            if (picked) {
              onPick(dayFromDate(picked));
            }
          }}
          selected={value ? dateFromDay(value) : undefined}
          today={dateFromDay(today)}
        />
      )}
      {rows.length > 0 ? (
        <div className="border-border/60 border-t p-1">
          {rows.map((row) => {
            const open = openRow === row.key;
            return (
              <div key={row.key}>
                <button
                  aria-expanded={open}
                  className="flex h-10 w-full items-center gap-3 rounded-xl px-2.5 text-left text-sm hover:bg-accent focus-visible:bg-accent focus-visible:outline-none md:h-9"
                  onClick={() => {
                    flush();
                    setOpenRow(open ? null : row.key);
                  }}
                  type="button"
                >
                  <span className="text-muted-foreground">{row.icon}</span>
                  <span className="font-medium">{row.label}</span>
                  <span className="ml-auto min-w-0 truncate text-muted-foreground">
                    {row.summary}
                  </span>
                  <ChevronRight
                    aria-hidden="true"
                    className={cn(
                      "size-4 shrink-0 text-muted-foreground transition-transform",
                      open && "rotate-90"
                    )}
                  />
                </button>
                {open ? (
                  <div className="px-2 pt-1 pb-2">{row.render(done)}</div>
                ) : null}
              </div>
            );
          })}
        </div>
      ) : null}
      {openRow && onDone ? (
        <div
          className="flex justify-end border-border/60 border-t p-2"
          ref={end}
        >
          <Button onClick={done} size="sm" type="button">
            Done
          </Button>
        </div>
      ) : null}
    </div>
  );
}

/**
 * The calendar's "December 2026" heading, as a button that opens the month
 * and year chooser, so going back years takes a few taps.
 */
function CaptionButton({
  children,
  onClick,
}: {
  children?: ReactNode;
  onClick: () => void;
}) {
  return (
    <button
      aria-label={`${typeof children === "string" ? `${children}. ` : ""}Choose month and year`}
      data-caption-button=""
      // Above the month arrows, which span the heading's row.
      className="relative z-10 inline-flex h-8 items-center gap-1 rounded-lg px-2 font-medium text-sm hover:bg-accent focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/40"
      onClick={onClick}
      type="button"
    >
      <span aria-live="polite" role="status">
        {children}
      </span>
      <ChevronDown
        aria-hidden="true"
        className="size-3.5 text-muted-foreground"
      />
    </button>
  );
}

function coarsePointer(): boolean {
  return (
    typeof window !== "undefined" &&
    Boolean(window.matchMedia?.("(pointer: coarse)")?.matches)
  );
}

function PickRow({
  icon,
  label,
  hint,
  selected,
  onPick,
}: {
  icon?: ReactNode;
  label: string;
  hint?: string;
  selected?: boolean;
  onPick: () => void;
}) {
  return (
    <button
      aria-pressed={selected}
      className={cn(
        "flex h-10 w-full items-center gap-3 rounded-xl px-2.5 text-left text-sm hover:bg-accent focus-visible:bg-accent focus-visible:outline-none md:h-9",
        selected && "bg-primary/10"
      )}
      onClick={onPick}
      type="button"
    >
      {icon ?? <CalendarDays className="size-4 text-muted-foreground" />}
      <span className="flex-1 font-medium">{label}</span>
      {hint && hint !== label ? (
        <span className="text-muted-foreground text-xs">{hint}</span>
      ) : null}
    </button>
  );
}

/**
 * Holds the panel: a popover under its trigger on wider screens, a bottom
 * sheet on phones. Escape or a tap outside closes only the picker, and
 * focus goes back to the trigger.
 */
export function DatePickerShell({
  open,
  onOpenChange,
  trigger,
  title,
  description,
  align = "start",
  side = "bottom",
  modal = false,
  children,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** One focusable element, such as a button. */
  trigger: ReactElement;
  /** Names the picker for screen readers, and heads the phone sheet. */
  title: string;
  description?: string;
  align?: "start" | "center" | "end";
  /** Where the popover opens on wider screens; beside the trigger can fit more. */
  side?: "top" | "right" | "bottom" | "left";
  /**
   * The popover keeps the page from being used while it is open, so a tap
   * outside closes only the picker, not a dialog or sheet it opened from.
   * Phones always get a modal sheet.
   */
  modal?: boolean;
  children: ReactNode;
}) {
  const phone = usePhoneWidth();
  // The picker sits in a portal, but React still bubbles its keys to the
  // page: Escape closes the picker alone, not a panel it opened from.
  const keepEscape = (event: KeyboardEvent<HTMLElement>) => {
    if (event.key === "Escape") {
      event.stopPropagation();
    }
  };
  if (phone) {
    return (
      <>
        <Slot onClick={() => onOpenChange(true)}>{trigger}</Slot>
        <Sheet onOpenChange={onOpenChange} open={open}>
          <SheetContent
            aria-describedby={undefined}
            aria-label={title}
            className="max-h-[calc(100dvh-1rem)] gap-0 overflow-y-auto pb-[env(safe-area-inset-bottom)]"
            onKeyDown={keepEscape}
            onOpenAutoFocus={(event) => event.preventDefault()}
            side="bottom"
          >
            <div className="px-4 pt-4 pb-1">
              <SheetTitle className="text-base">{title}</SheetTitle>
              {description ? (
                <SheetDescription>{description}</SheetDescription>
              ) : null}
            </div>
            {children}
          </SheetContent>
        </Sheet>
      </>
    );
  }
  return (
    <Popover modal={modal} onOpenChange={onOpenChange} open={open}>
      <PopoverTrigger asChild>{trigger}</PopoverTrigger>
      <PopoverContent
        align={align}
        aria-label={title}
        side={side}
        className="max-h-(--radix-popover-content-available-height) w-[min(18rem,calc(100vw-1.5rem))] overflow-y-auto overscroll-contain p-0"
        collisionPadding={12}
        onKeyDown={keepEscape}
        onOpenAutoFocus={(event) => {
          // Touch screens would open the keyboard over the list.
          if (window.matchMedia?.("(pointer: coarse)")?.matches) {
            event.preventDefault();
          }
        }}
        role="dialog"
      >
        {children}
      </PopoverContent>
    </Popover>
  );
}

/**
 * A pill that shows a day in words with a calendar icon, "Date" when
 * there's none, and an × to clear it. Pass it to `DatePickerShell` as the
 * trigger; the × sits beside it.
 */
export function DateChip({
  day,
  today,
  time,
  placeholder = "Date",
  label,
  onClear,
  className,
  ...props
}: ComponentProps<"button"> & {
  day: string | null;
  today: string;
  /** Shown after the day, such as "8 PM". */
  time?: string | null;
  placeholder?: string;
  /** The accessible name, such as "Due date". */
  label: string;
  onClear?: () => void;
}) {
  const words = day ? dayInWords(day, today) : null;
  return (
    <span
      className={cn(
        "inline-flex h-9 items-center rounded-full border border-border/70 bg-background/40 text-sm",
        !day && "text-muted-foreground",
        className
      )}
    >
      <button
        aria-label={
          words ? `${label}: ${words}${time ? ` ${time}` : ""}` : label
        }
        className={cn(
          "inline-flex h-full items-center gap-1.5 rounded-full px-3 hover:bg-accent focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/40",
          day && onClear && "pr-1.5"
        )}
        type="button"
        {...props}
      >
        <CalendarDays
          aria-hidden="true"
          className={cn("size-4", day ? "text-primary" : undefined)}
        />
        <span>{words ? `${words}${time ? ` ${time}` : ""}` : placeholder}</span>
      </button>
      {day && onClear ? (
        <button
          aria-label={`Clear ${label.toLowerCase()}`}
          className="mr-1 grid size-7 place-items-center rounded-full text-muted-foreground hover:bg-accent hover:text-foreground focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/40"
          onClick={onClear}
          type="button"
        >
          <X className="size-3.5" />
        </button>
      ) : null}
    </span>
  );
}
