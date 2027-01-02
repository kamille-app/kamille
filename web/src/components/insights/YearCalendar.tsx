import {
  type KeyboardEvent,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { monthName } from "@/components/github/github-view";
import { MeasureSelect } from "@/components/insights/PairExplorer";
import { Finding, Section } from "@/components/insights/Section";
import { Card, CardContent } from "@/components/ui/card";
import { formatAppChartDay } from "@/lib/datetime";
import {
  shadeOf,
  type Shades,
  shadesFor,
  usual,
  weekendSentence,
} from "@/lib/insights/compare";
import { MEASURES, type MeasureKey } from "@/lib/insights/measures";
import {
  daysBetween,
  type InsightsData,
  lastDay,
  valueOn,
} from "@/lib/insights/series";
import {
  addCalendarDays,
  mondayOnOrBefore,
} from "@/lib/training-week/assemble";
import { cn } from "@/lib/utils";

const WEEKS = 53;

/** The same shades as the GitHub calendar. */
const SHADE_CLASS = [
  "bg-muted",
  "bg-primary/25",
  "bg-primary/45",
  "bg-primary/70",
  "bg-primary",
] as const;
const UNKNOWN_CLASS = "border border-muted-foreground/35";

const COLUMNS = {
  gridTemplateColumns: `repeat(${WEEKS}, minmax(12px, 1fr))`,
} as const;

const longDay = (day: string) =>
  new Date(`${day}T00:00:00Z`).toLocaleDateString("en-US", {
    weekday: "long",
    month: "long",
    day: "numeric",
    timeZone: "UTC",
  });

/** One measure for every day of the last year, and everything about one day. */
export function YearCalendar({
  data,
  measures,
}: {
  data: InsightsData;
  measures: readonly MeasureKey[];
}) {
  const [key, setKey] = useState<MeasureKey>(measures[0] as MeasureKey);
  const last = lastDay(data);
  const [day, setDay] = useState(last);
  const shades = useMemo(() => shadesFor(data, key), [data, key]);
  const firstDay = addCalendarDays(mondayOnOrBefore(last), -7 * (WEEKS - 1));
  const from = data.firstDay > firstDay ? data.firstDay : firstDay;

  return (
    <Section
      controls={
        <MeasureSelect
          label="Measure shown"
          measures={measures}
          onChange={setKey}
          value={key}
        />
      }
      description={`One square a day since ${formatAppChartDay(from)}. Pick a day to see all of it.`}
      title="The year in days"
    >
      <Card>
        <CardContent className="flex flex-col gap-5">
          <Calendar
            data={data}
            day={day}
            firstDay={firstDay}
            measure={key}
            onDay={setDay}
            shades={shades}
          />
          <Legend measure={key} shades={shades} />
          <Finding>{weekendSentence(data, key)}</Finding>
          <DayPanel data={data} day={day} measures={measures} />
        </CardContent>
      </Card>
    </Section>
  );
}

function Calendar({
  data,
  measure,
  shades,
  firstDay,
  day: chosen,
  onDay,
}: {
  data: InsightsData;
  measure: MeasureKey;
  shades: Shades;
  firstDay: string;
  day: string;
  onDay: (day: string) => void;
}) {
  const scroller = useRef<HTMLDivElement>(null);
  const last = lastDay(data);
  const from = data.firstDay > firstDay ? data.firstDay : firstDay;
  const days = useMemo(
    () => daysBetween(firstDay, addCalendarDays(firstDay, WEEKS * 7 - 1)),
    [firstDay]
  );
  // On a narrow screen the year scrolls: start at the latest weeks.
  useEffect(() => {
    const element = scroller.current;
    if (element) {
      element.scrollLeft = element.scrollWidth;
    }
  }, []);

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const move = { ArrowUp: -1, ArrowDown: 1, ArrowLeft: -7, ArrowRight: 7 }[
      event.key
    ];
    if (!move) {
      return;
    }
    event.preventDefault();
    const next = addCalendarDays(chosen, move);
    if (next >= from && next <= last) {
      onDay(next);
      scroller.current
        ?.querySelector<HTMLElement>(`[data-day="${next}"]`)
        ?.focus();
    }
  };

  return (
    <div className="-m-1 overflow-x-auto p-1" ref={scroller}>
      <div className="flex min-w-max flex-col gap-1.5">
        <div
          aria-hidden
          className="grid gap-[3px] text-[11px] text-muted-foreground"
          style={COLUMNS}
        >
          {days
            .filter((_, index) => index % 7 === 0)
            .map((monday, index) => (
              <span className="w-0 whitespace-nowrap" key={monday}>
                {index === 0 || monday.slice(8, 10) <= "07"
                  ? monthName(monday)
                  : ""}
              </span>
            ))}
        </div>
        <div
          aria-label={`${MEASURES[measure].name} by day. Use the arrow keys to move.`}
          className="grid grid-flow-col grid-rows-7 gap-[3px]"
          onKeyDown={onKeyDown}
          role="group"
          style={COLUMNS}
        >
          {days.map((day) => {
            if (day < from || day > last) {
              return (
                <span
                  aria-hidden
                  className={cn(
                    "aspect-square rounded-[3px]",
                    day <= last && "bg-muted/45"
                  )}
                  key={day}
                />
              );
            }
            const value = valueOn(data, measure, day);
            const text =
              value === null ? "not recorded" : MEASURES[measure].format(value);
            return (
              <button
                aria-label={`${formatAppChartDay(day)}: ${text}`}
                aria-pressed={day === chosen}
                className={cn(
                  "aspect-square cursor-pointer rounded-[3px] outline-none focus-visible:ring-2 focus-visible:ring-ring",
                  value === null
                    ? UNKNOWN_CLASS
                    : SHADE_CLASS[shadeOf(value, shades)],
                  day === chosen &&
                    "outline-2 outline-foreground outline-offset-1"
                )}
                data-day={day}
                key={day}
                onClick={() => onDay(day)}
                tabIndex={day === chosen ? 0 : -1}
                title={`${formatAppChartDay(day)}: ${text}`}
                type="button"
              />
            );
          })}
        </div>
      </div>
    </div>
  );
}

