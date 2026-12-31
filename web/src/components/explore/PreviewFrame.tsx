/**
 * The signed-in frame around a preview of a page that does not exist yet:
 * the sidebar shows where it would be. Development builds only.
 */
import {
  CircleCheckBig,
  Home,
  ListChecks,
  type LucideIcon,
  NotebookPen,
} from "lucide-react";
import { type ReactNode, useLayoutEffect } from "react";
import { type NavSection, navSections } from "@/components/app-sidebar";
import { AppShell } from "@/components/layout/AppShell";
import type { ParentPage } from "@/components/layout/page-location";
import type {
  PreviewTheme,
  PreviewView,
  Take,
} from "@/components/explore/preview-search";
import { useTheme } from "@/components/theme/theme-provider";

type Page = "habits" | "journal";

const PAGES: Record<Page, { title: string; icon: LucideIcon }> = {
  habits: { title: "Habits", icon: CircleCheckBig },
  journal: { title: "Journal", icon: NotebookPen },
};

/**
 * The app's sidebar with the new page in its first group. A page that lives
 * inside Productivity has no item of its own and marks that one.
 */
function sidebar(
  page: Page,
  take: Take,
  view: PreviewView,
  theme: PreviewTheme,
  inside: boolean
): NavSection[] {
  const [main, ...rest] = navSections;
  const url = `/preview/${page}`;
  const search = { take, theme };
  const items = main!.items.map((item) => {
    if (item.icon === Home) {
      return {
        ...item,
        url,
        search: { ...search, view: "dashboard" },
        active: view === "dashboard",
      };
    }
    return inside && item.icon === ListChecks
      ? { ...item, url, search, active: view === "page" }
      : item;
  });
  return [
    {
      items: inside
        ? items
        : [...items, { ...PAGES[page], url, search, active: view === "page" }],
    },
    ...rest,
  ];
}

export function PreviewFrame({
  page,
  take,
  view,
  theme,
  parent = null,
  children,
}: {
  page: Page;
  take: Take;
  view: PreviewView;
  theme: PreviewTheme;
  parent?: ParentPage | null;
  children: ReactNode;
}) {
  const { setTheme } = useTheme();
  useLayoutEffect(() => {
    document.documentElement.classList.remove("light", "dark");
    document.documentElement.classList.add(theme);
    localStorage.setItem("theme", theme);
    setTheme(theme);
  }, [setTheme, theme]);
  return (
    <AppShell
      currentPath={view === "dashboard" ? "/dashboard" : `/preview/${page}`}
      notifications={false}
      pageName={view === "dashboard" ? "Dashboard" : PAGES[page].title}
      parent={view === "dashboard" ? null : parent}
      search={false}
      sections={sidebar(page, take, view, theme, parent !== null)}
      streak={false}
      tabBar
    >
      {children}
    </AppShell>
  );
}
