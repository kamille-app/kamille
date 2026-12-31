import {
  BookOpen,
  Dumbbell,
  Footprints,
  Hand,
  type LucideIcon,
  Moon,
  Utensils,
} from "lucide-react";
import type { HabitSource } from "@/lib/habits/habits";

export type AmountRange = {
  start: number;
  step: number;
  min: number;
  max: number;
};

type Source = {
  icon: LucideIcon;
  /** Under the habit's name. */
  from: string;
  /** In the list of a new habit. */
  title: string;
  about: string;
  name: (amount: string) => string;
  amount?: AmountRange;
};

export const SOURCES: Record<HabitSource, Source> = {
  sleep: {
    icon: Moon,
    from: "From your sleep",
    title: "Sleep",
    about: "A night of at least so many hours",
    name: (amount) => `Sleep ${amount}`,
    amount: { start: 420, step: 15, min: 240, max: 600 },
  },
  workout: {
    icon: Dumbbell,
    from: "From your workouts",
    title: "Workout",
    about: "Any activity, logged or synced",
    name: () => "Work out",
  },
  protein: {
    icon: Utensils,
    from: "From your food log",
    title: "Protein",
    about: "At least so many grams in a day",
    name: (amount) => `${amount} of protein`,
    amount: { start: 110, step: 5, min: 20, max: 300 },
  },
  steps: {
    icon: Footprints,
    from: "From your steps",
    title: "Steps",
    about: "At least so many in a day",
    name: (amount) => `Walk ${amount}`,
    amount: { start: 8000, step: 500, min: 1000, max: 30_000 },
  },
  reading: {
    icon: BookOpen,
    from: "From your books",
    title: "Reading",
    about: "A page further in any book",
    name: () => "Read",
  },
  hand: {
    icon: Hand,
    from: "You tick this",
    title: "I tick it myself",
    about: "Anything Kamille can't see",
    name: () => "",
  },
};
