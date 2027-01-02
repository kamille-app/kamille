import { createFileRoute, redirect } from "@tanstack/react-router";
import {
  type PreviewSearch,
  previewTake,
  previewTheme,
  previewView,
} from "@/components/explore/preview-search";
import { HabitsPreview } from "@/components/habits/HabitsPreview";

export const Route = createFileRoute("/preview/habits")({
  validateSearch: (search: Record<string, unknown>): PreviewSearch => ({
    take: previewTake(search.take),
    theme: previewTheme(search.theme),
    view: previewView(search.view),
  }),
  beforeLoad: () => {
    if (import.meta.env.PROD) {
      throw redirect({ to: "/" });
    }
  },
  component: PreviewHabits,
});

function PreviewHabits() {
  const { take, theme, view } = Route.useSearch();
  return (
    <HabitsPreview key={take} take={take} theme={theme} view={view ?? "page"} />
  );
}
