import {
  type HistoryState,
  Link,
  useRouterState,
} from "@tanstack/react-router";
import {
  Activity,
  ChevronLeft,
  HeartPulse,
  Home,
  type LucideIcon,
  Menu,
  Plus,
} from "lucide-react";
import {
  createContext,
  type CSSProperties,
  type MouseEvent,
  type ReactNode,
  useContext,
} from "react";
import { AppSidebar, type NavSection } from "@/components/app-sidebar";
import { CommandMenu } from "@/components/command-menu/CommandMenu";
import { NotificationBell } from "@/components/notifications/NotificationBell";
import { StreakButton } from "@/components/streak/StreakButton";
import { ThemeToggle } from "@/components/theme/theme-toggle";
import {
  SidebarInset,
  SidebarProvider,
  SidebarTrigger,
  useSidebar,
} from "@/components/ui/sidebar";
import type { ParentPage } from "@/components/layout/page-location";
import { useAuth } from "@/lib/auth/use-auth";
import type { HealthSearch } from "@/lib/health/page-search";
import { initialSidebarOpen } from "@/lib/preferences/sidebar-state";
import { cn } from "@/lib/utils";

export const APP_CONTENT_ID = "app-content";

/** Whether this is inside the frame below. */
const InAppShell = createContext(false);

export function useInAppShell(): boolean {
  return useContext(InAppShell);
}

/**
 * The signed-in frame: sidebar, the quick controls (search, notifications,
 * theme), and the page.
 *
 * Phones and tablets get a glass bar with the menu button, the page name and
 * the controls, plus an optional tab bar at the bottom. From `lg` up there is
 * no bar: the controls sit in one glass pill at the top right of the page
 * column, on the title's line, and scroll away with the page. The keep-open
 * button lives in the sidebar header instead.
 *
 * The sidebar starts kept open or collapsed as the `sidebar_state` cookie
 * says.
 *
 * A page inside another page gets a small back link above its title on wide
 * screens. Its row is the pill's row, so the title starts below the pill. A
 * top-level page's `PageHeader` keeps the pill's corner free (see
 * `app.css`); a top-level page without one starts below the pill.
 */
export function AppShell({
  pageName,
  parent = null,
  currentPath,
  search = true,
  notifications = true,
  streak = true,
  tabBar = false,
  extras,
  sections,
  children,
}: {
  /** Shown in the phone bar. */
  pageName: ReactNode;
  /** Desktop back link for a page inside another page. */
  parent?: ParentPage | null;
  /** Marks the active tab in the phone tab bar. */
  currentPath?: string;
  search?: boolean;
  notifications?: boolean;
  streak?: boolean;
  tabBar?: boolean;
  /** Fixed-position extras, such as the install prompt. */
  extras?: ReactNode;
  /** Other sidebar pages than the app's own, for a preview. */
  sections?: NavSection[];
  children: ReactNode;
}) {
  // The search window closes, and forgets its text, for another account.
  const { accountTurn } = useAuth();
  return (
    <SidebarProvider
      defaultOpen={initialSidebarOpen()}
      style={
        {
          "--sidebar-width": "calc(var(--spacing) * 72)",
        } as CSSProperties
      }
    >
      <a className="app-skip-link" href={`#${APP_CONTENT_ID}`}>
        Skip to content
      </a>
      <AppSidebar collapsible="icon" sections={sections} variant="inset" />
      <SidebarInset className="lg:peer-data-[variant=inset]:m-0 lg:peer-data-[variant=inset]:shadow-none">
        <header
          className="app-chrome sticky top-0 z-30 mx-2 mt-[max(0.5rem,env(safe-area-inset-top))] flex min-h-14 shrink-0 items-center gap-2 rounded-[1.25rem] px-3 py-2 max-lg:glass-chrome sm:px-4"
          data-slot="app-chrome"
        >
          <SidebarTrigger className="-ml-2 size-11 lg:hidden" />
          <span className="min-w-0 flex-1 truncate font-semibold text-sm lg:hidden">
            {pageName}
          </span>
          <div
            aria-label="Quick actions"
            className="app-chrome-controls ml-auto flex items-center gap-2"
            role="region"
          >
            {search ? <CommandMenu key={accountTurn} /> : null}
            {search ? (
              <span aria-hidden className="app-chrome-divider" />
            ) : null}
            {streak ? <StreakButton /> : null}
            {notifications ? <NotificationBell /> : null}
            <ThemeToggle />
          </div>
        </header>
        <div
          className="flex min-w-0 flex-1 flex-col gap-4 p-3 pb-28 outline-none sm:p-4 sm:pb-28 lg:page-gutter lg:pt-5 lg:pb-6"
          data-app-content={parent ? "nested" : "top"}
          id={APP_CONTENT_ID}
          tabIndex={-1}
        >
          {parent ? <BackLink parent={parent} /> : null}
          <InAppShell value>{children}</InAppShell>
        </div>
        {tabBar ? <MobileTabBar currentPath={currentPath ?? ""} /> : null}
        {extras}
      </SidebarInset>
    </SidebarProvider>
  );
}

