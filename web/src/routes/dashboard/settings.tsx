import {
  createFileRoute,
  Link,
  Outlet,
  useRouterState,
} from "@tanstack/react-router";
import { ChevronLeft } from "lucide-react";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import { SettingsNav } from "@/components/settings/SettingsNav";
import { settingsPageForPath } from "@/components/settings/settings-index";
import { useSettingsAnchor } from "@/components/settings/useSettingsAnchor";
import { useSectionNavCollapsed } from "@/components/section-nav/useSectionNavCollapsed";
import { cn } from "@/lib/utils";

export const Route = createFileRoute("/dashboard/settings")({
  component: SettingsLayout,
});

function SettingsLayout() {
  const location = useRouterState({ select: (state) => state.location });
  const currentPath = location.pathname.replace(/\/+$/, "");
  const isIndex = currentPath === "/dashboard/settings";
  const nav = useSectionNavCollapsed();
  const page = settingsPageForPath(currentPath);

  useSettingsAnchor(location.hash, currentPath);

  return (
    <div className="flex min-w-0 flex-1 flex-col space-y-4">
      <DocumentTitle parts={page ? [page.label, "Settings"] : ["Settings"]} />
      <div className={cn(!isIndex && "hidden md:block")}>
        <PageHeader
          subtitle="Manage your account settings and preferences"
          title="Settings"
        />
      </div>

      <div className="flex min-w-0 flex-1 gap-8">
        {/* Side menu on desktop; the whole first screen on phones. */}
        <aside
          className={cn(
            "w-full md:block md:shrink-0",
            nav.collapsed ? "md:w-10" : "md:w-60",
            isIndex ? "block" : "hidden"
          )}
        >
          <div className="md:sticky md:top-20 lg:top-5">
            <div className="md:hidden">
              <SettingsNav currentPath={currentPath} variant="menu" />
            </div>
            <div className="hidden md:block">
              <SettingsNav
                collapsed={nav.collapsed}
                currentPath={currentPath}
                onCollapsedChange={nav.setCollapsed}
                variant="sidebar"
              />
            </div>
          </div>
        </aside>

        <div
          className={cn(
            "min-w-0 flex-1 space-y-4",
            isIndex && "hidden md:block"
          )}
        >
          {page ? (
            <div className="space-y-1 md:hidden">
              <Link
                className="-ml-2 inline-flex min-h-11 items-center gap-1 rounded-full px-2 text-muted-foreground text-sm hover:text-foreground"
                to="/dashboard/settings"
              >
                <ChevronLeft className="h-4 w-4" />
                Settings
              </Link>
              <PageHeader subtitle={page.description} title={page.label} />
            </div>
          ) : null}
          <Outlet />
        </div>
      </div>
    </div>
  );
}
