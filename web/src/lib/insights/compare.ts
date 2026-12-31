/**
 * What the Insights page may say. Each sentence holds counts and averages of
 * the days on screen, and never why. A difference is only called one when it
 * is wider than two ordinary sets of days would show by chance.
 */
import {
  formatChange,
  MEASURES,
  type Measure,
  type MeasureKey,
  roundTo,
} from "@/lib/insights/measures";
import {
  daysBetween,
  type InsightsData,
  lastDay,
  mean,
  type PairedDay,
  valueOn,
} from "@/lib/insights/series";
import { addCalendarDays } from "@/lib/training-week/assemble";

/** Fewer days than this on either side are shown, but not compared. */
export const DAYS_TO_COMPARE = 7;
/** Fewer shared days than this say nothing about a pair. */
export const DAYS_FOR_A_PAIR = 20;
const STEPS_FOR_A_DIRECTION = 8;
/** A weigh-in now and then is enough for something that moves slowly. */
const SLOW_DAYS_TO_COMPARE = 3;
/**
 * In standard errors. About 99 of 100 chance differences stay inside, which
 * matters on a page that makes a dozen comparisons at once.
 */
export const ORDINARY = 2.5;

type Sample = {
  mean: number;
  count: number;
  /** How many separate observations the values amount to. */
  independent: number;
  spread: number;
};

/** `weight` is how many days each value stands for in `distance`. */
function sample(values: readonly number[], weight = 1): Sample | null {
  if (values.length === 0) {
    return null;
  }
  const center = mean(values);
  const squares = values.reduce((sum, value) => sum + (value - center) ** 2, 0);
  return {
    mean: center,
    count: values.length,
    independent: Math.max(1, values.length * weight),
    spread: values.length > 1 ? squares / (values.length - 1) : 0,
  };
}

/**
 * How far apart two averages are, counted in the wobble that days alone give
 * averages like these. Within `ORDINARY` of zero is chance.
 */
export function distance(a: Sample, b: Sample): number {
  const wobble = Math.sqrt(a.spread / a.independent + b.spread / b.independent);
  const gap = b.mean - a.mean;
  if (wobble === 0) {
    return gap === 0 ? 0 : Math.sign(gap) * Number.POSITIVE_INFINITY;
  }
  return gap / wobble;
}

export type MonthWindow = {
  month: string;
  current: { from: string; to: string };
  previous: { from: string; to: string };
  /** The month is not over, so both sides stop at the same day of the month. */
  partial: boolean;
};

const monthStart = (day: string) => `${day.slice(0, 7)}-01`;
const monthEnd = (day: string) =>
  addCalendarDays(monthStart(addCalendarDays(monthStart(day), 31)), -1);
const monthBefore = (day: string) =>
  monthStart(addCalendarDays(monthStart(day), -1));

/** Months that can be opened, newest first: any with a finished day. */
export function monthsOf(data: InsightsData): string[] {
  const months: string[] = [];
  const first = monthStart(data.firstDay);
  for (
    let month = monthStart(lastDay(data));
    month >= first;
    month = monthBefore(month)
  ) {
    months.push(month);
  }
  return months;
}

/** The current month, or the one before it during the first week. */
export function openingMonth(data: InsightsData): string {
  const months = monthsOf(data);
  const last = lastDay(data);
  const young = Number(last.slice(8, 10)) < DAYS_TO_COMPARE;
  return (young ? months[1] : undefined) ?? months[0] ?? monthStart(last);
}

export function monthWindow(data: InsightsData, month: string): MonthWindow {
  const last = lastDay(data);
  const end = monthEnd(month);
  const partial = end > last;
  const before = monthBefore(month);
  const beforeEnd = monthEnd(before);
  const sameDay = partial ? `${before.slice(0, 7)}-${last.slice(8, 10)}` : "";
  return {
    month,
    current: { from: month, to: partial ? last : end },
    previous: {
      from: before,
      to: partial && sameDay < beforeEnd ? sameDay : beforeEnd,
    },
    partial,
  };
}

export type MonthRow = {
  key: MeasureKey;
  previous: number | null;
  current: number | null;
  previousDays: number;
  currentDays: number;
  verdict: "more" | "less" | "same" | "few";
  /** Position for the strip. Null when the two are not compared. */
  distance: number | null;
};

/** An average for a day, or the total for a week, so months of 30 and 31 days compare. */
export function monthRow(
  data: InsightsData,
  key: MeasureKey,
  window: MonthWindow
): MonthRow {
  const measure = MEASURES[key];
  const read = ({ from, to }: { from: string; to: string }) => {
    const days = daysBetween(from, to);
    const known = days.flatMap((day) => valueOn(data, key, day) ?? []);
    const weeks = days.length / 7;
    return sample(
      known,
      measure.slow ? Math.min(1, weeks / Math.max(1, known.length)) : 1
    );
  };
  const needed = measure.slow ? SLOW_DAYS_TO_COMPARE : DAYS_TO_COMPARE;
  const before = read(window.previous);
  const now = read(window.current);
  const shown = (from: Sample | null) =>
    from === null
      ? null
      : roundTo(
          measure.kind === "total" ? from.mean * 7 : from.mean,
          measure.step
        );
  const previous = shown(before);
  const current = shown(now);
  const row = {
    key,
    previous,
    current,
    previousDays: before?.count ?? 0,
    currentDays: now?.count ?? 0,
  };
  if (!before || !now || before.count < needed || now.count < needed) {
    return { ...row, verdict: "few", distance: null };
  }
  const apart = distance(before, now);
  const clear = Math.abs(apart) > ORDINARY && previous !== current;
  return {
    ...row,
    verdict: clear ? (apart > 0 ? "more" : "less") : "same",
    distance: apart,
  };
}

