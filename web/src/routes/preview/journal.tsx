import { createFileRoute, redirect } from "@tanstack/react-router";
import {
  previewDay,
  type PreviewSearch,
  previewTake,
  previewTheme,
  previewView,
} from "@/components/explore/preview-search";
import { JournalPreview } from "@/components/journal/JournalPreview";

export const Route = createFileRoute("/preview/journal")({
  validateSearch: (
    search: Record<string, unknown>
  ): PreviewSearch & { day?: string } => ({
    take: previewTake(search.take),
    theme: previewTheme(search.theme),
    view: previewView(search.view),
    day: previewDay(search.day),
  }),
  beforeLoad: () => {
    if (import.meta.env.PROD) {
      throw redirect({ to: "/" });
    }
  },
  component: PreviewJournal,
});

function PreviewJournal() {
  const { take, theme, view, day } = Route.useSearch();
  return (
    <JournalPreview
      day={day}
      key={take}
      take={take}
      theme={theme}
      view={view ?? "page"}
    />
  );
}
