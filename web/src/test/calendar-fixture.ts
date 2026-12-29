import type {
  CalendarEventsView,
  CalendarEventView,
} from "@/lib/calendar/types";

/** An event as the read route sends it. All-day unless `startsAt` is given. */
export function calendarEvent(
  title: string,
  when:
    | { startsAt: string; endsAt: string }
    | { firstDay: string; lastDay?: string },
  rest: Partial<Pick<CalendarEventView, "location" | "url">> = {}
): CalendarEventView {
  const base = {
    id: title,
    calendarId: "main",
    title,
    location: null,
    busy: true,
    status: "confirmed",
    responseStatus: null,
    url: `https://calendar.google.com/event?eid=${encodeURIComponent(title)}`,
    ...rest,
  };
  return "startsAt" in when
    ? { ...base, allDay: false, ...when }
    : {
        ...base,
        allDay: true,
        firstDay: when.firstDay,
        lastDay: when.lastDay ?? when.firstDay,
      };
}

export function calendarAnswer(
  events: CalendarEventView[]
): CalendarEventsView {
  return {
    from: "2026-11-01",
    to: "2027-02-28",
    timeZone: "America/New_York",
    lastSyncedAt: "2026-12-11T12:00:00.000Z",
    calendars: [{ id: "main", name: "Main", color: "#4285f4" }],
    events,
  };
}

/** The connected services of an account with, or without, a calendar. */
export function calendarAccounts(status: string | null) {
  return {
    accounts: [
      { id: "t", providerSlug: "todoist", status: "connected" },
      ...(status ? [{ id: "g", providerSlug: "google-calendar", status }] : []),
    ],
  };
}
