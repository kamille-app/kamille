import {
  keepPreviousData,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useMemo } from "react";
import { type EventsByDay, eventsByDay } from "@/lib/calendar/days";
import {
  type CalendarEventsView,
  WINDOW_DAYS_AHEAD,
  WINDOW_DAYS_BACK,
} from "@/lib/calendar/types";
import { addDays } from "@/lib/tasks/view";
import { readBrowserTimeZone } from "@/lib/training-week/assemble";

/** Every cached events request. Invalidate it after a sync. */
export const CALENDAR_KEY = ["calendar"] as const;

const ACCOUNTS_KEY = ["integrations", "accounts"] as const;

/** The server syncs every 15 minutes, so asking more often gains little. */
const REFETCH_MS = 5 * 60_000;

const NO_EVENTS: EventsByDay = new Map();

export type CalendarView = {
  /** Each day's events. Empty while loading, on a failure, or with none. */
  days: EventsByDay;
  /** The first load of a connected calendar is on its way. */
  pending: boolean;
};

export const NO_CALENDAR: CalendarView = { days: NO_EVENTS, pending: false };

type Accounts = { accounts?: { providerSlug: string; status: string }[] };

/**
 * The signed-in account's calendar events by day, for the whole synced
 * window in one request: every week on the dashboard, Today and Upcoming
 * read the same cached answer.
 *
 * Whether to ask at all comes from the list of connected services, which the
 * server gives without Google Calendar to an account that may not have it.
 * So only an account with a connected calendar ever sends the request.
 *
 * Days run in the browser's time zone, the one the dashboard's week and
 * Tasks' "today" use. `TimeZoneSync` saves that same zone to the account.
 */
export function useCalendar(today: string, enabled = true): CalendarView {
  const queryClient = useQueryClient();
  const accounts = useQuery<Accounts>({
    queryKey: ACCOUNTS_KEY,
    queryFn: async () => {
      const response = await fetch("/api/integrations/accounts");
      if (!response.ok) {
        throw new Error("Failed to fetch accounts");
      }
      return response.json();
    },
    enabled,
    staleTime: REFETCH_MS,
    retry: false,
  });
  const connected =
    enabled &&
    (accounts.data?.accounts ?? []).some(
      (account) =>
        account.providerSlug === "google-calendar" &&
        account.status === "connected"
    );

  const timeZone = readBrowserTimeZone();
  const events = useQuery<CalendarEventsView>({
    queryKey: [...CALENDAR_KEY, today, timeZone],
    queryFn: async () => {
      const params = new URLSearchParams({
        from: addDays(today, -WINDOW_DAYS_BACK),
        to: addDays(today, WINDOW_DAYS_AHEAD),
        tz: timeZone,
      });
      const response = await fetch(`/api/calendar/events?${params}`);
      if (response.status === 404) {
        // The calendar went away since the services were listed. Reading the
        // list again stops the next request.
        void queryClient.invalidateQueries({ queryKey: ACCOUNTS_KEY });
      }
      if (!response.ok) {
        throw new Error("Failed to fetch calendar events");
      }
      return response.json();
    },
    enabled: connected,
    // Past midnight the days already loaded stay up while the new ones load.
    placeholderData: keepPreviousData,
    staleTime: 60_000,
    refetchInterval: REFETCH_MS,
    retry: 1,
  });

  const data = connected ? events.data : undefined;
  const days = useMemo(() => (data ? eventsByDay(data) : NO_EVENTS), [data]);
  return { days, pending: connected && events.isPending };
}
