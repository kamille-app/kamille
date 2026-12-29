import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  resetSidebarOpenMemory,
  writeSidebarOpenCookie,
} from "@/lib/preferences/sidebar-state";
import { AppShell } from "./AppShell";
import { parentPageFor } from "./page-location";

const router = vi.hoisted(() => ({
  state: {
    location: {
      pathname: "/dashboard",
      search: {} as Record<string, unknown>,
    },
  },
}));

vi.mock("@tanstack/react-router", () => ({
  useRouterState: ({ select }: { select: (state: unknown) => unknown }) =>
    select(router.state),
  Link: ({
    to,
    params,
    search,
    replace,
    children,
    ...rest
  }: {
    to: string;
    replace?: boolean;
    params?: Record<string, string>;
    search?: Record<string, string>;
    children?: React.ReactNode;
  }) => {
    let href = to;
    for (const [key, value] of Object.entries(params ?? {})) {
      href = href.replace(`$${key}`, value);
    }
    const query = new URLSearchParams(search ?? {}).toString();
    return (
      <a
        data-replace={replace}
        href={query ? `${href}?${query}` : href}
        {...rest}
      >
        {children}
      </a>
    );
  },
}));

const auth = vi.hoisted(() => ({ accountTurn: 0 }));
vi.mock("@/lib/auth/use-auth", () => ({ useAuth: () => auth }));

vi.mock("@/components/app-sidebar", async () => {
  const { useSidebar } = await import("@/components/ui/sidebar");
  return {
    AppSidebar: () => {
      const { state } = useSidebar();
      return <nav aria-label="Sidebar" data-kept={state} />;
    },
  };
});
vi.mock("@/components/command-menu/CommandMenu", () => ({
  CommandMenu: () => (
    <button data-app-chrome="search" type="button">
      Search and commands
    </button>
  ),
}));
vi.mock("@/components/streak/StreakButton", () => ({
  StreakButton: () => (
    <button data-app-chrome="streak" type="button">
      Daily streak
    </button>
  ),
}));
vi.mock("@/components/notifications/NotificationBell", () => ({
  NotificationBell: () => (
    <button data-app-chrome="icon" type="button">
      Notifications
    </button>
  ),
}));
vi.mock("@/components/theme/theme-toggle", () => ({
  ThemeToggle: () => (
    <button data-app-chrome="icon" type="button">
      Toggle theme
    </button>
  ),
}));

function setWidth(width: number) {
  Object.defineProperty(window, "innerWidth", {
    configurable: true,
    value: width,
  });
  window.matchMedia = (query: string) =>
    ({
      matches: false,
      media: query,
      onchange: null,
      addListener: () => {},
      removeListener: () => {},
      addEventListener: () => {},
      removeEventListener: () => {},
      dispatchEvent: () => false,
    }) as MediaQueryList;
}

