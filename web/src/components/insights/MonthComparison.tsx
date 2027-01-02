import { ChevronLeft, ChevronRight } from "lucide-react";
import { type ReactNode, useMemo, useState } from "react";
import { Finding, Section } from "@/components/insights/Section";
import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import { formatAppChartDay } from "@/lib/datetime";
import {
  type MonthRow,
  monthRow,
  monthRowText,
  monthSentence,
  monthsOf,
  monthWindow,
  openingMonth,
  ORDINARY,
} from "@/lib/insights/compare";
import { MEASURES, type MeasureKey } from "@/lib/insights/measures";
import { type InsightsData } from "@/lib/insights/series";
import { cn } from "@/lib/utils";

const monthLabel = (day: string) =>
  new Date(`${day}T00:00:00Z`).toLocaleDateString("en-US", {
    month: "long",
    timeZone: "UTC",
  });

const span = ({ from, to }: { from: string; to: string }) =>
  from === to
    ? formatAppChartDay(from)
    : `${formatAppChartDay(from)}–${Number(to.slice(8, 10))}`;

/** The strip shows this much either side of no change. */
const STRIP = 6;

const ROW =
  "grid grid-cols-[minmax(0,1fr)_4.75rem_4.75rem] items-center gap-x-3 gap-y-2 md:grid-cols-[minmax(0,1.3fr)_5.5rem_5.5rem_minmax(8rem,1.3fr)_minmax(8.5rem,0.7fr)] md:gap-x-7";

/**
 * Every area for a month and the month before. Each row has its own unit, so
 * the strips put the changes, not the values, on one scale: how far apart the
 * two averages are next to what chance alone gives.
 */
export function MonthComparison({
  data,
  measures,
}: {
  data: InsightsData;
  measures: readonly MeasureKey[];
}) {
  const months = useMemo(() => monthsOf(data), [data]);
  const [month, setMonth] = useState(() => openingMonth(data));
  const index = months.indexOf(month);
  const view = monthWindow(data, month);
  const rows = useMemo(
    () =>
      measures
        // An estimate worked out from food and weight is not a change of its own.
        .filter((key) => !MEASURES[key].estimate)
        .map((key) => monthRow(data, key, monthWindow(data, month))),
    [data, measures, month]
  );
  const [previousName, currentName] = [
    monthLabel(view.previous.from),
    monthLabel(month),
  ];
  const finished = (from: string, to: string) =>
    data.books.filter((book) => book.day >= from && book.day <= to).length;
  const older = months[index + 1];
  const newer = months[index - 1];

  return (
    <Section
      controls={
        <div
          aria-label="Choose month"
          className="-ml-2 inline-flex items-center gap-1 sm:ml-0"
          role="group"
        >
          <Button
            aria-label="Previous month"
            disabled={!older}
            onClick={() => older && setMonth(older)}
            size="icon-sm"
            type="button"
            variant="ghost"
          >
            <ChevronLeft aria-hidden="true" />
          </Button>
          <span
            aria-live="polite"
            className="min-w-24 text-center font-medium text-sm"
          >
            {currentName}
          </span>
          <Button
            aria-label="Next month"
            disabled={!newer}
            onClick={() => newer && setMonth(newer)}
            size="icon-sm"
            type="button"
            variant="ghost"
          >
            <ChevronRight aria-hidden="true" />
          </Button>
        </div>
      }
      description={
        view.partial
          ? `${span(view.current)} next to ${span(view.previous)}, the same days of each month`
          : "Both months in full"
      }
      title={`${currentName} and ${previousName}`}
    >
      <Card>
        <CardContent className="flex flex-col gap-5">
          <div
            aria-label={`${currentName} next to ${previousName}`}
            className="text-sm"
            role="table"
          >
            <div
              className={cn(ROW, "pb-2 text-muted-foreground text-xs")}
              role="row"
            >
              <span role="columnheader">Measure</span>
              <span className="text-right" role="columnheader">
                {previousName}
              </span>
              <span className="text-right" role="columnheader">
                {currentName}
              </span>
              <span
                aria-label="Size of the change"
                className="hidden grid-cols-3 md:grid"
                role="columnheader"
              >
                <span>Lower</span>
                <span className="whitespace-nowrap text-center">
                  Within chance
                </span>
                <span className="text-right">Higher</span>
              </span>
              <span className="hidden md:block" role="columnheader">
                Change
              </span>
            </div>
            {rows.map((row) => (
              <MeasureRow key={row.key} row={row} />
            ))}
            {data.books.length > 0 ? (
              <PlainRow
                current={finished(view.current.from, view.current.to)}
                detail="A count, not an average"
                name="Books finished"
                note="Too few"
                previous={finished(view.previous.from, view.previous.to)}
              />
            ) : null}
            {data.songs ? <SongsRow data={data} view={view} /> : null}
          </div>
          {rows.some((row) => row.distance !== null) ? (
            <p className="text-muted-foreground text-xs md:hidden">
              A dot inside the grey band moved no more than chance could give.
              Left is lower or earlier, right is higher or later.
            </p>
          ) : null}
          <Finding>{monthSentence(rows)}</Finding>
        </CardContent>
      </Card>
    </Section>
  );
}

