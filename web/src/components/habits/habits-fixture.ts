import { SAMPLE_START, SAMPLE_TODAY } from "@/components/explore/sample-days";
import {
  EVERY_DAY,
  type Habit,
  type HabitSource,
  weekdayIndex,
} from "@/lib/habits/habits";
import { addCalendarDays } from "@/lib/training-week/assemble";

export type HabitTake = "a" | "b";

const habit = (
  id: string,
  name: string,
  source: HabitSource,
  rest: Partial<Habit> = {}
): Habit => ({
  id,
  name,
  source,
  amount: null,
  weekdays: EVERY_DAY,
  perWeek: 7,
  since: SAMPLE_START,
  ...rest,
});

/** Take A: all of them ticked by hand, each on its own weekdays. */
const CHECKLIST: Habit[] = [
  habit("stretch", "Stretch", "hand"),
  habit("read", "Read 20 pages", "hand"),
  habit("phone", "No phone in bed", "hand"),
  habit("outside", "Go outside before noon", "hand", { since: "2026-05-04" }),
  habit("italian", "Practice Italian", "hand", { weekdays: [0, 1, 2, 3, 4] }),
  habit("plan", "Plan the week", "hand", { weekdays: [6] }),
];

/** Take B: some follow what is recorded, the rest are ticked. */
const BOARD: Habit[] = [
  habit("stretch", "Stretch", "hand"),
  habit("phone", "No phone in bed", "hand", { perWeek: 5 }),
  habit("italian", "Practice Italian", "hand", { perWeek: 3 }),
  habit("sleep", "Sleep 7 hours", "sleep", { amount: 420, perWeek: 5 }),
  habit("workout", "Work out", "workout", { perWeek: 3 }),
  habit("protein", "110 g of protein", "protein", {
    amount: 110,
    perWeek: 5,
  }),
  habit("reading", "Read", "reading", { perWeek: 5 }),
];

export const sampleHabits = (take: HabitTake): Habit[] =>
  take === "a" ? CHECKLIST : BOARD;

/** Every day but those: how many days ago each one was missed. */
function except(missed: number[], weekdays: readonly number[] = EVERY_DAY) {
  const days = new Set<string>();
  for (let ago = 0; ; ago++) {
    const day = addCalendarDays(SAMPLE_TODAY, -ago);
    if (day < SAMPLE_START) {
      return days;
    }
    if (!missed.includes(ago) && weekdays.includes(weekdayIndex(day))) {
      days.add(day);
    }
  }
}

/** The days ticked by hand, twelve weeks back. */
export const sampleTicks = (): Record<string, Set<string>> => ({
  stretch: except([13, 27, 28, 46, 60, 61, 62]),
  read: except([0, 5, 11, 12, 24, 38, 39, 52, 66]),
  phone: except([3, 4, 9, 16, 17, 23, 30, 31, 32, 44, 58, 59, 71]),
  outside: except([0, 2, 6]),
  italian: except(
    [0, 2, 4, 7, 8, 12, 14, 15, 21, 22, 29, 31, 32, 33, 36, 43, 50, 57, 64],
    [0, 1, 2, 3, 4]
  ),
  plan: except([20, 48], [6]),
});
