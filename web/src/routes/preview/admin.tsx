import {
  createFileRoute,
  Outlet,
  redirect,
  retainSearchParams,
  useRouterState,
} from "@tanstack/react-router";
import { useLayoutEffect } from "react";
import { AdminSampleProvider } from "@/components/admin/AdminPreview";
import { ADMIN_PATHS } from "@/components/admin/paths";
import { AppShell } from "@/components/layout/AppShell";
import { useTheme } from "@/components/theme/theme-provider";

/** `?theme=light` and `?state=quiet`, a day without problems. */
export const Route = createFileRoute("/preview/admin")({
  validateSearch: (
    search: Record<string, unknown>
  ): { theme?: "light"; state?: "quiet" } => ({
    ...(search.theme === "light" ? { theme: "light" as const } : {}),
    ...(search.state === "quiet" ? { state: "quiet" as const } : {}),
  }),
  // The links between the pages keep both.
  search: { middlewares: [retainSearchParams(["theme", "state"])] },
  beforeLoad: () => {
    if (import.meta.env.PROD) {
      throw redirect({ to: "/" });
    }
  },
  component: PreviewAdmin,
});

function PreviewAdmin() {
  const { theme = "dark", state } = Route.useSearch();
  const { setTheme } = useTheme();
  const pathname = useRouterState({ select: (s) => s.location.pathname });
  useLayoutEffect(() => {
    document.documentElement.classList.remove("light", "dark");
    document.documentElement.classList.add(theme);
    localStorage.setItem("theme", theme);
    setTheme(theme);
  }, [setTheme, theme]);

  return (
    <AppShell
      adminUrl={ADMIN_PATHS.overview}
      currentPath={pathname}
      notifications={false}
      pageName="Admin"
      search={false}
      streak={false}
      tabBar
    >
      <AdminSampleProvider key={state ?? "busy"} quiet={state === "quiet"}>
        <Outlet />
      </AdminSampleProvider>
    </AppShell>
  );
}