function RowFrame({
  name,
  detail,
  previous,
  current,
  strip,
  change,
}: {
  name: string;
  detail: ReactNode;
  previous: ReactNode;
  current: ReactNode;
  strip?: ReactNode;
  change: ReactNode;
}) {
  return (
    <div className={cn(ROW, "border-border border-t py-3")} role="row">
      <span className="min-w-0" role="rowheader">
        <span className="block font-medium">{name}</span>
        <span className="block text-muted-foreground text-xs">{detail}</span>
      </span>
      <span
        className="text-right text-muted-foreground tabular-nums"
        role="cell"
      >
        {previous}
      </span>
      <span className="text-right font-medium tabular-nums" role="cell">
        {current}
      </span>
      <span role="cell">{strip}</span>
      <span
        className="col-span-2 text-right md:col-span-1 md:text-left"
        role="cell"
      >
        {change}
      </span>
    </div>
  );
}

function MeasureRow({ row }: { row: MonthRow }) {
  const measure = MEASURES[row.key];
  const show = (value: number | null) =>
    value === null ? "—" : measure.format(value);
  const clear = row.verdict === "more" || row.verdict === "less";
  const detail =
    measure.kind === "total"
      ? "a week"
      : row.previousDays === row.currentDays
        ? `${row.currentDays} days in each`
        : `${row.previousDays} and ${row.currentDays} days`;
  return (
    <RowFrame
      change={
        <span className={clear ? "font-medium" : "text-muted-foreground"}>
          {monthRowText(row)}
        </span>
      }
      current={show(row.current)}
      detail={
        <>
          <span className="max-md:hidden">{measure.area} · </span>
          {detail}
        </>
      }
      name={measure.name}
      previous={show(row.previous)}
      strip={
        row.distance === null ? null : (
          <ChangeStrip clear={clear} distance={row.distance} />
        )
      }
    />
  );
}

/** Grey is what chance gives. A dot outside it is a clear change. */
function ChangeStrip({
  distance,
  clear,
}: {
  distance: number;
  clear: boolean;
}) {
  const at = Math.max(-STRIP + 0.3, Math.min(STRIP - 0.3, distance));
  const percent = (value: number) => `${50 + (value / STRIP) * 50}%`;
  return (
    <span aria-hidden className="relative block h-4" data-slot="change-strip">
      <span className="absolute inset-x-0 top-1/2 h-px bg-border" />
      <span
        className="absolute inset-y-0 rounded-full bg-muted"
        style={{
          left: percent(-ORDINARY),
          width: `${(ORDINARY / STRIP) * 100}%`,
        }}
      />
      <span className="absolute inset-y-0 left-1/2 w-px bg-muted-foreground/40" />
      <span
        className={cn(
          "-translate-x-1/2 -translate-y-1/2 absolute top-1/2 size-2.5 rounded-full ring-2 ring-card",
          clear ? "bg-primary" : "bg-muted-foreground"
        )}
        style={{ left: percent(at) }}
      />
    </span>
  );
}

function PlainRow({
  name,
  detail,
  previous,
  current,
  note,
}: {
  name: string;
  detail: string;
  previous: ReactNode;
  current: ReactNode;
  note: string;
}) {
  return (
    <RowFrame
      change={<span className="text-muted-foreground">{note}</span>}
      current={current}
      detail={detail}
      name={name}
      previous={previous}
    />
  );
}

/** Spotify plays are deleted after a while, so older months have none to count. */
function SongsRow({
  data,
  view,
}: {
  data: InsightsData;
  view: ReturnType<typeof monthWindow>;
}) {
  const songs = data.songs;
  if (!songs) {
    return null;
  }
  const count = ({ from, to }: { from: string; to: string }) =>
    from < songs.keptFrom
      ? "Not kept"
      : Object.entries(songs.days)
          .filter(([day]) => day >= from && day <= to)
          .reduce((sum, [, plays]) => sum + plays, 0)
          .toLocaleString("en-US");
  return (
    <PlainRow
      current={count(view.current)}
      detail="A count, not an average"
      name="Songs played"
      note={`Kept since ${formatAppChartDay(songs.keptFrom)}`}
      previous={count(view.previous)}
    />
  );
}
