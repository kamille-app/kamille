import { ChevronDown, ChevronLeft, ChevronRight } from "lucide-react";
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { EventList } from "@/components/calendar/EventList";
import type { CalendarView } from "@/components/calendar/use-calendar";
import { DatePickerShell } from "@/components/date-time/DatePicker";
import { dateFromDay, dayFromDate } from "@/components/date-time/clock";
import { DUE_TONE_CLASS } from "@/components/tasks/DueDate";
import { Group } from "@/components/tasks/Group";
import { ReschedulePicker } from "@/components/tasks/ReschedulePicker";
import { Calendar } from "@/components/ui/calendar";
import type { TaskItem } from "@/lib/tasks/types";
import {
  laterDay,
  monthTitle,
  startOfWeek,
  upcomingDays,
  upcomingDayTitle,
  weekDays,
  weekdayName,
} from "@/lib/tasks/upcoming";
import { addDays, dueTone, groupByDueDate } from "@/lib/tasks/view";
import { cn } from "@/lib/utils";

/** How long a jump's smooth scroll keeps the strip from following the page. */
const JUMP_QUIET_MS = 900;

/**
 * Todoist's Upcoming: overdue tasks, then every day from today with a week
 * strip above that stays in view. Tap a day to go to it, step a week at a
 * time, or pick any later day from the month. The strip follows the list
 * as it scrolls.
 */
