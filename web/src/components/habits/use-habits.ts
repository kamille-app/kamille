import { useCallback, useMemo, useState } from "react";
import { SAMPLE_TODAY, sampleDays } from "@/components/explore/sample-days";
import {
  type HabitTake,
  sampleHabits,
  sampleTicks,
} from "@/components/habits/habits-fixture";
import type { Habit, HabitData } from "@/lib/habits/habits";

export type HabitsState = {
  habits: Habit[];
  data: HabitData;
  toggle: (id: string, day: string) => void;
  change: (id: string, part: Partial<Habit>) => void;
  add: (habit: Omit<Habit, "id" | "since">) => void;
  remove: (id: string) => void;
};

/** The sample habits, kept in the page until it is loaded again. */
export function useHabits(take: HabitTake): HabitsState {
  const [habits, setHabits] = useState(() => sampleHabits(take));
  const [ticks, setTicks] = useState(sampleTicks);
  const data = useMemo<HabitData>(
    () => ({ today: SAMPLE_TODAY, ticks, records: sampleDays }),
    [ticks]
  );
  const toggle = useCallback((id: string, day: string) => {
    setTicks((before) => {
      const days = new Set(before[id]);
      if (!days.delete(day)) {
        days.add(day);
      }
      return { ...before, [id]: days };
    });
  }, []);
  const change = useCallback((id: string, part: Partial<Habit>) => {
    setHabits((before) =>
      before.map((habit) => (habit.id === id ? { ...habit, ...part } : habit))
    );
  }, []);
  const add = useCallback((habit: Omit<Habit, "id" | "since">) => {
    setHabits((before) => [
      ...before,
      { ...habit, id: `new-${before.length}`, since: SAMPLE_TODAY },
    ]);
  }, []);
  const remove = useCallback((id: string) => {
    setHabits((before) => before.filter((habit) => habit.id !== id));
  }, []);
  return { habits, data, toggle, change, add, remove };
}
