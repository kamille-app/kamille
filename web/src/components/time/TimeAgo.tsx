import { useEffect, useState } from "react";
import {
  formatAppExact,
  formatRelativeTime,
  relativeTimeRefreshDelay,
  toAppDate,
  type AppDateInput,
} from "@/lib/datetime";

type TimeAgoProps = {
  date: AppDateInput;
  fallback?: string;
  className?: string;
};

export function TimeAgo({ date, fallback = "", className }: TimeAgoProps) {
  const target = toAppDate(date);
  const targetTime = target?.getTime() ?? null;
  const [, setTick] = useState(0);
  const nowMs = Date.now();

  useEffect(() => {
    if (targetTime == null) {
      return;
    }

    let timer = 0;
    const schedule = () => {
      timer = window.setTimeout(
        () => {
          setTick((value) => value + 1);
          schedule();
        },
        relativeTimeRefreshDelay(targetTime, Date.now())
      );
    };

    schedule();
    return () => window.clearTimeout(timer);
  }, [targetTime]);

  if (targetTime == null) {
    if (!fallback) {
      return null;
    }
    return <span className={className}>{fallback}</span>;
  }

  const exact = formatAppExact(targetTime);
  return (
    <time
      className={className}
      dateTime={new Date(targetTime).toISOString()}
      title={exact ?? undefined}
    >
      {formatRelativeTime(new Date(targetTime), new Date(nowMs))}
    </time>
  );
}
