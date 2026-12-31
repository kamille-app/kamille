import { useMemo, useState } from "react";
import { seriesColor } from "@/components/analytics/charts/chart-style";
import {
  AnalyticsComparisonChart,
  comparisonColor,
} from "@/components/analytics/charts/comparison-chart";
import { AnalyticsTimeSeries } from "@/components/analytics/charts/time-series-chart";
import { PairDots } from "@/components/insights/PairDots";
import { Finding, Section } from "@/components/insights/Section";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { formatWeekRange } from "@/lib/analytics/week-series";
import { ClientOnly } from "@/lib/analytics/client-only";
import { formatAppChartDay } from "@/lib/datetime";
import {
  directionSentence,
  pairSentence,
  splitPair,
} from "@/lib/insights/compare";
import {
  type Axis,
  axisFor,
  MEASURES,
  type Measure,
  type MeasureKey,
  sameScale,
} from "@/lib/insights/measures";
import {
  type Bucket,
  bucketsFor,
  bucketValues,
  daysBetween,
  type InsightsData,
  type InsightsRange,
  lastDay,
  pairedDays,
  RANGES,
} from "@/lib/insights/series";

type Pair = { a: MeasureKey; b: MeasureKey; lag: 0 | 1 };

const SUGGESTED: ReadonlyArray<Pair & { label: string }> = [
  { label: "Training and recovery", a: "training", b: "recovery", lag: 1 },
  { label: "Sleep and training", a: "sleep", b: "training", lag: 0 },
  { label: "Protein and body weight", a: "protein", b: "weight", lag: 0 },
  { label: "Bedtime and tasks", a: "bedtime", b: "tasks", lag: 0 },
  { label: "Eaten and burned", a: "eaten", b: "burned", lag: 0 },
];

const RANGE_LABEL: Record<InsightsRange, string> = {
  "30d": "30 days",
  "12w": "12 weeks",
  "6m": "6 months",
};

/** Room for the widest axis text, "11:30 PM", so both charts line up by date. */
const AXIS_WIDTH = 68;

/** A shorter history opens day by day. */
const WEEKS_FOR_A_LINE = 6;

export function PairExplorer({
  data,
  measures,
}: {
  data: InsightsData;
  measures: readonly MeasureKey[];
}) {
  const suggested = SUGGESTED.filter(
    (pair) => measures.includes(pair.a) && measures.includes(pair.b)
  );
  const [pair, setPair] = useState<Pair>(
    () =>
      suggested[0] ?? {
        a: measures[0] as MeasureKey,
        b: measures[1] as MeasureKey,
        lag: 0,
      }
  );
  const [range, setRange] = useState<InsightsRange>(() =>
    bucketsFor(data, "6m").length < WEEKS_FOR_A_LINE ? "30d" : "6m"
  );
  const a = MEASURES[pair.a];
  const b = MEASURES[pair.b];
  const pairs = useMemo(
    () => pairedDays(data, pair.a, pair.b, range, pair.lag),
    [data, pair, range]
  );
  const split = useMemo(() => splitPair(pairs, a, b), [a, b, pairs]);

  return (
    <Section
      description="Two measures over the same days. Things that move together don't have to cause each other."
      title="Side by side"
    >
      <div className="flex flex-col gap-3">
        <div className="flex flex-wrap gap-2">
          {suggested.map(({ label, ...choice }) => {
            const chosen = choice.a === pair.a && choice.b === pair.b;
            return (
              <Button
                aria-pressed={chosen}
                key={label}
                onClick={() => setPair(choice)}
                size="sm"
                type="button"
                variant={chosen ? "default" : "outline"}
              >
                {label}
              </Button>
            );
          })}
        </div>
        <div className="flex flex-col gap-3 md:flex-row md:items-center md:justify-between">
          <div className="grid grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)] items-center gap-2 md:flex">
            <MeasureSelect
              label="First measure"
              measures={measures}
              onChange={(key) => setPair({ ...pair, a: key })}
              other={pair.b}
              value={pair.a}
            />
            <span className="text-muted-foreground text-sm">and</span>
            <MeasureSelect
              label="Second measure"
              measures={measures}
              onChange={(key) => setPair({ ...pair, b: key })}
              other={pair.a}
              value={pair.b}
            />
          </div>
          <Tabs
            onValueChange={(value) => setRange(value as InsightsRange)}
            value={range}
          >
            <TabsList aria-label="Time shown" className="w-full md:w-auto">
              {RANGES.map((item) => (
                <TabsTrigger aria-controls={undefined} key={item} value={item}>
                  {RANGE_LABEL[item]}
                </TabsTrigger>
              ))}
            </TabsList>
          </Tabs>
        </div>
      </div>
      <div className="grid min-w-0 gap-4 xl:grid-cols-[minmax(0,1.5fr)_minmax(0,1fr)]">
        <OverTime a={a} b={b} data={data} range={range} />
        <Card>
          <CardHeader>
            <CardTitle>Day by day</CardTitle>
            <CardDescription>
              One dot a day.{split ? " The two lines are averages." : null}
            </CardDescription>
          </CardHeader>
          <CardContent className="flex flex-1 flex-col gap-4">
            <Tabs
              onValueChange={(value) =>
                setPair({ ...pair, lag: value === "1" ? 1 : 0 })
              }
              value={String(pair.lag)}
            >
              <TabsList
                aria-label={`${b.name} from`}
                className="w-full sm:w-auto"
              >
                <TabsTrigger aria-controls={undefined} value="0">
                  Same day
                </TabsTrigger>
                <TabsTrigger aria-controls={undefined} value="1">
                  {b.name} a day later
                </TabsTrigger>
              </TabsList>
            </Tabs>
            {pairs.length > 0 ? (
              <ClientOnly>
                <PairDots
                  a={a}
                  b={b}
                  height={300}
                  pairs={pairs}
                  split={split}
                />
              </ClientOnly>
            ) : null}
            <Finding>{pairSentence(pairs, a, b, pair.lag)}</Finding>
          </CardContent>
        </Card>
      </div>
    </Section>
  );
}

