import type { LogEntry } from "@/components/nutrition/types";

export type TimelineRow =
  | { kind: "hour"; hour: number; entries: LogEntry[] }
  | { kind: "gap"; start: number; end: number };

export function hourLabel(hour: number): string {
  const suffix = hour < 12 ? "AM" : "PM";
  const clock = hour % 12 || 12;
  return `${clock}:00 ${suffix}`;
}

/** "8 AM", "noon" or "midnight". */
export function shortHour(hour: number): string {
  if (hour === 12) {
    return "noon";
  }
  return hour === 0 ? "midnight" : `${hour % 12} ${hour < 12 ? "AM" : "PM"}`;
}

/** "10 AM to noon", "6 to 7 AM", or one hour's own name. */
export function hourRange(start: number, end: number): string {
  if (start === end) {
    return shortHour(start);
  }
  const [from, to] = [shortHour(start), shortHour(end)];
  const half = from.slice(-2);
  return half === to.slice(-2) && (half === "AM" || half === "PM")
    ? `${from.slice(0, -3)} to ${to}`
    : `${from} to ${to}`;
}

export function hoursBetween(start: number, end: number): number[] {
  return Array.from({ length: end - start + 1 }, (_, index) => start + index);
}

export type DayTimeline = {
  /** From the first hour with food to the last, with the empty hours between. */
  rows: TimelineRow[];
  /** The empty hours of the day before the first food, and after the last. */
  earlier: { start: number; end: number } | null;
  later: { start: number; end: number } | null;
};

/**
 * The daily food log, hour by hour. Every run of empty hours folds into one
 * gap row, and the ones around the food are kept apart so that the log starts
 * with food. A day without food is one gap.
 */
export function dayTimeline(
  entries: LogEntry[],
  { startHour, endHour }: { startHour: number; endHour: number }
): DayTimeline {
  const grouped = new Map<number, LogEntry[]>();
  for (const entry of entries) {
    const list = grouped.get(entry.loggedHour) ?? [];
    list.push(entry);
    grouped.set(entry.loggedHour, list);
  }
  if (grouped.size === 0) {
    return {
      rows: [{ kind: "gap", start: startHour, end: endHour }],
      earlier: null,
      later: null,
    };
  }
  const first = Math.min(...grouped.keys());
  const last = Math.max(...grouped.keys());
  const rows: TimelineRow[] = [];
  for (const hour of hoursBetween(first, last)) {
    const hourEntries = grouped.get(hour);
    const previous = rows.at(-1);
    if (hourEntries) {
      rows.push({ kind: "hour", hour, entries: hourEntries });
    } else if (previous?.kind === "gap") {
      previous.end = hour;
    } else {
      rows.push({ kind: "gap", start: hour, end: hour });
    }
  }
  return {
    rows,
    earlier: startHour < first ? { start: startHour, end: first - 1 } : null,
    later: last < endHour ? { start: last + 1, end: endHour } : null,
  };
}
