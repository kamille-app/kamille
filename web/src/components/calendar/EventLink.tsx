import type { ReactNode } from "react";
import type { DayEvent } from "@/lib/calendar/days";

/** Opens the event in Google Calendar, or is plain text when it has no link. */
export function EventLink({
  event,
  className,
  linkClassName,
  children,
}: {
  event: DayEvent;
  className: string;
  /** Added only when there is something to open. */
  linkClassName: string;
  children: ReactNode;
}) {
  const title = [event.title, event.time, event.location]
    .filter(Boolean)
    .join(" · ");
  if (!event.url) {
    return (
      <div className={className} title={title}>
        {children}
      </div>
    );
  }
  return (
    <a
      className={`${className} ${linkClassName}`}
      href={event.url}
      rel="noopener noreferrer"
      target="_blank"
      title={title}
    >
      {children}
      <span className="sr-only">(opens Google Calendar in a new tab)</span>
    </a>
  );
}

/** The calendar's colour as a bar, where a task has its round tick. */
export function EventBar({
  color,
  className,
}: {
  color: string | null;
  className: string;
}) {
  return (
    <span
      aria-hidden="true"
      className={`shrink-0 self-stretch rounded-full bg-muted-foreground ${className}`}
      style={color ? { backgroundColor: color } : undefined}
    />
  );
}
