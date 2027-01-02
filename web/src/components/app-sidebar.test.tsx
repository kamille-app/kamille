import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { SidebarProvider } from "@/components/ui/sidebar";
import { AppSidebar, isMenuItemActive } from "./app-sidebar";

vi.mock("@tanstack/react-router", () => ({
  Link: ({
    to,
    children,
    className,
    onClick,
    ...rest
  }: {
    to: string;
    children?: React.ReactNode;
    className?: string;
    onClick?: () => void;
    "aria-label"?: string;
  }) => (
    <a href={to} className={className} onClick={onClick} {...rest}>
      {children}
    </a>
  ),
  useRouterState: () => ({
    location: { pathname: "/dashboard" },
    matches: [],
  }),
}));

vi.mock("@/lib/auth/use-auth", () => ({
  useAuth: () => ({ user: null }),
}));

function renderSidebar(defaultOpen: boolean) {
  return render(
    <SidebarProvider defaultOpen={defaultOpen}>
      <AppSidebar collapsible="icon" />
    </SidebarProvider>
  );
}

describe("AppSidebar logo", () => {
  beforeEach(() => {
    Object.defineProperty(window, "innerWidth", {
      configurable: true,
      value: 1280,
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
  });

  it("renders the mark and wordmark, linked to the dashboard", () => {
    renderSidebar(true);
    const logo = screen.getByRole("link", { name: "Kamille" });
    expect(logo.getAttribute("href")).toBe("/dashboard");
    expect(logo.querySelector("[data-slot=kamille-mark]")).toBeTruthy();
    expect(screen.getByText("Kamille")).toBeTruthy();
  });

  it("lists Books immediately after Music", () => {
    renderSidebar(true);
    const labels = screen.getAllByRole("link").map((link) => link.textContent);
    const music = labels.indexOf("Music");
    expect(labels[music + 1]).toBe("Books");
    expect(labels[music + 2]).toBe("Movies & TV");
    expect(
      screen.getByRole("link", { name: "Books" }).getAttribute("href")
    ).toBe("/dashboard/books");
    expect(
      screen.getByRole("link", { name: "Movies & TV" }).getAttribute("href")
    ).toBe("/dashboard/movies");
  });

  it("groups pages under section headings", () => {
    renderSidebar(true);
    const sections = {
      Body: ["Fitness", "Health"],
      Media: ["Music", "Books", "Movies & TV"],
      Insights: ["Analytics"],
      Account: ["Integrations", "Settings"],
    };
    for (const [heading, pages] of Object.entries(sections)) {
      expect(screen.getByText(heading)).toBeTruthy();
      const list = screen.getByRole("list", { name: heading });
      const labels = Array.from(list.querySelectorAll("a")).map(
        (link) => link.textContent
      );
      expect(labels).toEqual(pages);
    }
    const top = Array.from(
      document.querySelectorAll("[data-sidebar=group]")
    )[0];
    expect(top.querySelector("[data-sidebar=group-label]")).toBeNull();
    expect(
      Array.from(top.querySelectorAll("a")).map((link) => link.textContent)
    ).toEqual(["Dashboard", "Feed", "Productivity"]);
    expect(screen.queryByRole("link", { name: "Admin" })).toBeNull();
  });

  it("ends with Admin when it gets the address of the admin pages", () => {
    render(
      <SidebarProvider defaultOpen>
        <AppSidebar adminUrl="/preview/admin" collapsible="icon" />
      </SidebarProvider>
    );
    const admin = screen.getByRole("link", { name: "Admin" });
    expect(admin).toHaveAttribute("href", "/preview/admin");
    expect(screen.getAllByRole("link").at(-1)).toBe(admin);
  });

  it("links Health and keeps it active on My foods", () => {
    renderSidebar(true);
    expect(
      screen.getByRole("link", { name: "Health" }).getAttribute("href")
    ).toBe("/dashboard/health");
    expect(screen.queryByRole("link", { name: "Nutrition" })).toBeNull();
    expect(isMenuItemActive("/dashboard/health", "/dashboard/health")).toBe(
      true
    );
    expect(
      isMenuItemActive("/dashboard/health", "/dashboard/health/foods")
    ).toBe(true);
    expect(
      isMenuItemActive("/dashboard/fitness", "/dashboard/health/foods")
    ).toBe(false);
  });

  it("hides the wordmark when the sidebar is collapsed", () => {
    renderSidebar(false);
    const logo = screen.getByRole("link", { name: "Kamille" });
    expect(logo.querySelector("[data-slot=kamille-mark]")).toBeTruthy();
    expect(screen.queryByText("Kamille")).toBeNull();
  });

  it("has a keep-open button beside the logo when open, not inside its link", () => {
    renderSidebar(true);
    const button = screen.getByRole("button", { name: "Collapse sidebar" });
    expect(button.getAttribute("aria-expanded")).toBe("true");
    expect(button.closest("a")).toBeNull();
    const logo = screen.getByRole("link", { name: "Kamille" });
    expect(logo.parentElement).toBe(button.parentElement);
  });

  it("draws no line under the logo row, open or collapsed", () => {
    for (const open of [true, false]) {
      const { unmount } = renderSidebar(open);
      const row = screen.getByRole("link", { name: "Kamille" }).parentElement!;
      expect(row.className).not.toMatch(/\bborder-b\b/);
      unmount();
    }
  });

  it("leaves the collapse button out of the phone menu", () => {
    Object.defineProperty(window, "innerWidth", {
      configurable: true,
      value: 390,
    });
    renderSidebar(true);
    expect(screen.queryByRole("button", { name: /sidebar/i })).toBeNull();
  });
});