function Legend({ measure, shades }: { measure: MeasureKey; shades: Shades }) {
  const { format } = MEASURES[measure];
  const [low, ...rest] = shades.from;
  const entries = [
    ...(shades.hasNone ? [{ shade: 0, text: "None" }] : []),
    { shade: 1, text: low === undefined ? "Any" : `Under ${format(low)}` },
    ...[low, ...rest].flatMap((from, index) => {
      if (from === undefined) {
        return [];
      }
      const next = shades.from[index + 1];
      return [
        {
          shade: index + 2,
          text:
            next === undefined
              ? `${format(from)} and up`
              : `From ${format(from)}`,
        },
      ];
    }),
  ];
  return (
    <ul className="flex flex-wrap gap-x-4 gap-y-1.5 text-muted-foreground text-xs">
      {entries.map((entry) => (
        <li className="flex items-center gap-1.5" key={entry.shade}>
          <span
            aria-hidden
            className={cn("size-3 rounded-[3px]", SHADE_CLASS[entry.shade])}
          />
          {entry.text}
        </li>
      ))}
      <li className="flex items-center gap-1.5">
        <span
          aria-hidden
          className={cn("size-3 rounded-[3px]", UNKNOWN_CLASS)}
        />
        Not recorded
      </li>
    </ul>
  );
}

function DayPanel({
  data,
  measures,
  day,
}: {
  data: InsightsData;
  measures: readonly MeasureKey[];
  day: string;
}) {
  const books = data.books.filter((book) => book.day === day);
  const songs =
    data.songs && day >= data.songs.keptFrom
      ? (data.songs.days[day] ?? 0)
      : null;
  return (
    <div className="border-border border-t pt-5">
      <h3 aria-live="polite" className="font-semibold">
        {longDay(day)}
      </h3>
      <dl className="mt-3 grid grid-cols-2 gap-x-4 gap-y-4 sm:grid-cols-3 lg:grid-cols-4 xl:grid-cols-6">
        {measures.map((key) => {
          const measure = MEASURES[key];
          const value = valueOn(data, key, day);
          const middle = usual(data, key);
          return (
            <DayValue
              key={key}
              label={measure.name}
              note={
                middle === null
                  ? undefined
                  : measure.kind === "total" && middle === 0
                    ? "none on most days"
                    : `usually ${measure.format(middle)}`
              }
              value={
                value === null
                  ? "—"
                  : measure.kind === "total" && value === 0
                    ? "None"
                    : measure.format(value)
              }
            />
          );
        })}
        {songs === null ? null : (
          <DayValue
            label="Songs played"
            value={songs.toLocaleString("en-US")}
          />
        )}
        {books.map((book) => (
          <DayValue key={book.title} label="Finished" value={book.title} />
        ))}
      </dl>
    </div>
  );
}

function DayValue({
  label,
  value,
  note,
}: {
  label: string;
  value: string;
  note?: string | undefined;
}) {
  return (
    <div className="min-w-0">
      <dt className="text-muted-foreground text-xs">{label}</dt>
      <dd>
        <span className="font-semibold">{value}</span>
        {note ? (
          <span className="block text-muted-foreground text-xs">{note}</span>
        ) : null}
      </dd>
    </div>
  );
}
