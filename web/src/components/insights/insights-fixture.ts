import type { MeasureKey } from "@/lib/insights/measures";
import { daysBetween, type InsightsData } from "@/lib/insights/series";
import { addCalendarDays } from "@/lib/training-week/assemble";

/**
 * Six months of a made-up person for the Insights preview and its tests.
 * Nothing here is measured from anyone. The days have the gaps real ones do: a
 * trip without food logs, a week without the strap, weekends that differ. Some
 * measures lean on each other a little, others not at all, so the page has to
 * tell the two apart.
 */

export const INSIGHTS_TODAY = "2026-12-18";
export const INSIGHTS_FIRST_DAY = "2026-06-22";

export type SampleKind = "full" | "few" | "food";

/** A fixed sequence, so screenshots and tests always see the same person. */
function sequence(seed: number): () => number {
  let state = seed;
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let mixed = Math.imul(state ^ (state >>> 15), 1 | state);
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
    return ((mixed ^ (mixed >>> 14)) >>> 0) / 4294967296;
  };
}

const BOOKS = [
  { day: "2026-07-19", title: "The Lantern Ferry" },
  { day: "2026-08-17", title: "Salt Roads" },
  { day: "2026-08-20", title: "A Field Guide to Quiet" },
  { day: "2026-10-04", title: "The Glass Orchard" },
  { day: "2026-11-11", title: "North of the Weir" },
  { day: "2026-12-06", title: "Eleven Small Repairs" },
];

type Values = Record<MeasureKey, Record<string, number>>;

function sampleValues(): { values: Values; songs: Record<string, number> } {
  const random = sequence(20261218);
  const wobble = (size: number) =>
    (random() + random() + random() - 1.5) * size * 1.6;
  const chance = (share: number) => random() < share;
  const between = (low: number, value: number, high: number) =>
    Math.min(high, Math.max(low, value));

  const values: Values = {
    sleep: {},
    bedtime: {},
    recovery: {},
    restingHr: {},
    training: {},
    protein: {},
    eaten: {},
    burned: {},
    weight: {},
    tasks: {},
    watched: {},
  };
  const songs: Record<string, number> = {};
  let trainedYesterday = 0;

  daysBetween(INSIGHTS_FIRST_DAY, addCalendarDays(INSIGHTS_TODAY, -1)).forEach(
    (day, index) => {
      const weekday = new Date(`${day}T00:00:00Z`).getUTCDay();
      const weekend = weekday === 0 || weekday === 6;
      const trip = day >= "2026-08-10" && day <= "2026-08-21";
      const strapOff = day >= "2026-09-14" && day <= "2026-09-19";
      const slowMonth = day >= "2026-10-01" && day < "2026-11-01";
      const december = day >= "2026-12-01";

      const lateNight = weekday === 6 || weekday === 0 ? 0.9 : 0;
      const bedtime =
        -0.65 +
        lateNight +
        (trip ? 0.2 : 0) -
        (december ? 0.45 : 0) +
        wobble(0.62);
      const sleep = between(
        4.4,
        7.05 -
          bedtime * 0.42 +
          (weekend || trip ? 0.75 : 0) +
          (december ? 0.1 : 0) +
          wobble(0.68),
        9.6
      );
      const recovery = between(
        12,
        62 + (sleep - 7.2) * 8 - trainedYesterday * 9 + wobble(15),
        98
      );
      if (!strapOff && !chance(0.03)) {
        values.bedtime[day] = Math.round(bedtime * 60) / 60;
        values.sleep[day] = Math.round(sleep * 60) / 60;
        values.recovery[day] = Math.round(recovery);
        values.restingHr[day] = Math.round(
          57.5 - index * 0.012 - (recovery - 60) * 0.05 + wobble(1.6)
        );
      }

      const trainingDay = [1, 2, 4, 6].includes(weekday);
      const goes =
        (trainingDay ? 0.8 : 0.16) * (trip ? 0.25 : slowMonth ? 0.55 : 1);
      const trained = chance(goes)
        ? between(0.4, (weekday === 6 ? 1.35 : 0.95) + wobble(0.3), 2.4)
        : 0;
      if (trained > 0) {
        values.training[day] = Math.round(trained * 60) / 60;
      }
      trainedYesterday = trained;

      values.burned[day] = Math.round(
        2560 + Math.sin(index / 24) * 90 - (slowMonth ? 80 : 0)
      );
      if (!trip && chance(weekend ? 0.7 : 0.9)) {
        values.protein[day] = Math.round(
          between(
            60,
            131 +
              (trained > 0 ? 11 : 0) +
              (december ? 15 : 0) -
              (weekend ? 9 : 0) +
              wobble(22),
            230
          )
        );
        values.eaten[day] = Math.round(
          2330 + trained * 190 + (weekend ? 210 : 0) + wobble(270)
        );
      }
      if (!trip && chance(0.42)) {
        values.weight[day] =
          Math.round(
            (83.3 - index * 0.013 + Math.sin(index / 17) * 0.45 + wobble(0.4)) *
              10
          ) / 10;
      }

      const tasks = Math.round(
        between(0, (weekend ? 1.9 : 5.6) * (trip ? 0.2 : 1) + wobble(2.1), 14)
      );
      if (tasks > 0) {
        values.tasks[day] = tasks;
      }
      if (chance(weekend ? 0.55 : 0.3)) {
        values.watched[day] = Math.round((1.35 + wobble(0.65)) * 60) / 60;
      }
      songs[day] = Math.round(between(0, 31 + wobble(20), 90));
    }
  );
  return { values, songs };
}

const since = <T>(record: Record<string, T>, from: string) =>
  Object.fromEntries(Object.entries(record).filter(([day]) => day >= from));

export function sampleInsights(kind: SampleKind = "full"): InsightsData {
  const { values, songs } = sampleValues();
  const keptFrom = addCalendarDays(INSIGHTS_TODAY, -30);
  const full: InsightsData = {
    today: INSIGHTS_TODAY,
    firstDay: INSIGHTS_FIRST_DAY,
    values,
    books: BOOKS,
    songs: { keptFrom, days: since(songs, keptFrom) },
  };
  if (kind === "few") {
    // Sixteen days in.
    const firstDay = "2026-12-02";
    return {
      ...full,
      firstDay,
      books: BOOKS.filter((book) => book.day >= firstDay),
      songs: { keptFrom, days: since(songs, firstDay) },
      values: Object.fromEntries(
        Object.entries(values).map(([key, days]) => [
          key,
          since(days, firstDay),
        ])
      ),
    };
  }
  if (kind === "food") {
    // Someone who only logs food, weighs in and keeps a task list.
    const { protein, eaten, burned, weight, tasks } = values;
    return {
      today: full.today,
      firstDay: full.firstDay,
      values: { protein, eaten, burned, weight, tasks },
      books: [],
    };
  }
  return full;
}