export function UpcomingView({
  items,
  today,
  weekStartsOn,
  calendar,
  renderTasks,
  renderAdd,
}: {
  items: TaskItem[];
  today: string;
  /** 0 for Sunday to 6 for Saturday. */
  weekStartsOn: number;
  /** Events, shown above each day's tasks and never counted as tasks. */
  calendar: CalendarView;
  /** A day's tasks as a tree, in the order given. */
  renderTasks: (tasks: TaskItem[]) => ReactNode;
  /** The "+ Add task" row at the bottom of a day, due that day. */
  renderAdd?: (day: string, title: string) => ReactNode;
}) {
  const overdue = items.filter((task) => task.due && task.due.date < today);
  const byDay = useMemo(
    () =>
      new Map(
        groupByDueDate(
          items.filter((task) => task.due && task.due.date >= today)
        ).map((group) => [group.date, group.tasks])
      ),
    [items, today]
  );
  const thisWeek = startOfWeek(today, weekStartsOn);
  const [weekStart, setWeekStart] = useState(thisWeek);
  const [selected, setSelected] = useState(today);
  // Every day gets a heading through the furthest week jumped to, so the
  // day picked is always there to scroll to. It only grows, so the list
  // doesn't shift under a scroll back up.
  const [everyDayThrough, setEveryDayThrough] = useState(() =>
    addDays(thisWeek, 6)
  );
  const [jump, setJump] = useState<{ day: string; count: number } | null>(null);
  const [monthOpen, setMonthOpen] = useState(false);
  const header = useRef<HTMLDivElement | null>(null);
  const list = useRef<HTMLDivElement | null>(null);
  const quietUntil = useRef(0);

  // A new day (past midnight) starts the strip again at this week.
  useEffect(() => {
    setWeekStart(startOfWeek(today, weekStartsOn));
    setSelected(today);
  }, [today, weekStartsOn]);

  const days = upcomingDays(today, everyDayThrough, [
    ...byDay.keys(),
    ...calendar.days.keys(),
  ]);

  const jumpTo = (target: string) => {
    const day = target < today ? today : target;
    const start = startOfWeek(day, weekStartsOn);
    setWeekStart(start);
    setSelected(day);
    setEveryDayThrough((through) => laterDay(through, addDays(start, 6)));
    setJump((previous) => ({ day, count: (previous?.count ?? 0) + 1 }));
  };

  // Scroll to the day jumped to, once its heading is on the page. Today
  // goes to the top of the list, overdue tasks included.
  useEffect(() => {
    if (!jump || !list.current) {
      return;
    }
    const target =
      jump.day === today
        ? (list.current.firstElementChild as HTMLElement | null)
        : list.current.querySelector<HTMLElement>(`[data-day="${jump.day}"]`);
    if (!target) {
      return;
    }
    const strip = header.current;
    if (strip) {
      const top = Number.parseFloat(getComputedStyle(strip).top) || 0;
      target.style.scrollMarginTop = `${top + strip.offsetHeight + 8}px`;
    }
    quietUntil.current = Date.now() + JUMP_QUIET_MS;
    const still = window.matchMedia?.(
      "(prefers-reduced-motion: reduce)"
    )?.matches;
    target.scrollIntoView?.({
      block: "start",
      behavior: still ? "auto" : "smooth",
    });
  }, [jump, today]);

  // The strip follows the list: the day whose heading has reached the strip
  // is the one picked.
  useEffect(() => {
    let frame = 0;
    const follow = () => {
      frame = 0;
      const strip = header.current;
      const box = list.current;
      if (!strip || !box || Date.now() < quietUntil.current) {
        return;
      }
      const line = strip.getBoundingClientRect().bottom + 12;
      let current = today;
      for (const heading of box.querySelectorAll<HTMLElement>("[data-day]")) {
        if (heading.getBoundingClientRect().top > line) {
          break;
        }
        current = heading.dataset.day ?? current;
      }
      setSelected(current);
      setWeekStart(startOfWeek(current, weekStartsOn));
    };
    const onScroll = () => {
      if (!frame) {
        frame = requestAnimationFrame(follow);
      }
    };
    window.addEventListener("scroll", onScroll, {
      capture: true,
      passive: true,
    });
    return () => {
      window.removeEventListener("scroll", onScroll, { capture: true });
      cancelAnimationFrame(frame);
    };
  }, [today, weekStartsOn]);

  const week = weekDays(weekStart);
  const taskDates = useMemo(
    () => [...byDay.keys()].map((day) => dateFromDay(day)),
    [byDay]
  );

  return (
    <>
      {/* Sticks to the top of the window, or on phones to the bottom of the
          page's bar, where the strip above it fills the bar's round corners.
          iPhones can't fix a background to the window, so there it is plain. */}
      <div
        className="page-backdrop before:page-backdrop sticky top-[calc(3.75rem+2px)] z-20 flex flex-col gap-1 pt-1 before:absolute before:inset-x-0 before:bottom-full before:h-4 lg:top-0 lg:-mt-2 lg:pt-3 lg:before:hidden supports-[-webkit-touch-callout:none]:bg-none supports-[-webkit-touch-callout:none]:before:bg-none"
        data-slot="upcoming-strip"
        ref={header}
      >
        <div className="flex items-center justify-between gap-2">
          <DatePickerShell
            onOpenChange={setMonthOpen}
            open={monthOpen}
            title="Go to a day"
            trigger={
              <button
                aria-label={`${monthTitle(selected)}. Go to a day`}
                className="-ml-2 inline-flex h-9 items-center gap-1 rounded-lg px-2 font-semibold text-sm hover:bg-accent focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/40"
                type="button"
              >
                {monthTitle(selected)}
                <ChevronDown
                  aria-hidden="true"
                  className="size-4 text-muted-foreground"
                />
              </button>
            }
          >
            <Calendar
              className="w-full bg-transparent p-2 [--cell-size:--spacing(9)] md:[--cell-size:--spacing(8)]"
              classNames={{
                root: "mx-auto w-full max-w-80",
                today: "font-semibold text-primary",
              }}
              defaultMonth={dateFromDay(selected)}
              disabled={{ before: dateFromDay(today) }}
              mode="single"
              modifiers={{ hasTasks: taskDates }}
              modifiersClassNames={{
                hasTasks:
                  "after:-translate-x-1/2 after:pointer-events-none after:absolute after:bottom-0.5 after:left-1/2 after:size-1 after:rounded-full after:bg-muted-foreground/70",
              }}
              onSelect={(picked) => {
                if (picked) {
                  setMonthOpen(false);
                  jumpTo(dayFromDate(picked));
                }
              }}
              selected={dateFromDay(selected)}
              startMonth={dateFromDay(today)}
              today={dateFromDay(today)}
            />
          </DatePickerShell>
          <div className="flex items-center rounded-lg border border-border/70">
            <button
              aria-label="Previous week"
              className="inline-flex size-8 items-center justify-center rounded-l-lg hover:bg-accent disabled:pointer-events-none disabled:opacity-65"
              disabled={weekStart <= thisWeek}
              onClick={() => jumpTo(addDays(weekStart, -7))}
              type="button"
            >
              <ChevronLeft aria-hidden="true" className="size-4" />
            </button>
            <button
              aria-label="Go to today"
              className="h-8 border-border/70 border-x px-3 font-medium text-sm hover:bg-accent"
              onClick={() => jumpTo(today)}
              type="button"
            >
              Today
            </button>
            <button
              aria-label="Next week"
              className="inline-flex size-8 items-center justify-center rounded-r-lg hover:bg-accent"
              onClick={() => jumpTo(addDays(weekStart, 7))}
              type="button"
            >
              <ChevronRight aria-hidden="true" className="size-4" />
            </button>
          </div>
        </div>
        <div
          aria-label="Week"
          className="grid grid-cols-7 border-border/60 border-b pb-1"
          role="group"
        >
          {week.map((day) => {
            const past = day < today;
            const isToday = day === today;
            const isSelected = day === selected;
            const count = byDay.get(day)?.length ?? 0;
            const tone = dueTone({ date: day, time: null }, today);
            return (
              <button
                aria-current={isToday ? "date" : undefined}
                aria-pressed={isSelected}
                className={cn(
                  "flex min-w-0 flex-col items-center gap-0.5 rounded-lg py-1 text-sm hover:bg-accent disabled:pointer-events-none",
                  past ? "text-muted-foreground/70" : "text-muted-foreground",
                  isSelected && "font-semibold text-foreground"
                )}
                data-day-cell={day}
                disabled={past}
                key={day}
                onClick={() => jumpTo(day)}
                type="button"
              >
                <span className="sr-only">
                  {`${upcomingDayTitle(day, today)}${count ? `, ${count} ${count === 1 ? "task" : "tasks"}` : ""}`}
                </span>
                <span aria-hidden className="flex items-center gap-1">
                  <span className="text-xs sm:text-sm">
                    <span className="sm:hidden">{weekdayName(day, true)}</span>
                    <span className="hidden sm:inline">{weekdayName(day)}</span>
                  </span>
                  <span
                    className={cn(
                      "hidden rounded-md px-1 sm:inline",
                      isToday && "bg-primary text-primary-foreground"
                    )}
                  >
                    {Number(day.slice(8))}
                  </span>
                </span>
                <span
                  aria-hidden
                  className={cn(
                    "rounded-md px-1.5 sm:hidden",
                    isToday && "bg-primary text-primary-foreground"
                  )}
                >
                  {Number(day.slice(8))}
                </span>
                <span
                  aria-hidden="true"
                  className={cn(
                    "size-1 rounded-full",
                    count > 0 ? cn(DUE_TONE_CLASS[tone], "bg-current") : ""
                  )}
                />
              </button>
            );
          })}
        </div>
      </div>
      <div className="flex flex-col gap-4" ref={list}>
        {overdue.length > 0 ? (
          <Group
            action={<ReschedulePicker tasks={overdue} today={today} />}
            title="Overdue"
            tone="destructive"
          >
            {renderTasks(overdue)}
          </Group>
        ) : null}
        {days.map((day) => {
          const tasks = byDay.get(day);
          const title = upcomingDayTitle(day, today);
          return (
            <section aria-label={title} data-day={day} key={day}>
              <Group title={title}>
                <EventList
                  events={calendar.days.get(day)}
                  pending={calendar.pending && day === today}
                />
                {tasks ? renderTasks(tasks) : null}
                {renderAdd?.(day, title)}
              </Group>
            </section>
          );
        })}
      </div>
    </>
  );
}
