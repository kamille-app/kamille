import { createFileRoute, redirect, useNavigate } from "@tanstack/react-router";
import { useRef } from "react";
import { letterboxdDesignScreen } from "@/components/watching/import/LetterboxdImport";
import {
  designMoviesPreview,
  MoviesPage,
} from "@/components/watching/MoviesPage";
import { isSection, type SectionId } from "@/components/watching/sections";

type ImportPreview = "upload" | "matching" | "review" | "done";

type PreviewSearch = {
  section?: SectionId;
  log?: boolean;
  importState?: ImportPreview;
  pick?: string;
  kind?: "movie" | "tv";
  q?: string;
  notice?: boolean;
  detail?: "open";
};

function importPreview(value: unknown): ImportPreview | undefined {
  return value === "upload" ||
    value === "matching" ||
    value === "review" ||
    value === "done"
    ? value
    : undefined;
}

function validatePreviewSearch(search: Record<string, unknown>): PreviewSearch {
  return {
    section:
      typeof search.section === "string" && isSection(search.section)
        ? search.section
        : undefined,
    log: search.log === true || search.log === "true" ? true : undefined,
    importState: importPreview(search.importState),
    pick: typeof search.pick === "string" ? search.pick : undefined,
    kind:
      search.kind === "tv"
        ? "tv"
        : search.kind === "movie"
          ? "movie"
          : undefined,
    q: typeof search.q === "string" ? search.q : undefined,
    notice:
      search.notice === true || search.notice === "true" ? true : undefined,
    ...(search.detail === "open" ? { detail: "open" as const } : {}),
  };
}

export const Route = createFileRoute("/preview/movies")({
  validateSearch: validatePreviewSearch,
  beforeLoad: () => {
    if (import.meta.env.PROD) {
      throw redirect({ to: "/" });
    }
  },
  component: PreviewMovies,
});

function PreviewMovies() {
  const search = Route.useSearch();
  const navigate = useNavigate();
  const pushedDetail = useRef(false);
  const section = search.section ?? "diary";
  const previewSearch = (detail: boolean) => ({
    section: search.section,
    log: search.log,
    importState: search.importState,
    pick: search.pick,
    kind: search.kind,
    q: search.q,
    notice: search.notice,
    ...(detail ? { detail: "open" as const } : {}),
  });
  return (
    <div style={{ width: "100%", minHeight: "100vh" }}>
      <MoviesPage
        detailFromRoute={search.detail === "open"}
        initialDialog={search.log === true}
        initialKind={search.kind ?? "movie"}
        initialQuery={search.q ?? ""}
        onDetailRoute={(open) => {
          if (open) {
            if (search.detail === "open") {
              return;
            }
            pushedDetail.current = true;
            void navigate({
              to: "/preview/movies",
              search: previewSearch(true),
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
              to: "/preview/movies",
              replace: true,
              search: previewSearch(false),
            });
          }
        }}
        onSectionChange={(next) => {
          void navigate({
            to: "/preview/movies",
            search: {
              section: next,
              log: search.log,
              importState: search.importState,
              pick: search.pick,
              kind: search.kind,
              q: search.q,
              notice: search.notice,
            },
          });
        }}
        importScreen={
          section === "import"
            ? letterboxdDesignScreen(search.importState ?? "review")
            : undefined
        }
        pageNotice={search.notice === true}
        preview={{
          ...designMoviesPreview,
          selectedTitle: search.pick ?? designMoviesPreview.selectedTitle,
        }}
        section={section}
      />
    </div>
  );
}
