import { createFileRoute, redirect } from "@tanstack/react-router";
import { useLayoutEffect } from "react";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { NotificationBell } from "@/components/notifications/NotificationBell";
import { useTheme } from "@/components/theme/theme-provider";
import { notificationFixture } from "@/lib/notifications/fixture";

type PreviewTheme = "dark" | "light";

function previewTheme(value: unknown): PreviewTheme {
  return value === "light" ? "light" : "dark";
}

export const Route = createFileRoute("/preview/notifications")({
  validateSearch: (search: Record<string, unknown>) => ({
    theme: previewTheme(search.theme),
  }),
  beforeLoad: () => {
    if (import.meta.env.PROD) {
      throw redirect({ to: "/" });
    }
  },
  component: PreviewNotifications,
});

function PreviewNotifications() {
  const { theme } = Route.useSearch();
  const { setTheme } = useTheme();
  useLayoutEffect(() => {
    document.documentElement.classList.remove("light", "dark");
    document.documentElement.classList.add(theme);
    localStorage.setItem("theme", theme);
    setTheme(theme);
  }, [setTheme, theme]);

  return (
    <div className="min-h-screen bg-background text-foreground">
      <DocumentTitle parts={["Notifications"]} />
      <header className="flex h-14 items-center justify-end px-4">
        <NotificationBell previewItems={notificationFixture} />
      </header>
    </div>
  );
}
