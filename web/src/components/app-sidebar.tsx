import { useProvider } from "@/lib/integrations/availability";
import { Link, useRouterState } from "@tanstack/react-router";
import {
  BarChart3,
  Home,
  Plug,
  Settings,
  ShieldCheck,
  Activity,
  Dumbbell,
  HeartPulse,
  ListChecks,
  Music,
  Book,
  Clapperboard,
  type LucideIcon,
  ChevronsLeft,
  ChevronsRight,
} from "lucide-react";
import type { ComponentProps, MouseEvent } from "react";
import { KamilleMark } from "@/components/brand/KamilleMark";
import { NavUser } from "@/components/nav-user";
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  useSidebar,
} from "@/components/ui/sidebar";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import { useIsMac } from "@/hooks/use-is-mac";
import { useAuth } from "@/lib/auth/use-auth";
import { cn } from "@/lib/utils";

type NavItem = {
  title: string;
  url: string;
  icon: LucideIcon;
};

type NavSection = {
  /** Heading shown above the section. The first section has none. */
  label?: string;
  items: NavItem[];
};

export const navSections: NavSection[] = [
  {
    items: [
      { title: "Dashboard", url: "/dashboard", icon: Home },
      { title: "Feed", url: "/dashboard/feed", icon: Activity },
      {
        title: "Productivity",
        url: "/dashboard/productivity",
        icon: ListChecks,
      },
    ],
  },
  {
    label: "Body",
    items: [
      { title: "Fitness", url: "/dashboard/fitness", icon: Dumbbell },
      { title: "Health", url: "/dashboard/health", icon: HeartPulse },
    ],
  },
  {
    label: "Media",
    items: [
      { title: "Music", url: "/dashboard/music", icon: Music },
      { title: "Books", url: "/dashboard/books", icon: Book },
      { title: "Movies & TV", url: "/dashboard/movies", icon: Clapperboard },
    ],
  },
  {
    label: "Insights",
    items: [
      { title: "Analytics", url: "/dashboard/analytics", icon: BarChart3 },
    ],
  },
  {
    label: "Account",
    items: [
      { title: "Integrations", url: "/dashboard/integrations", icon: Plug },
      { title: "Settings", url: "/dashboard/settings", icon: Settings },
    ],
  },
];

export function isMenuItemActive(
  itemUrl: string,
  currentPath: string
): boolean {
  if (itemUrl === "/dashboard") {
    return currentPath === itemUrl;
  }
  if (itemUrl === "/dashboard/settings") {
    return currentPath.startsWith("/dashboard/settings");
  }
  return currentPath.startsWith(itemUrl);
}

/**
 * The keep-open button's icon, in one place. Hover-open shows the first
 * ("Keep sidebar open"); kept open shows the second ("Collapse sidebar").
 * To try another icon, change these two lines (and the import).
 */
const TOGGLE_ICON_HOVER_OPEN = { icon: ChevronsRight, filled: false };
const TOGGLE_ICON_KEPT_OPEN = { icon: ChevronsLeft, filled: false };

/**
 * Beside the wordmark while the sidebar is expanded; not there on the icon
 * rail. When the sidebar has opened over the page on hover or focus, it keeps
 * it open; when kept open, it collapses it to the rail. ⌘B / Ctrl+B toggles
 * the kept state from anywhere.
 */
export function SidebarCollapseButton() {
  const { open, toggleSidebar } = useSidebar();
  const isMac = useIsMac();
  const label = open ? "Collapse sidebar" : "Keep sidebar open";
  const { icon: Icon, filled } = open
    ? TOGGLE_ICON_KEPT_OPEN
    : TOGGLE_ICON_HOVER_OPEN;
  const onClick = (event: MouseEvent<HTMLButtonElement>) => {
    const button = event.currentTarget;
    const hadFocus = document.activeElement === button;
    const sidebar = button.closest<HTMLElement>(
      "[data-slot=sidebar-container]"
    );
    toggleSidebar();
    // Collapsing removes this button; keep keyboard focus in the sidebar.
    if (open && hadFocus) {
      sidebar?.querySelector<HTMLElement>("a[href]")?.focus();
    }
  };
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          aria-expanded={open}
          aria-keyshortcuts="Meta+B Control+B"
          aria-label={label}
          className="grid size-[30px] shrink-0 place-items-center rounded-[8px] border border-transparent text-sidebar-foreground/60 transition-colors hover:border-sidebar-border hover:bg-sidebar-accent hover:text-sidebar-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-sidebar-ring"
          data-peek-only=""
          data-sidebar="collapse"
          data-slot="sidebar-collapse"
          data-state={open ? "kept" : "peek"}
          onClick={onClick}
          type="button"
        >
          <Icon
            aria-hidden
            className="size-[17px]"
            fill={filled ? "currentColor" : "none"}
            strokeWidth={1.75}
          />
        </button>
      </TooltipTrigger>
      <TooltipContent side="bottom">
        {label}
        <kbd className="ml-2 font-sans text-[11px] opacity-70">
          {isMac ? "⌘B" : "Ctrl B"}
        </kbd>
      </TooltipContent>
    </Tooltip>
  );
}

