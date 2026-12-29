import {
  createFileRoute,
  lazyRouteComponent,
  useNavigate,
} from "@tanstack/react-router";
import { Suspense, useCallback } from "react";
import { GithubPanelSkeleton } from "@/components/github/GithubPanelSkeleton";
import { FadeIn } from "@/components/motion/FadeIn";
import { LinkedTaskDialog } from "@/components/tasks/LinkedTaskDialog";
import { TasksPage } from "@/components/tasks/TasksPage";
import { useLocalToday } from "@/hooks/use-local-today";
import {
  PRODUCTIVITY_PATH,
  compactSearch,
  parseProductivityTab,
  toTaskView,
  toTasksSearch,
  validateProductivitySearch,
  type ProductivitySearch,
} from "@/lib/tasks/page-search";

export const Route = createFileRoute("/dashboard/productivity/")({
  validateSearch: validateProductivitySearch,
  loader: async () => {
    try {
      const response = await fetch("/api/integrations/github/available", {
        mode: "same-origin",
        credentials: "same-origin",
        cache: "no-store",
        redirect: "error",
      });
      if (!response.ok) return { github: false };
      const data: unknown = await response.json();
      return {
        github:
          !!data &&
          typeof data === "object" &&
          "available" in data &&
          data.available === true,
      };
    } catch {
      return { github: false };
    }
  },
  component: ProductivityRoute,
});

/** GitHub brings the chart library, which the Tasks views do not need. */
const GithubPanel = lazyRouteComponent(
  () => import("@/components/github/GithubPanel"),
  "GithubPanel"
);

function ProductivityRoute() {
  const search = Route.useSearch();
  const { github } = Route.useLoaderData();
  const navigate = useNavigate();
  const today = useLocalToday();
  const tab = github ? parseProductivityTab(search.tab) : "tasks";
  const view = toTaskView(search);
  const closeLinkedTask = useCallback(
    () =>
      navigate({
        to: PRODUCTIVITY_PATH,
        search: (previous: ProductivitySearch) =>
          compactSearch({ ...previous, task: undefined }),
        replace: true,
      }),
    [navigate]
  );

  // The page's title is the view's name, as in Todoist, so GitHub is a
  // place in the Tasks sidebar rather than a tab above it.
  return (
    <div className="flex min-w-0 flex-1 flex-col gap-6">
      <TasksPage
        github={
          github
            ? {
                selected: tab === "github",
                onSelect: () =>
                  navigate({
                    to: PRODUCTIVITY_PATH,
                    search: compactSearch({
                      ...search,
                      task: undefined,
                      tab: "github" as const,
                    }),
                  }),
                panel: (
                  <FadeIn>
                    <Suspense fallback={<GithubPanelSkeleton />}>
                      <GithubPanel />
                    </Suspense>
                  </FadeIn>
                ),
              }
            : undefined
        }
        onNavigate={(next) =>
          navigate({ to: PRODUCTIVITY_PATH, search: toTasksSearch(next) })
        }
        today={today}
        view={view}
      />
      {search.task && tab === "tasks" ? (
        <LinkedTaskDialog
          onClose={closeLinkedTask}
          taskId={search.task}
          today={today}
        />
      ) : null}
    </div>
  );
}
