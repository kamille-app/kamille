import { createFileRoute, redirect } from "@tanstack/react-router";
import { useLayoutEffect } from "react";
import { AppShell } from "@/components/layout/AppShell";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { RecentMediaBox } from "@/components/dashboard/RecentMedia";
import { designMedia, DESIGN_NOW } from "@/components/dashboard/media-fixture";
import { useTheme } from "@/components/theme/theme-provider";

type PreviewTheme = "dark" | "light";

function previewTheme(value: unknown): PreviewTheme {
  return value === "light" ? "light" : "dark";
}

export const Route = createFileRoute("/preview/dashboard")({
  validateSearch: (search: Record<string, unknown>) => ({
    theme: previewTheme(search.theme),
    frame: search.frame === "card" ? ("card" as const) : undefined,
  }),
  beforeLoad: () => {
    if (import.meta.env.PROD) {
      throw redirect({ to: "/" });
    }
  },
  component: PreviewDashboard,
});

function PreviewDashboard() {
  const { theme, frame } = Route.useSearch();
  const { setTheme } = useTheme();
  useLayoutEffect(() => {
    document.documentElement.classList.remove("light", "dark");
    document.documentElement.classList.add(theme);
    localStorage.setItem("theme", theme);
    setTheme(theme);
  }, [setTheme, theme]);

  const card = (
    <RecentMediaBox data={designMedia(DESIGN_NOW)} now={DESIGN_NOW} />
  );
  if (frame === "card") {
    return (
      <div style={{ width: 985 }}>
        <DocumentTitle parts={["Dashboard"]} />
        {card}
      </div>
    );
  }

  return (
    <>
      <DocumentTitle parts={["Dashboard"]} />
      <AppShell
        notifications={false}
        pageName="Dashboard"
        search={false}
        streak={false}
      >
        {card}
      </AppShell>
    </>
  );
}