interface AppSidebarProps extends ComponentProps<typeof Sidebar> {
  /** Adds an Admin link at the end. Only for administrators. */
  adminUrl?: string;
}

type DashboardLoaderUser = {
  id: string;
  name: string;
  email: string;
  image?: string | null;
  accountType?: string | null;
};

export function AppSidebar({ adminUrl, className, ...props }: AppSidebarProps) {
  const router = useRouterState();
  const currentPath = router.location.pathname;
  const { user: authUser } = useAuth();
  const spotify = useProvider("spotify");
  const loadedUser = router.matches.find(
    (match) => match.routeId === "/dashboard"
  )?.loaderData as { user?: DashboardLoaderUser } | undefined;
  const sessionUser = loadedUser?.user;
  const user = authUser ?? sessionUser ?? null;
  const { isMobile, setOpenMobile, displayState } = useSidebar();
  const showWordmark = isMobile || displayState !== "collapsed";

  const sections = adminUrl
    ? navSections.map((section) =>
        section.label === "Account"
          ? {
              ...section,
              items: [
                ...section.items,
                { title: "Admin", url: adminUrl, icon: ShieldCheck },
              ],
            }
          : section
      )
    : navSections;

  const closeMobileSidebar = () => {
    if (isMobile) {
      setOpenMobile(false);
    }
  };

  return (
    <Sidebar
      aria-label="Main"
      role="navigation"
      {...props}
      className={className}
    >
      <SidebarHeader className="gap-0 px-[14px] pt-4 pb-0 transition-[padding] duration-200 ease-linear group-data-[collapsible=icon]:px-1 motion-reduce:transition-none">
        <div className="flex w-full items-center gap-2 px-1 pt-0.5 pb-1.5">
          <Link
            aria-label={showWordmark ? undefined : "Kamille"}
            className={cn(
              "flex min-w-0 flex-1 items-center gap-2.5 rounded-[9px] text-sidebar-foreground no-underline outline-none focus-visible:ring-2 focus-visible:ring-sidebar-ring",
              !showWordmark && "flex-none"
            )}
            onClick={closeMobileSidebar}
            to="/dashboard"
          >
            <KamilleMark />
            {showWordmark ? (
              <span className="truncate font-semibold text-base leading-5 tracking-tight">
                Kamille
              </span>
            ) : null}
          </Link>
          {isMobile || !showWordmark ? null : <SidebarCollapseButton />}
        </div>
      </SidebarHeader>
      <SidebarContent>
        {sections.map((section, index) => (
          <SidebarGroup
            className={cn("py-1", index === 0 && "pt-2")}
            key={section.label ?? "main"}
          >
            {section.label ? (
              <SidebarGroupLabel className="px-2 font-semibold text-[11px] text-muted-foreground uppercase tracking-wider">
                {section.label}
              </SidebarGroupLabel>
            ) : null}
            <SidebarGroupContent>
              <SidebarMenu aria-label={section.label}>
                {section.items.map((item) => {
                  if (item.url === "/dashboard/music" && !spotify) return null;
                  const isActive = isMenuItemActive(item.url, currentPath);
                  const label = (
                    <>
                      <item.icon />
                      <span className="group-data-[collapsible=icon]:hidden">
                        {item.title}
                      </span>
                    </>
                  );
                  return (
                    <SidebarMenuItem key={item.title}>
                      <SidebarMenuButton
                        asChild
                        className="h-11 lg:h-8"
                        isActive={isActive}
                      >
                        <Link onClick={closeMobileSidebar} to={item.url}>
                          {label}
                        </Link>
                      </SidebarMenuButton>
                    </SidebarMenuItem>
                  );
                })}
              </SidebarMenu>
            </SidebarGroupContent>
          </SidebarGroup>
        ))}
      </SidebarContent>
      {user && (
        <SidebarFooter className="border-sidebar-border border-t">
          <NavUser
            user={{
              name: user.name,
              email: user.email,
              avatar: user.image || "",
            }}
          />
        </SidebarFooter>
      )}
    </Sidebar>
  );
}
