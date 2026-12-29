import type { ReactNode } from "react";
import { Card } from "@/components/ui/card";

type FeedDaySectionProps = {
  dayKey: string;
  label: string;
  detail: string | null;
  count: number;
  /** Replaces the activity count, such as "2 activities · 1 update". */
  summary?: string;
  children: ReactNode;
};

/** A day of the Feed: a heading, then that day's rows in one card. */
export function FeedDaySection({
  dayKey,
  label,
  detail,
  count,
  summary,
  children,
}: FeedDaySectionProps) {
  const headingId = `feed-day-${dayKey}`;
  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-2">
      <div className="flex flex-wrap items-baseline gap-x-2 px-1">
        <h2
          className="whitespace-nowrap font-semibold text-base"
          id={headingId}
        >
          {label}
        </h2>
        {detail ? (
          <span className="whitespace-nowrap text-muted-foreground text-sm">
            {detail}
          </span>
        ) : null}
        <span className="metric whitespace-nowrap text-muted-foreground text-xs min-[360px]:ml-auto">
          {summary ?? (count === 1 ? "1 activity" : `${count} activities`)}
        </span>
      </div>
      <Card className="gap-0 divide-y divide-border/70 overflow-hidden py-0">
        {children}
      </Card>
    </section>
  );
}
