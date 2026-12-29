import { createFileRoute, useNavigate } from "@tanstack/react-router";
import { useRef } from "react";
import { MoviesRouteView } from "@/components/watching/MoviesRouteView";
import { isSection, type SectionId } from "@/components/watching/sections";

const ENTRY_ID =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

type MoviesSearch = {
  section?: SectionId;
  detail?: "open";
  entry?: string;
};

export function validateMoviesSearch(
  search: Record<string, unknown>
): MoviesSearch {
  const entry =
    typeof search.entry === "string" && ENTRY_ID.test(search.entry)
      ? search.entry
      : undefined;
  return {
    section:
      typeof search.section === "string" && isSection(search.section)
        ? search.section
        : undefined,
    ...(search.detail === "open" ? { detail: "open" as const } : {}),
    ...(entry ? { entry } : {}),
  };
}

export const Route = createFileRoute("/dashboard/movies")({
  validateSearch: validateMoviesSearch,
  component: MoviesRoute,
});

function MoviesRoute() {
  const search = Route.useSearch();
  const navigate = useNavigate();
  const pushedDetail = useRef(false);
  return (
    <MoviesRouteView
      detailFromRoute={search.detail === "open"}
      entry={search.entry}
      onDetailRoute={(open) => {
        if (open) {
          if (search.detail === "open") {
            return;
          }
          pushedDetail.current = true;
          void navigate({
            to: "/dashboard/movies",
            search: {
              section: search.section,
              detail: "open",
            },
          });
          return;
        }
        if (pushedDetail.current) {
          pushedDetail.current = false;
          window.history.back();
          return;
        }
        if (search.detail === "open") {
          void navigate({
            to: "/dashboard/movies",
            replace: true,
            search: { section: search.section },
          });
        }
      }}
      onNavigate={(location) => {
        void navigate(location);
      }}
      onOpenEntry={(section, entry) => {
        // Changing films keeps one history entry for the open phone panel.
        // Close or Back should return to the list in a single step.
        void navigate({
          to: "/dashboard/movies",
          replace: search.detail === "open",
          search: {
            section,
            ...(search.detail === "open" ? { detail: "open" as const } : {}),
            entry,
          },
        });
      }}
      section={search.section}
    />
  );
}
