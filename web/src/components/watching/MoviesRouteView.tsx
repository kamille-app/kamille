import { MoviesPage } from "@/components/watching/MoviesPage";
import { moviesSectionSearch } from "@/components/watching/model";
import { type SectionId } from "@/components/watching/sections";

export function MoviesRouteView({
  section,
  entry,
  detailFromRoute,
  onDetailRoute,
  onNavigate,
  onOpenEntry,
}: {
  section?: SectionId;
  entry?: string;
  detailFromRoute?: boolean;
  onDetailRoute?: (open: boolean) => void;
  onNavigate: (location: ReturnType<typeof moviesSectionSearch>) => void;
  onOpenEntry?: (section: SectionId, entry: string) => void;
}) {
  return (
    <MoviesPage
      detailFromRoute={detailFromRoute}
      entryId={entry}
      onDetailRoute={onDetailRoute}
      onOpenEntry={onOpenEntry}
      onSectionChange={(next) => onNavigate(moviesSectionSearch(next))}
      section={section ?? "diary"}
    />
  );
}
