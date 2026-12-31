import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createFileRoute, redirect } from "@tanstack/react-router";
import { useEffect, useLayoutEffect, useState } from "react";
import { AppShell } from "@/components/layout/AppShell";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { DailyFoodLog } from "@/components/nutrition/DailyFoodLog";
import {
  dayFixture,
  FIXTURE_DAY,
  FIXTURE_USER,
  profileFixture,
  projectFixtures,
  storeOutboxFixture,
  taskFixtures,
  weekFixture,
} from "@/components/outbox/outbox-fixture";
import { RefusedRows } from "@/components/outbox/WaitingRows";
import { taskKeys } from "@/components/tasks/api";
import { TasksPage } from "@/components/tasks/TasksPage";
import { useTheme } from "@/components/theme/theme-provider";
import { outbox } from "@/lib/outbox/outbox";

/** What waits to be sent: `?page=food|tasks`, `?refused=1`, `?theme=light`. */
export const Route = createFileRoute("/preview/outbox")({
  validateSearch: (search: Record<string, unknown>) => ({
    theme: search.theme === "light" ? ("light" as const) : ("dark" as const),
    page: search.page === "tasks" ? ("tasks" as const) : ("food" as const),
    refused: Boolean(search.refused),
  }),
  beforeLoad: () => {
    if (import.meta.env.PROD) {
      throw redirect({ to: "/" });
    }
  },
  component: PreviewOutbox,
});

const TODAY_VIEW = { kind: "today" } as const;

/** Every answer the pages ask for, as there is no server behind a preview. */
function filledClient(): QueryClient {
  const client = new QueryClient({
    defaultOptions: { queries: { staleTime: Infinity, retry: false } },
  });
  const answers: Array<[readonly unknown[], unknown]> = [
    [["nutrition-day", FIXTURE_DAY], dayFixture],
    [["nutrition-week", weekFixture.start], weekFixture],
    [taskKeys.projects, projectFixtures],
    [taskKeys.sections, []],
    [taskKeys.labels, []],
    [taskKeys.filters, []],
    [taskKeys.viewOptions, []],
    [taskKeys.list(TODAY_VIEW, FIXTURE_DAY), taskFixtures],
    [taskKeys.list(TODAY_VIEW, FIXTURE_DAY, true), []],
  ];
  for (const [key, data] of answers) {
    client.setQueryData(key, data);
  }
  return client;
}

function PreviewOutbox() {
  const { theme, page, refused } = Route.useSearch();
  const { setTheme } = useTheme();
  const [client] = useState(filledClient);
  useLayoutEffect(() => {
    document.documentElement.classList.remove("light", "dark");
    document.documentElement.classList.add(theme);
    localStorage.setItem("theme", theme);
    setTheme(theme);
  }, [setTheme, theme]);
  useEffect(() => {
    const clear = storeOutboxFixture(refused);
    // Nobody can say who is signed in, so nothing is ever sent from here.
    const close = outbox.open(FIXTURE_USER, async () => undefined);
    return () => {
      close();
      clear();
    };
  }, [refused]);

  return (
    <QueryClientProvider client={client}>
      <DocumentTitle parts={["Waiting to be sent"]} />
      <AppShell
        notifications={false}
        pageName={page === "tasks" ? "Tasks" : "Health"}
        search={false}
        streak={false}
      >
        <RefusedRows />
        {page === "tasks" ? (
          <TasksPage
            onNavigate={() => undefined}
            today={FIXTURE_DAY}
            view={TODAY_VIEW}
          />
        ) : (
          <DailyFoodLog
            date={FIXTURE_DAY}
            onDateChange={() => undefined}
            profile={profileFixture}
          />
        )}
      </AppShell>
    </QueryClientProvider>
  );
}
