import { formatInTimeZone } from "date-fns-tz";
import type {
  CalendarEventsView,
  CalendarEventView,
} from "@/lib/calendar/types";
import { addDays, formatTime } from "@/lib/tasks/view";

const DAY_MS = 86_400_000;

/** One event as one day shows it. */
export type DayEvent = {
  id: string;
  title: string;
  location: string | null;
  url: string | null;
  /** The calendar's own colour, as Google gives it. */
  color: string | null;
  /** The event fills this whole day, whether or not Google calls it all-day. */
  allDay: boolean;
  /** "All day", "9 AM", or "Until 2 AM" on a day it carries over into. */
  start: string;
  /** As `start`, with the end: "9 AM – 10:30 AM". */
  time: string;
};

export type EventsByDay = ReadonlyMap<string, DayEvent[]>;

type Placed = { day: string; order: string; shown: DayEvent };

function describe(
  event: CalendarEventView,
  color: string | null,
  when: Pick<DayEvent, "allDay" | "start" | "time">
): DayEvent {
  return {
    id: event.id,
    title: event.title ?? (event.busy ? "Busy" : "(No title)"),
    location: event.location,
    url: event.url,
    color,
    ...when,
  };
}

/**
 * Puts each event on every day it covers, from `view.from` to `view.to`.
 * All-day events go by their dates, whatever the zone. Timed ones go by the
 * clock in `view.timeZone`, so one that crosses midnight is on both days, and
 * one that ends at midnight is not on the day that starts then.
 *
 * Days are compared as dates in the zone and never by adding 24 hours, so
 * days of 23 or 25 hours need nothing special.
 */
export function eventsByDay(view: CalendarEventsView): EventsByDay {
  const { from, to, timeZone } = view;
  const colors = new Map(
    view.calendars.map((calendar) => [calendar.id, calendar.color])
  );
  const dayOf = (instant: number) =>
    formatInTimeZone(instant, timeZone, "yyyy-MM-dd");
  const clock = (instant: number) =>
    formatTime(formatInTimeZone(instant, timeZone, "HH:mm"));

  const placed: Placed[] = [];
  const place = (
    event: CalendarEventView,
    firstDay: string,
    lastDay: string,
    order: string,
    when: (day: string) => Pick<DayEvent, "allDay" | "start" | "time">
  ) => {
    const color = colors.get(event.calendarId) ?? null;
    const last = lastDay < to ? lastDay : to;
    for (
      let day = firstDay > from ? firstDay : from;
      day <= last;
      day = addDays(day, 1)
    ) {
      placed.push({ day, order, shown: describe(event, color, when(day)) });
    }
  };

  const wholeDay = { allDay: true, start: "All day", time: "All day" };
  for (const event of view.events) {
    if (event.allDay) {
      place(
        event,
        event.firstDay,
        event.lastDay,
        event.firstDay,
        () => wholeDay
      );
      continue;
    }
    const start = Date.parse(event.startsAt);
    const end = Math.max(start, Date.parse(event.endsAt));
    const firstDay = dayOf(start);
    // The end is not part of the event, so step back from it.
    const lastDay = end > start ? dayOf(end - 1) : firstDay;
    const startsWithDay = end > start && dayOf(start - 1) < firstDay;
    const endsWithDay = dayOf(end) > lastDay;
    const startText = clock(start);
    const endText = clock(end);
    place(event, firstDay, lastDay, event.startsAt, (day) => {
      const fromStart = day > firstDay || startsWithDay;
      const toEnd = day < lastDay || endsWithDay;
      if (fromStart && toEnd) {
        return wholeDay;
      }
      if (day > firstDay) {
        const until = `Until ${endText}`;
        return { allDay: false, start: until, time: until };
      }
      // Past a day long, an end time alone would read as the same day's.
      const time =
        end === start
          ? startText
          : end - start >= DAY_MS
            ? `From ${startText}`
            : `${startText} – ${endText}`;
      return { allDay: false, start: startText, time };
    });
  }

  // All-day first, then by start. The sort is stable, so events that start
  // together keep the order the server gave them.
  placed.sort((left, right) => {
    if (left.shown.allDay !== right.shown.allDay) {
      return left.shown.allDay ? -1 : 1;
    }
    return left.order < right.order ? -1 : left.order > right.order ? 1 : 0;
  });
  const days = new Map<string, DayEvent[]>();
  for (const { day, shown } of placed) {
    const list = days.get(day);
    if (list) {
      list.push(shown);
    } else {
      days.set(day, [shown]);
    }
  }
  return days;
}
