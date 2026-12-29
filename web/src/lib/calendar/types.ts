/**
 * What `GET /api/calendar/events` answers. Safe to import from client code.
 * Events are private to the account, so `private.test.ts` lists every file
 * that may import from this folder.
 */

/** Days kept behind and ahead of today by each sync. */
export const WINDOW_DAYS_BACK = 14;
export const WINDOW_DAYS_AHEAD = 56;

export type EventBase = {
  id: string;
  calendarId: string;
  /** Null when Google sends no title, as for a free/busy calendar. */
  title: string | null;
  location: string | null;
  busy: boolean;
  status: string;
  /** The owner's answer to the invitation. Null when there is none. */
  responseStatus: string | null;
  /** The event's page in Google Calendar. */
  url: string | null;
};

export type CalendarEventView = EventBase &
  (
    | { allDay: false; startsAt: string; endsAt: string }
    /** Calendar dates, both included: a one-day event has the same twice. */
    | { allDay: true; firstDay: string; lastDay: string }
  );

export type CalendarEventsView = {
  from: string;
  to: string;
  timeZone: string;
  lastSyncedAt: string | null;
  /** The selected calendars. Empty when none is connected. */
  calendars: { id: string; name: string; color: string | null }[];
  /** All-day events first, then timed ones by start. */
  events: CalendarEventView[];
};
