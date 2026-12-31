/**
 * The measures the Insights page can put side by side, and how each one
 * reads. Every value is one number for one local calendar day.
 */

export const MEASURE_KEYS = [
  "sleep",
  "bedtime",
  "recovery",
  "restingHr",
  "training",
  "protein",
  "eaten",
  "burned",
  "weight",
  "tasks",
  "watched",
] as const;

export type MeasureKey = (typeof MEASURE_KEYS)[number];

export type Measure = {
  key: MeasureKey;
  name: string;
  area: string;
  /**
   * `average`: a day without a value is unknown, and is left out.
   * `total`: a day without a value is a real zero, and weeks are added up.
   */
  kind: "average" | "total";
  /** Two measures with the same unit and kind share one vertical scale. */
  unit: string;
  /** Averages are rounded to this, so they never look more exact than they are. */
  step: number;
  /** A value with its unit, such as "7h 10m" or "146 g". */
  format: (value: number) => string;
  /** A short form for the axis. */
  tick: (value: number) => string;
  /** Allowed distances between axis ticks. Without them: 1, 2, 5, 10, 20, … */
  tickSteps?: readonly number[];
  /** Words for a change, such as "longer" and "shorter". */
  more: string;
  less: string;
  /** Completes "On the 60 days with …" for days past a value. */
  above: (value: string) => string;
  /**
   * Moves over weeks, so neighbouring days repeat each other. A month of
   * weigh-ins says about as much as its weeks do, not as its days do.
   */
  slow?: true;
  /** Worked out from other measures, so it is not a change of its own. */
  estimate?: true;
  /**
   * How the value on the day after reads. A night is filed under the day the
   * person woke up, so the day after a workout holds the night that followed.
   */
  dayAfter?: string;
};

/** "7h 5m", "45m" or "2h", from hours. */
export function formatHours(hours: number): string {
  const minutes = Math.round(Math.abs(hours) * 60);
  const whole = Math.floor(minutes / 60);
  const rest = minutes % 60;
  if (whole === 0) {
    return `${rest}m`;
  }
  return rest === 0 ? `${whole}h` : `${whole}h ${rest}m`;
}

/** "11:20 PM", from hours after midnight. Before midnight is negative. */
export function formatClock(hours: number): string {
  const minutes = (((Math.round(hours * 60) % 1440) + 1440) % 1440) as number;
  const hour = Math.floor(minutes / 60);
  const minute = String(minutes % 60).padStart(2, "0");
  return `${hour % 12 === 0 ? 12 : hour % 12}:${minute} ${hour < 12 ? "AM" : "PM"}`;
}

const whole = (value: number) => Math.round(value).toLocaleString("en-US");
/** At most one decimal: a week of tasks is "31", a day of them "4.2". */
const upToOne = (value: number) =>
  value.toLocaleString("en-US", {
    maximumFractionDigits: Math.abs(value) < 10 ? 1 : 0,
  });

const FIVE_MINUTES = 5 / 60;
const HOUR_STEPS = [0.25, 0.5, 1, 2, 4, 8] as const;

