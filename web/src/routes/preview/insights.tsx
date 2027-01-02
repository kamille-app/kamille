import { createFileRoute, redirect } from "@tanstack/react-router";
import { useLayoutEffect, useMemo } from "react";
import {
  sampleInsights,
  type SampleKind,
} from "@/components/insights/insights-fixture";
import { InsightsPage } from "@/components/insights/InsightsPage";
import { AppShell } from "@/components/layout/AppShell";
import { useTheme } from "@/components/theme/theme-provider";

type PreviewTheme = "dark" | "light";

function previewTheme(value: unknown): PreviewTheme {
  return value === "light" ? "light" : "dark";
}

/**
 * A page that puts areas next to each other, with made-up data. `data=few` is
 * someone sixteen days in, and `data=food` someone without a strap, workouts
 * or films.
 */
export const Route = createFileRoute("/preview/insights")({
  validateSearch: (
    search: Record<string, unknown>
  ): { theme: PreviewTheme; data?: SampleKind } => ({
    theme: previewTheme(search.theme),
    ...(search.data === "few" || search.data === "food"
      ? { data: search.data }
      : {}),
  }),
  beforeLoad: () => {
    if (import.meta.env.PROD) {
      throw redirect({ to: "/" });
    }
  },
  component: PreviewInsights,
});

function PreviewInsights() {
  const { theme, data: kind = "full" } = Route.useSearch();
  const { setTheme } = useTheme();
  useLayoutEffect(() => {
    document.documentElement.classList.remove("light", "dark");
    document.documentElement.classList.add(theme);
    localStorage.setItem("theme", theme);
    setTheme(theme);
  }, [setTheme, theme]);
  const data = useMemo(() => sampleInsights(kind), [kind]);

  return (
    <AppShell
      notifications={false}
      pageName="Insights"
      search={false}
      streak={false}
    >
      <InsightsPage data={data} key={kind} />
      <p className="pt-4 text-muted-foreground text-xs">
        Preview. Every number on this page is made up.
      </p>
    </AppShell>
  );
}