export function monthRowText(row: MonthRow): string {
  const measure = MEASURES[row.key];
  if (row.verdict === "few") {
    return "Too few days";
  }
  if (row.verdict === "same" || row.previous === null || row.current === null) {
    return "No clear change";
  }
  const change = formatChange(measure, row.current - row.previous);
  return `${change} ${row.verdict === "more" ? measure.more : measure.less}`;
}

export function joinNames(names: readonly string[]): string {
  if (names.length < 2) {
    return names[0] ?? "";
  }
  return `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
}

export function monthSentence(rows: readonly MonthRow[]): string {
  const compared = rows.filter((row) => row.verdict !== "few");
  if (compared.length === 0) {
    return `Nothing to compare yet. Both months need at least ${DAYS_TO_COMPARE} days with something recorded.`;
  }
  const changed = compared.filter((row) => row.verdict !== "same");
  if (changed.length === 0) {
    return "No clear changes. Everything moved no more than chance could give.";
  }
  const names = changed.map((row) => MEASURES[row.key].name.toLowerCase());
  const rest =
    changed.length === compared.length
      ? ""
      : " The rest moved no more than chance could give.";
  return `Clear ${changed.length === 1 ? "change" : "changes"}: ${joinNames(names)}.${rest}`;
}

export type Split = {
  /** Days past the threshold, and the others. */
  high: number;
  low: number;
  highMean: number;
  lowMean: number;
  threshold: number;
  /** Days with any against days with none, for things many days don't have. */
  anyOrNone: boolean;
  clear: boolean;
};

const isWeekend = (day: string) =>
  [0, 6].includes(new Date(`${day}T00:00:00Z`).getUTCDay());

/**
 * Splits the days in two by `a` and averages `b` on each side. The split is at
 * the middle value, or at zero when a quarter of the days or more have none.
 */
export function splitPair(
  pairs: readonly PairedDay[],
  a: Measure,
  b: Measure
): Split | null {
  if (pairs.length < DAYS_FOR_A_PAIR) {
    return null;
  }
  const sorted = pairs.map((pair) => pair.a).sort((x, y) => x - y);
  const none = sorted.filter((value) => value === 0).length;
  const anyOrNone = a.kind === "total" && none >= pairs.length / 4;
  const threshold = anyOrNone
    ? 0
    : roundTo(sorted[Math.floor(sorted.length / 2)] as number, a.step);
  const weight = a.slow || b.slow ? 1 / 7 : 1;
  const high = sample(
    pairs.filter((pair) => pair.a > threshold).map((pair) => pair.b),
    weight
  );
  const low = sample(
    pairs.filter((pair) => pair.a <= threshold).map((pair) => pair.b),
    weight
  );
  if (
    !high ||
    !low ||
    high.count < DAYS_TO_COMPARE ||
    low.count < DAYS_TO_COMPARE
  ) {
    return null;
  }
  const highMean = roundTo(high.mean, averageStep(b));
  const lowMean = roundTo(low.mean, averageStep(b));
  return {
    high: high.count,
    low: low.count,
    highMean,
    lowMean,
    threshold,
    anyOrNone,
    clear: Math.abs(distance(low, high)) > ORDINARY && highMean !== lowMean,
  };
}

/** A day's average of a count needs a decimal: 4.2 tasks, not 4. */
function averageStep(measure: Measure): number {
  return measure.unit === "tasks" ? 0.1 : measure.step;
}

const ANY: Partial<Record<MeasureKey, [string, string]>> = {
  training: ["a workout", "without one"],
  watched: ["a film or an episode", "without one"],
  tasks: ["a task done", "without one"],
};

export function pairSentence(
  pairs: readonly PairedDay[],
  a: Measure,
  b: Measure,
  lag: 0 | 1
): string {
  const split = splitPair(pairs, a, b);
  if (!split) {
    return pairs.length < DAYS_FOR_A_PAIR
      ? `Only ${pairs.length} ${pairs.length === 1 ? "day has" : "days have"} both. That is too few to say anything.`
      : "Nearly all of these days are alike, so there are no two groups to compare.";
  }
  const words = split.anyOrNone ? ANY[a.key] : undefined;
  const high = words?.[0] ?? a.above(a.format(split.threshold));
  const low = words ? `${split.low} ${words[1]}` : `other ${split.low}`;
  const subject = lag
    ? (b.dayAfter ?? `${b.name.toLowerCase()} the day after`)
    : b.name.toLowerCase();
  const sides = `On the ${split.high} days with ${high}, ${subject} averaged ${b.format(split.highMean)}; on the ${low}, ${b.format(split.lowMean)}.`;
  if (!split.clear) {
    return `${sides} Chance alone could give that gap.`;
  }
  // Late nights and short task lists both belong to weekends. A gap that is
  // only the shape of the week should not pass for more.
  const weekdays = splitPair(
    pairs.filter((pair) => !isWeekend(pair.day)),
    a,
    b
  );
  const alone = !weekdays
    ? ""
    : weekdays.clear
      ? " It is there on weekdays alone, too."
      : ` On weekdays alone it is ${b.format(weekdays.highMean)} against ${b.format(weekdays.lowMean)}, which chance could give.`;
  return `${sides} Chance alone would rarely give that gap.${alone}`;
}

/** How often two lines moved the same way from one step to the next. */
export function directionSentence(
  a: ReadonlyArray<number | null>,
  b: ReadonlyArray<number | null>,
  step: "day" | "week"
): string {
  let same = 0;
  let opposite = 0;
  for (let index = 1; index < a.length; index += 1) {
    const [a0, a1, b0, b1] = [a[index - 1], a[index], b[index - 1], b[index]];
    if (a0 == null || a1 == null || b0 == null || b1 == null) {
      continue;
    }
    const way = (a1 - a0) * (b1 - b0);
    if (way > 0) {
      same += 1;
    } else if (way < 0) {
      opposite += 1;
    }
  }
  const steps = same + opposite;
  if (steps < STEPS_FOR_A_DIRECTION) {
    return `Too few ${step}s in a row with both to say whether they move together.`;
  }
  const unusual = Math.abs(same - opposite) > ORDINARY * Math.sqrt(steps);
  return `From one ${step} to the next they moved the same way ${same} times and opposite ways ${opposite} times. ${
    unusual
      ? "Chance alone would rarely be that uneven."
      : "Chance alone could give that."
  }`;
}

/** Weekdays against weekends, the one pattern a calendar of days shows best. */
export function weekendSentence(data: InsightsData, key: MeasureKey): string {
  const measure = MEASURES[key];
  const weekend: number[] = [];
  const weekday: number[] = [];
  for (const day of daysBetween(data.firstDay, lastDay(data))) {
    const value = valueOn(data, key, day);
    if (value !== null) {
      (isWeekend(day) ? weekend : weekday).push(value);
    }
  }
  const weight = measure.slow ? 1 / 7 : 1;
  const [end, week] = [sample(weekend, weight), sample(weekday, weight)];
  if (
    !end ||
    !week ||
    end.count < DAYS_TO_COMPARE ||
    week.count < DAYS_TO_COMPARE
  ) {
    return "Too few days to compare weekdays with weekends.";
  }
  const [endMean, weekMean] = [end, week].map((group) =>
    measure.format(roundTo(group.mean, averageStep(measure)))
  );
  if (endMean === weekMean) {
    return `${measure.name} averaged ${weekMean} on weekdays and weekends alike.`;
  }
  return `${measure.name} averaged ${weekMean} on weekdays and ${endMean} at weekends. ${
    Math.abs(distance(week, end)) > ORDINARY
      ? "Chance alone would rarely give that gap."
      : "Chance alone could give that gap."
  }`;
}

export type Shades = {
  /** The lowest value of shades 2, 3 and 4. Shade 1 is anything under. */
  from: number[];
  /** Totals have a shade of their own for none. */
  hasNone: boolean;
};

/** Four shades with about a quarter of the days in each. */
export function shadesFor(data: InsightsData, key: MeasureKey): Shades {
  const measure = MEASURES[key];
  const hasNone = measure.kind === "total";
  const values = Object.entries(data.values[key] ?? {})
    .filter(([day, value]) => day <= lastDay(data) && (!hasNone || value > 0))
    .map(([, value]) => value)
    .sort((a, b) => a - b);
  const from = [0.25, 0.5, 0.75].flatMap((share) => {
    const value = values[Math.floor(values.length * share)];
    return value === undefined ? [] : roundTo(value, measure.step);
  });
  const lowest = values[0] ?? 0;
  return {
    from: [...new Set(from)].filter((value) => value > lowest),
    hasNone,
  };
}

/** 0 for none, then 1 to 4. */
export function shadeOf(value: number, shades: Shades): number {
  if (shades.hasNone && value <= 0) {
    return 0;
  }
  return 1 + shades.from.filter((from) => value >= from).length;
}

/** The middle day, for "usually …" beside a single day's value. */
export function usual(data: InsightsData, key: MeasureKey): number | null {
  const values = daysBetween(data.firstDay, lastDay(data))
    .flatMap((day) => valueOn(data, key, day) ?? [])
    .sort((a, b) => a - b);
  const middle = values[Math.floor(values.length / 2)];
  return middle === undefined || values.length < DAYS_TO_COMPARE
    ? null
    : roundTo(middle, MEASURES[key].step);
}