export function MeasureSelect({
  label,
  measures,
  value,
  other,
  onChange,
}: {
  label: string;
  measures: readonly MeasureKey[];
  value: MeasureKey;
  /** Already chosen on the other side. */
  other?: MeasureKey;
  onChange: (key: MeasureKey) => void;
}) {
  return (
    <Select
      onValueChange={(next) => onChange(next as MeasureKey)}
      value={value}
    >
      <SelectTrigger aria-label={label} className="w-full min-w-0 md:w-48">
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {measures.map((key) => (
          <SelectItem disabled={key === other} key={key} value={key}>
            {MEASURES[key].name}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

/** Both measures on one time axis: one chart in one unit, or one above the other. */
function OverTime({
  a,
  b,
  data,
  range,
}: {
  a: Measure;
  b: Measure;
  data: InsightsData;
  range: InsightsRange;
}) {
  const [focusX, setFocusX] = useState<string | null>(null);
  const step = range === "30d" ? "day" : "week";
  const together = sameScale(a, b);
  const { labels, buckets, first, second, axes } = useMemo(() => {
    const shown = bucketsFor(data, range);
    // The scale fits the whole history, so a shorter range is not zoomed in
    // until an ordinary week looks like a leap.
    const everything: Bucket[] =
      step === "day"
        ? daysBetween(data.firstDay, lastDay(data)).map((day) => ({
            start: day,
            end: day,
          }))
        : bucketsFor(data, "all");
    const known = (key: MeasureKey) =>
      bucketValues(data, key, everything).flatMap((value) => value ?? []);
    const [allA, allB] = [known(a.key), known(b.key)];
    const shared = together ? axisFor([...allA, ...allB], a) : null;
    return {
      labels: shown.map((bucket) => formatAppChartDay(bucket.start)),
      buckets: shown,
      first: bucketValues(data, a.key, shown),
      second: bucketValues(data, b.key, shown),
      axes: [shared ?? axisFor(allA, a), shared ?? axisFor(allB, b)] as const,
    };
  }, [a, b, data, range, step, together]);
  const rows = (values: ReadonlyArray<number | null>) =>
    labels.map((x, index) => ({ x, y: values[index] ?? null }));
  const at = focusX === null ? labels.length - 1 : labels.indexOf(focusX);
  const bucket = buckets[at];

  return (
    <Card>
      <CardHeader>
        <CardTitle>Over time</CardTitle>
        <CardDescription>
          {step === "day" ? "By day" : "By week, whole weeks only"}. A gap means
          too little was recorded.
        </CardDescription>
      </CardHeader>
      <CardContent className="flex flex-1 flex-col gap-4">
        {!bucket ? (
          <p className="text-muted-foreground text-sm">
            No whole week yet. Choose 30 days to see each day.
          </p>
        ) : (
          <>
            <ClientOnly>
              {together ? (
                <AnalyticsComparisonChart
                  ariaLabel={`${a.name} and ${b.name.toLowerCase()} by ${step}`}
                  baseline={{ label: a.name, rows: rows(first) }}
                  overlay={{ label: b.name, rows: rows(second) }}
                  unit={a.unit}
                  xLabel={step === "day" ? "Day" : "Week of"}
                  xValues={labels}
                  yDomain={axes[0].domain}
                />
              ) : (
                <div className="flex flex-col gap-3">
                  {[
                    {
                      measure: a,
                      values: first,
                      axis: axes[0],
                      color: seriesColor,
                    },
                    {
                      measure: b,
                      values: second,
                      axis: axes[1],
                      color: comparisonColor,
                    },
                  ].map(({ measure, values, axis, color }, index) => (
                    <Panel
                      axis={axis}
                      color={color}
                      focusX={focusX}
                      hideXLabels={index === 0}
                      key={measure.key}
                      measure={measure}
                      onFocusX={setFocusX}
                      rows={rows(values)}
                      step={step}
                      value={values[at] ?? null}
                      when={
                        step === "day"
                          ? formatAppChartDay(bucket.start)
                          : formatWeekRange(bucket.start)
                      }
                    />
                  ))}
                </div>
              )}
            </ClientOnly>
            <p className="text-muted-foreground text-xs">
              {together
                ? `Both are in ${a.unit}, so they share one scale.`
                : "The units differ, so each has its own scale. Compare the shapes, not the heights."}
            </p>
            <Finding>{directionSentence(first, second, step)}</Finding>
          </>
        )}
      </CardContent>
    </Card>
  );
}

function Panel({
  measure,
  axis,
  color,
  rows,
  step,
  value,
  when,
  hideXLabels,
  focusX,
  onFocusX,
}: {
  measure: Measure;
  axis: Axis;
  color: string;
  rows: Array<{ x: string; y: number | null }>;
  step: "day" | "week";
  value: number | null;
  when: string;
  hideXLabels: boolean;
  focusX: string | null;
  onFocusX: (x: string | null) => void;
}) {
  const ticks = useMemo(
    () => ({ values: axis.ticks, format: measure.tick }),
    [axis, measure]
  );
  const kind =
    step === "day" ? "" : measure.kind === "total" ? "a week" : "average";
  return (
    <div>
      <div className="mb-1 flex items-baseline justify-between gap-3 text-sm">
        <span className="flex min-w-0 items-baseline gap-2">
          <span
            aria-hidden
            className="size-2.5 shrink-0 rounded-full"
            style={{ backgroundColor: color }}
          />
          <span className="font-medium">{measure.name}</span>
          <span className="text-muted-foreground text-xs">{kind}</span>
        </span>
        <span className="shrink-0 tabular-nums">
          <span className="mr-2 text-muted-foreground text-xs">{when}</span>
          <span className="font-medium">
            {value === null
              ? "—"
              : measure.kind === "total" && value === 0
                ? "None"
                : measure.format(value)}
          </span>
        </span>
      </div>
      <AnalyticsTimeSeries
        ariaLabel={`${measure.name} by ${step}`}
        axisWidth={AXIS_WIDTH}
        color={color}
        focusX={focusX}
        height={hideXLabels ? 150 : 176}
        hideXLabels={hideXLabels}
        onFocusX={onFocusX}
        rows={rows}
        variant={measure.kind === "total" ? "area" : "line"}
        xLabel={step === "day" ? "Day" : "Week of"}
        yDomain={axis.domain}
        yLabel={measure.name}
        yTicks={ticks}
      />
    </div>
  );
}