describe("AppShell", () => {
  beforeEach(() => {
    setWidth(1280);
    document.cookie = "sidebar_state=; max-age=0; path=/";
    router.state.location = { pathname: "/dashboard", search: {} };
    resetSidebarOpenMemory();
  });

  it("starts the search window over for another account, and nothing else", () => {
    const shell = () => <AppShell pageName="Feed">{null}</AppShell>;
    const { rerender } = render(shell());
    const search = screen.getByRole("button", { name: /^Search/ });
    const sidebar = screen.getByRole("navigation", { name: "Sidebar" });
    rerender(shell());
    expect(screen.getByRole("button", { name: /^Search/ })).toBe(search);
    auth.accountTurn = 1;
    rerender(shell());
    expect(screen.getByRole("button", { name: /^Search/ })).not.toBe(search);
    expect(screen.getByRole("navigation", { name: "Sidebar" })).toBe(sidebar);
    auth.accountTurn = 0;
  });

  it("starts the sidebar open without a saved choice", () => {
    render(
      <AppShell pageName="Feed">
        <p>Feed</p>
      </AppShell>
    );
    expect(
      screen.getByRole("navigation", { name: "Sidebar" }).dataset.kept
    ).toBe("expanded");
  });

  it("starts the sidebar collapsed from the browser cookie", () => {
    document.cookie = "sidebar_state=false; path=/";
    render(
      <AppShell pageName="Feed">
        <p>Feed</p>
      </AppShell>
    );
    expect(
      screen.getByRole("navigation", { name: "Sidebar" }).dataset.kept
    ).toBe("collapsed");
  });

  it("prefers this tab's choice when another tab changes the cookie", () => {
    writeSidebarOpenCookie(false);
    document.cookie = "sidebar_state=true; path=/";
    render(
      <AppShell pageName="Feed">
        <p>Feed</p>
      </AppShell>
    );
    expect(
      screen.getByRole("navigation", { name: "Sidebar" }).dataset.kept
    ).toBe("collapsed");
  });

  it("shows a back link to the parent on a page inside another page", () => {
    render(
      <AppShell
        pageName="Workout"
        parent={parentPageFor("/dashboard/fitness/workouts/w1")}
      >
        <h1>Upper body</h1>
      </AppShell>
    );
    const back = screen.getByRole("link", { name: "Fitness" });
    expect(back.getAttribute("href")).toBe("/dashboard/fitness");
    expect(back.closest("[data-slot=app-back-row]")).toBeTruthy();
    expect(
      document
        .querySelector("[data-app-content]")
        ?.getAttribute("data-app-content")
    ).toBe("nested");
  });

  it("links editing a workout back to that workout", () => {
    render(
      <AppShell
        pageName="Fitness"
        parent={parentPageFor("/dashboard/fitness/log/w1")}
      >
        <h1>Edit workout</h1>
      </AppShell>
    );
    expect(
      screen.getByRole("link", { name: "Workout" }).getAttribute("href")
    ).toBe("/dashboard/fitness/workouts/w1");
  });

  it("shows no back link on a top-level page", () => {
    render(
      <AppShell pageName="Feed" parent={parentPageFor("/dashboard/feed")}>
        <h1>Activity Feed</h1>
      </AppShell>
    );
    expect(document.querySelector("[data-slot=app-back-row]")).toBeNull();
    expect(screen.queryAllByRole("link")).toHaveLength(1);
    expect(screen.getByRole("link").textContent).toBe("Skip to content");
    expect(
      document
        .querySelector("[data-app-content]")
        ?.getAttribute("data-app-content")
    ).toBe("top");
  });

  it("groups search, streak, notifications and theme in one labelled region", () => {
    render(
      <AppShell pageName="Feed">
        <h1>Activity Feed</h1>
      </AppShell>
    );
    const region = screen.getByRole("region", { name: "Quick actions" });
    expect(
      Array.from(region.querySelectorAll("button")).map((b) => b.textContent)
    ).toEqual([
      "Search and commands",
      "Daily streak",
      "Notifications",
      "Toggle theme",
    ]);
    expect(region.querySelector(".app-chrome-divider")).toBeTruthy();
  });

  it("keeps only the theme button when the others are off", () => {
    render(
      <AppShell
        notifications={false}
        pageName="Dashboard"
        search={false}
        streak={false}
      >
        <p>Card</p>
      </AppShell>
    );
    const region = screen.getByRole("region", { name: "Quick actions" });
    expect(region.querySelectorAll("button")).toHaveLength(1);
    expect(region.querySelector(".app-chrome-divider")).toBeNull();
  });

  it("keeps the phone bar: menu button, page name and tab bar", () => {
    setWidth(390);
    render(
      <AppShell currentPath="/dashboard/feed" pageName="Feed" tabBar>
        <h1>Activity Feed</h1>
      </AppShell>
    );
    const bar = document.querySelector("[data-slot=app-chrome]");
    expect(bar?.className).toContain("max-lg:glass-chrome");
    const menu = screen.getByRole("button", { name: "Toggle Sidebar" });
    expect(bar?.contains(menu)).toBe(true);
    expect(menu.className).toContain("lg:hidden");
    expect(bar?.textContent).toContain("Feed");
    const tabs = screen.getByRole("navigation", { name: "Primary" });
    expect(tabs.className).toContain("lg:hidden");
    expect(
      Array.from(tabs.querySelectorAll("a")).map((a) => a.textContent)
    ).toEqual(["Home", "Feed", "", "Health"]);
    // Every other page, Fitness included, is under More.
    expect(tabs.querySelector("button")?.textContent).toBe("More");
  });

  function logButton(pathname: string, search: Record<string, unknown> = {}) {
    router.state.location = { pathname, search };
    render(
      <AppShell currentPath={pathname} pageName="Page" tabBar>
        <h1>Page</h1>
      </AppShell>
    );
    return screen.getByRole("link", { name: "Log food" });
  }

  it("logs food to today from any page", () => {
    const button = logButton("/dashboard/feed");
    expect(button.getAttribute("href")).toBe(
      "/dashboard/health?tab=food&add=true"
    );
    expect(button.dataset.replace).toBe("false");
  });

  it("logs food to the day the Food tab shows", () => {
    const button = logButton("/dashboard/health/", {
      tab: "food",
      date: "2026-12-22",
    });
    expect(button.getAttribute("href")).toBe(
      "/dashboard/health?tab=food&add=true&date=2026-12-22"
    );
    expect(button.dataset.replace).toBe("true");
  });

  it("logs food to today from another Health tab, whatever day Food was on", () => {
    const button = logButton("/dashboard/health", {
      tab: "strategy",
      date: "2026-12-22",
    });
    expect(button.getAttribute("href")).toBe(
      "/dashboard/health?tab=food&add=true"
    );
  });

  it("opens Health from the tab bar, on its Food tab, and keeps it active on My foods", () => {
    setWidth(390);
    render(
      <AppShell
        currentPath="/dashboard/health/foods"
        pageName="My foods"
        tabBar
      >
        <h1>My foods</h1>
      </AppShell>
    );
    const tabs = screen.getByRole("navigation", { name: "Primary" });
    const health = Array.from(tabs.querySelectorAll("a")).find(
      (a) => a.textContent === "Health"
    );
    // No tab in the address: Health opens on Food, one tap from "+ Log".
    expect(health?.getAttribute("href")).toBe("/dashboard/health");
    expect(health?.className).toContain("text-primary");
  });

  it("links My foods back to the Food tab of Health", () => {
    render(
      <AppShell
        pageName="My foods"
        parent={parentPageFor("/dashboard/health/foods")}
      >
        <h1>My foods</h1>
      </AppShell>
    );
    const back = screen.getByRole("link", { name: "Health" });
    expect(back.getAttribute("href")).toBe("/dashboard/health?tab=food");
    expect(back.closest("[data-slot=app-back-row]")).toBeTruthy();
  });

  it("leaves the tab bar out when asked", () => {
    render(
      <AppShell pageName="Sam Chen">
        <p>Profile</p>
      </AppShell>
    );
    expect(screen.queryByRole("navigation", { name: "Primary" })).toBeNull();
  });

  it("skips to the page content", () => {
    render(
      <AppShell pageName="Feed">
        <h1>Activity Feed</h1>
      </AppShell>
    );
    const skip = screen.getByRole("link", { name: "Skip to content" });
    const target = document.getElementById(skip.getAttribute("href")!.slice(1));
    expect(target?.tabIndex).toBe(-1);
    expect(target?.textContent).toContain("Activity Feed");
  });
});
