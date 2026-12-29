import { MapPin } from "lucide-react";
import { EventBar, EventLink } from "@/components/calendar/EventLink";
import { Skeleton } from "@/components/ui/skeleton";
import type { DayEvent } from "@/lib/calendar/days";

/**
 * A day's events above its tasks. Laid out like task rows so the text lines
 * up, with a coloured bar where a task has its tick: there is nothing to
 * complete, open here or drag.
 */
export function EventList({
  events,
  pending = false,
}: {
  events: DayEvent[] | undefined;
  pending?: boolean;
}) {
  if (pending) {
    return (
      <Skeleton className="my-2.5 ml-7 h-9" data-testid="events-pending" />
    );
  }
  if (!events || events.length === 0) {
    return null;
  }
  return (
    <ul
      aria-label="Events"
      className="divide-y divide-border/60 border-border/60 border-b"
    >
      {events.map((event) => (
        <li key={event.id}>
          <EventLink
            className="flex items-start gap-2 py-2.5"
            event={event}
            linkClassName="outline-none hover:bg-accent/40 focus-visible:bg-accent/40"
          >
            <span className="w-5 shrink-0" />
            <span className="flex w-5 shrink-0 justify-center self-stretch py-0.5">
              <EventBar className="w-1" color={event.color} />
            </span>
            <span className="min-w-0 flex-1">
              <span className="block break-words text-sm">{event.title}</span>
              <span className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-muted-foreground text-xs">
                <span className="tabular-nums">{event.time}</span>
                {event.location ? (
                  <span className="inline-flex min-w-0 items-center gap-1">
                    <MapPin aria-hidden="true" className="size-3 shrink-0" />
                    <span className="min-w-0 break-words">
                      {event.location}
                    </span>
                  </span>
                ) : null}
              </span>
            </span>
          </EventLink>
        </li>
      ))}
    </ul>
  );
}