/** "‹ Fitness" above the title, on the pill's row. Wide screens only. */
function BackLink({ parent }: { parent: ParentPage }) {
  const className =
    "-ml-1.5 inline-flex h-8 items-center gap-0.5 rounded-full pr-2.5 pl-1 font-medium text-muted-foreground text-sm transition-colors hover:bg-muted/70 hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/50";
  const content = (
    <>
      <ChevronLeft aria-hidden className="size-4" />
      {parent.label}
    </>
  );
  return (
    <div
      className={cn(
        "app-back-row hidden lg:flex",
        parent.narrow && "mx-auto w-full max-w-[820px]"
      )}
      data-slot="app-back-row"
    >
      {parent.to === "/dashboard/fitness/workouts/$id" ? (
        <Link className={className} params={parent.params} to={parent.to}>
          {content}
        </Link>
      ) : parent.to === "/dashboard/health/recipes/$id" ? (
        <Link className={className} params={parent.params} to={parent.to}>
          {content}
        </Link>
      ) : parent.to === "/dashboard/health" ? (
        <Link
          className={className}
          onClick={
            parent.search.tab === "recipes"
              ? backToList("fromRecipes")
              : undefined
          }
          search={parent.search}
          to={parent.to}
        >
          {content}
        </Link>
      ) : parent.to === "/dashboard/music" ? (
        <Link
          className={className}
          onClick={backToList("fromPlaylists")}
          search={parent.search}
          to={parent.to}
        >
          {content}
        </Link>
      ) : (
        <Link className={className} search={parent.search} to={parent.to}>
          {content}
        </Link>
      )}
    </div>
  );
}

/**
 * A page opened from a list goes back to that list's history entry, so the
 * list keeps its search and place, as with the browser's back. Opened any
 * other way, the link opens the list afresh.
 */
function backToList(key: "fromPlaylists" | "fromRecipes") {
  return (event: MouseEvent<HTMLAnchorElement>) => {
    const state = window.history.state as HistoryState | null;
    if (
      !state?.[key] ||
      event.button !== 0 ||
      event.metaKey ||
      event.ctrlKey ||
      event.shiftKey ||
      event.altKey
    )
      return;
    event.preventDefault();
    window.history.back();
  };
}

type TabItem = {
  title: string;
  url: "/dashboard" | "/dashboard/feed" | "/dashboard/health";
  icon: LucideIcon;
  exact?: boolean;
};

const TABS_BEFORE_LOG: TabItem[] = [
  { title: "Home", url: "/dashboard", icon: Home, exact: true },
  { title: "Feed", url: "/dashboard/feed", icon: Activity },
];
const TABS_AFTER_LOG: TabItem[] = [
  { title: "Health", url: "/dashboard/health", icon: HeartPulse },
];

/** Home, Feed, the log button, Health, and More for every other page. */
function MobileTabBar({ currentPath }: { currentPath: string }) {
  const { openMobile, setOpenMobile } = useSidebar();
  return (
    <nav
      aria-label="Primary"
      className={cn(
        "glass-chrome fixed inset-x-3 z-40 flex h-16 items-center justify-around rounded-full px-1 transition-opacity lg:hidden",
        // The open menu is glass too, and the log button would shine through.
        openMobile && "opacity-0"
      )}
      style={{ bottom: "max(0.65rem, env(safe-area-inset-bottom))" }}
    >
      {TABS_BEFORE_LOG.map((item) => (
        <TabLink currentPath={currentPath} item={item} key={item.title} />
      ))}
      <LogFoodButton />
      {TABS_AFTER_LOG.map((item) => (
        <TabLink currentPath={currentPath} item={item} key={item.title} />
      ))}
      <button
        className="flex min-w-0 flex-1 flex-col items-center gap-0.5 rounded-full px-1 py-1 font-medium text-[11px] text-muted-foreground"
        onClick={() => setOpenMobile(true)}
        type="button"
      >
        <span className="flex size-8 items-center justify-center rounded-full">
          <Menu className="size-4" />
        </span>
        More
      </button>
    </nav>
  );
}

function TabLink({
  item,
  currentPath,
}: {
  item: TabItem;
  currentPath: string;
}) {
  const active = item.exact
    ? currentPath === item.url
    : currentPath.startsWith(item.url);
  return (
    <Link
      className={cn(
        "flex min-w-0 flex-1 flex-col items-center gap-0.5 rounded-full px-1 py-1 font-medium text-[11px] text-muted-foreground",
        active && "text-primary"
      )}
      to={item.url}
    >
      <span
        className={cn(
          "flex size-8 items-center justify-center rounded-full",
          active && "bg-primary/12 text-primary"
        )}
      >
        <item.icon className="size-4" />
      </span>
      {item.title}
    </Link>
  );
}

const HEALTH_PATH = /^\/dashboard\/health\/?$/;

/**
 * Opens Add food at the current hour, from any page. The Food tab logs to the
 * day it shows; everywhere else that day is today.
 */
function LogFoodButton() {
  // Null away from the Food tab, and "" while it shows today.
  const shownDay = useRouterState({
    select: ({ location: { pathname, search } }): string | null => {
      const { tab = "food", date } = search as HealthSearch;
      return HEALTH_PATH.test(pathname) && tab === "food" ? (date ?? "") : null;
    },
  });
  return (
    <div className="flex min-w-0 flex-1 justify-center">
      <Link
        aria-label="Log food"
        className="grid size-13 shrink-0 place-items-center rounded-full bg-primary text-primary-foreground shadow-sm transition-transform focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 active:scale-95"
        // Already there: Back should leave the page, not step through this.
        replace={shownDay !== null}
        search={{
          tab: "food",
          add: true,
          ...(shownDay ? { date: shownDay } : {}),
        }}
        to="/dashboard/health"
      >
        <Plus aria-hidden className="size-6" />
      </Link>
    </div>
  );
}
