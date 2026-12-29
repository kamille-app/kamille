import { useState } from "react";
import { EventBar, EventLink } from "@/components/calendar/EventLink";
import { Skeleton } from "@/components/ui/skeleton";
import type { DayEvent } from "@/lib/calendar/days";

/** Events a day on the dashboard shows before "+N more". */
export const DAY_EVENT_LIMIT = 3;

/**
 * One dashboard day's events, compact enough for a narrow column: the title,
 * then the start time and place under it.
 */
export function DayEvents({
  events,
  pending = false,
}: {
  events: DayEvent[];
  pending?: boolean;
}) {
  const [open, setOpen] = useState(false);
  if (pending) {
    return <Skeleton className="h-10 w-full" data-testid="events-pending" />;
  }
  if (events.length === 0) {
    return null;
  }
  // A lone "+1 more" would take the room the event itself needs.
  const folds = events.length > DAY_EVENT_LIMIT + 1;
  const shown = folds && !open ? events.slice(0, DAY_EVENT_LIMIT) : events;
  return (
    <div className="flex min-w-0 flex-col gap-1" data-testid="day-events">
      <ul aria-label="Events" className="flex min-w-0 flex-col gap-1">
        {shown.map((event) => (
          <li className="min-w-0" key={event.id}>
            <EventLink
              className="flex min-w-0 gap-1.5 rounded-md py-0.5 pr-1 text-xs leading-4"
              event={event}
              linkClassName="outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
            >
              <EventBar className="w-0.75" color={event.color} />
              <span className="min-w-0 flex-1">
                <span className="block truncate text-foreground">
                  {event.title}
                </span>
                <span className="block truncate text-muted-foreground">
                  {event.start}
                  {event.location ? ` · ${event.location}` : null}
                </span>
              </span>
            </EventLink>
          </li>
        ))}
      </ul>
      {folds ? (
        <button
          aria-expanded={open}
          className="self-start rounded-md px-1.5 py-0.5 text-muted-foreground text-xs leading-4 outline-none hover:bg-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
          onClick={() => setOpen((value) => !value)}
          type="button"
        >
          {open ? "Show less" : `+${events.length - DAY_EVENT_LIMIT} more`}
        </button>
      ) : null}
    </div>
  );
}
