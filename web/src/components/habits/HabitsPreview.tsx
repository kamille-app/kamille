import { PreviewFrame } from "@/components/explore/PreviewFrame";
import type {
  PreviewTheme,
  PreviewView,
} from "@/components/explore/preview-search";
import { SampleDashboard } from "@/components/explore/SampleDashboard";
import { HabitBoard } from "@/components/habits/HabitBoard";
import { HabitChecklist } from "@/components/habits/HabitChecklist";
import { HabitsCard } from "@/components/habits/HabitsCard";
import type { HabitTake } from "@/components/habits/habits-fixture";
import { useHabits } from "@/components/habits/use-habits";

/** One take with its Dashboard card. Give it `key={take}`. */
export function HabitsPreview({
  take,
  theme,
  view,
}: {
  take: HabitTake;
  theme: PreviewTheme;
  view: PreviewView;
}) {
  const state = useHabits(take);
  return (
    <PreviewFrame
      page="habits"
      parent={
        take === "a"
          ? { label: "Productivity", to: "/dashboard/productivity" }
          : null
      }
      take={take}
      theme={theme}
      view={view}
    >
      {view === "dashboard" ? (
        <SampleDashboard
          beside={<HabitsCard state={state} take={take} theme={theme} />}
          keepGoals={take === "a"}
        />
      ) : take === "a" ? (
        <HabitChecklist state={state} />
      ) : (
        <HabitBoard state={state} />
      )}
    </PreviewFrame>
  );
}