export const MEASURES: Record<MeasureKey, Measure> = {
  sleep: {
    key: "sleep",
    name: "Sleep",
    area: "Recovery",
    kind: "average",
    unit: "hours",
    step: FIVE_MINUTES,
    format: formatHours,
    tick: (hours) => (hours === 0 ? "0" : formatHours(hours)),
    tickSteps: HOUR_STEPS,
    more: "longer",
    less: "shorter",
    above: (value) => `more than ${value} of sleep`,
    dayAfter: "sleep that night",
  },
  bedtime: {
    key: "bedtime",
    name: "Bedtime",
    area: "Recovery",
    kind: "average",
    unit: "clock",
    step: FIVE_MINUTES,
    format: formatClock,
    tick: formatClock,
    tickSteps: HOUR_STEPS,
    more: "later",
    less: "earlier",
    above: (value) => `a bedtime after ${value}`,
    dayAfter: "bedtime that night",
  },
  recovery: {
    key: "recovery",
    name: "Recovery",
    area: "Recovery",
    kind: "average",
    unit: "%",
    step: 1,
    format: (value) => `${whole(value)}%`,
    tick: (value) => `${whole(value)}%`,
    more: "higher",
    less: "lower",
    above: (value) => `recovery above ${value}`,
    dayAfter: "recovery the next morning",
  },
  restingHr: {
    key: "restingHr",
    name: "Resting heart rate",
    area: "Recovery",
    kind: "average",
    unit: "bpm",
    step: 1,
    format: (value) => `${whole(value)} bpm`,
    tick: whole,
    more: "higher",
    less: "lower",
    above: (value) => `a resting heart rate above ${value}`,
    dayAfter: "resting heart rate the next morning",
  },
  training: {
    key: "training",
    name: "Training",
    area: "Fitness",
    kind: "total",
    unit: "hours",
    step: FIVE_MINUTES,
    format: formatHours,
    tick: (hours) => (hours === 0 ? "0" : formatHours(hours)),
    tickSteps: HOUR_STEPS,
    more: "more",
    less: "less",
    above: (value) => `more than ${value} of training`,
  },
  protein: {
    key: "protein",
    name: "Protein",
    area: "Food",
    kind: "average",
    unit: "g",
    step: 1,
    format: (value) => `${whole(value)} g`,
    tick: (value) => `${whole(value)} g`,
    more: "more",
    less: "less",
    above: (value) => `more than ${value} of protein`,
  },
  eaten: {
    key: "eaten",
    name: "Calories eaten",
    area: "Food",
    kind: "average",
    unit: "kcal",
    step: 10,
    format: (value) => `${whole(value)} kcal`,
    tick: whole,
    more: "more",
    less: "less",
    above: (value) => `more than ${value} eaten`,
  },
  burned: {
    key: "burned",
    name: "Calories burned",
    area: "Food",
    kind: "average",
    unit: "kcal",
    step: 10,
    format: (value) => `${whole(value)} kcal`,
    tick: whole,
    more: "more",
    less: "less",
    above: (value) => `more than ${value} burned`,
    slow: true,
    estimate: true,
  },
  weight: {
    key: "weight",
    name: "Body weight",
    area: "Body",
    kind: "average",
    unit: "kg",
    step: 0.1,
    format: (value) => `${value.toFixed(1)} kg`,
    tick: (value) => `${upToOne(value)} kg`,
    more: "higher",
    less: "lower",
    above: (value) => `a weight above ${value}`,
    slow: true,
  },
  tasks: {
    key: "tasks",
    name: "Tasks done",
    area: "Tasks",
    kind: "total",
    unit: "tasks",
    step: 1,
    format: upToOne,
    tick: whole,
    more: "more",
    less: "fewer",
    above: (value) => `more than ${value} tasks done`,
  },
  watched: {
    key: "watched",
    name: "Films and TV",
    area: "Movies & TV",
    kind: "total",
    unit: "hours",
    step: FIVE_MINUTES,
    format: formatHours,
    tick: (hours) => (hours === 0 ? "0" : formatHours(hours)),
    tickSteps: HOUR_STEPS,
    more: "more",
    less: "less",
    above: (value) => `more than ${value} of films and TV`,
  },
};

export function roundTo(value: number, step: number): number {
  // The outer rounding drops floating point dust, such as 80.10000000000001.
  return Math.round(Math.round(value / step) * step * 1e6) / 1e6;
}

/** The size of a change in the measure's own unit. A bedtime moves by minutes. */
export function formatChange(measure: Measure, change: number): string {
  const size = Math.abs(change);
  if (measure.unit === "clock") {
    return formatHours(size);
  }
  if (measure.unit === "%") {
    return `${whole(size)} ${whole(size) === "1" ? "point" : "points"}`;
  }
  return measure.format(size);
}

/**
 * True when the two may be drawn against one scale: the unit is the same, and
 * both are averages or both are totals. Sleep per night and training per week
 * are both hours, but not the same kind of hours.
 */
export function sameScale(a: Measure, b: Measure): boolean {
  return a.unit === b.unit && a.kind === b.kind;
}

export type Axis = { domain: [number, number]; ticks: number[] };

/** Round ends and at most six ticks that read well in the measure's unit. */
export function axisFor(values: readonly number[], measure: Measure): Axis {
  const finite = values.filter((value) => Number.isFinite(value));
  let low = finite.length > 0 ? Math.min(...finite) : 0;
  let high = finite.length > 0 ? Math.max(...finite) : 1;
  // A total starts at zero, so that twice the height is twice as much.
  if (measure.kind === "total") {
    low = 0;
  }
  if (high - low < measure.step) {
    high = low + measure.step * 4;
  }
  const step = tickStep(high - low, measure.tickSteps);
  const first = Math.floor(low / step + 1e-9);
  const last = Math.ceil(high / step - 1e-9);
  const ticks: number[] = [];
  for (let index = first; index <= last; index += 1) {
    ticks.push(roundTo(index * step, step));
  }
  return { domain: [ticks[0] as number, ticks.at(-1) as number], ticks };
}

function tickStep(span: number, steps?: readonly number[]): number {
  const wanted = span / 4;
  const listed = steps?.find((step) => step >= wanted);
  if (listed) {
    return listed;
  }
  const size = 10 ** Math.floor(Math.log10(wanted));
  return size * ([1, 2, 5, 10].find((n) => n * size >= wanted - 1e-9) ?? 10);
}
