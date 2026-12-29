import { cleanup, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { DashboardHome, dashboardPrompts } from "./DashboardHome";

vi.mock("@tanstack/react-router", () => ({
  Link: ({
    children,
    to,
    className,
  }: {
    children: ReactNode;
    to: string;
    className?: string;
  }) => (
    <a className={className} href={to}>
      {children}
    </a>
  ),
}));

function renderHome(flags: {
  showIntegrations: boolean;
  showProfile: boolean;
}) {
  return render(
    <DashboardHome
      showIntegrations={flags.showIntegrations}
      showProfile={flags.showProfile}
      week={<p>Week slot</p>}
    />
  );
}

afterEach(() => {
  cleanup();
});

describe("dashboardPrompts", () => {
  it("shows each prompt only when today's conditions say so", () => {
    expect(
      dashboardPrompts({
        accountsLoading: false,
        hasIntegrations: false,
        username: "",
        image: null,
      })
    ).toEqual({ showIntegrations: true, showProfile: true });

    expect(
      dashboardPrompts({
        accountsLoading: true,
        hasIntegrations: false,
        username: "ada",
        image: "https://example.com/a.png",
      })
    ).toEqual({ showIntegrations: false, showProfile: false });

    expect(
      dashboardPrompts({
        accountsLoading: false,
        hasIntegrations: true,
        username: "ada",
        image: null,
      })
    ).toEqual({ showIntegrations: false, showProfile: true });

    expect(
      dashboardPrompts({
        accountsLoading: false,
        hasIntegrations: false,
        username: "ada",
        image: "https://example.com/a.png",
      })
    ).toEqual({ showIntegrations: true, showProfile: false });
  });
});

describe("DashboardHome", () => {
  it("shows both setup prompts", () => {
    renderHome({
      showIntegrations: true,
      showProfile: true,
    });
    expect(screen.getByText("Connect Integrations")).toBeInTheDocument();
    expect(screen.getByText("Complete Your Profile")).toBeInTheDocument();
    expect(
      screen.getByRole("link", { name: /Connect integrations/ })
    ).toHaveAttribute("href", "/dashboard/integrations");
    expect(
      screen.getByRole("link", { name: /Update profile/ })
    ).toHaveAttribute("href", "/dashboard/settings/social");
    expect(screen.queryByText("Quick Links")).not.toBeInTheDocument();
    expect(screen.queryByText("Not today")).not.toBeInTheDocument();
  });

  it("hides a prompt that does not apply", () => {
    renderHome({ showIntegrations: false, showProfile: true });
    expect(screen.queryByText("Connect Integrations")).not.toBeInTheDocument();
    expect(screen.getByText("Complete Your Profile")).toBeInTheDocument();
  });

  it("places recent media after the week", () => {
    render(
      <DashboardHome
        media={<p>Media slot</p>}
        showIntegrations={false}
        showProfile={false}
        week={<p>Week slot</p>}
      />
    );
    const week = screen.getByText("Week slot");
    const media = screen.getByText("Media slot");
    expect(
      week.compareDocumentPosition(media) & Node.DOCUMENT_POSITION_FOLLOWING
    ).toBeTruthy();
  });

  it("omits setup when neither prompt applies", () => {
    renderHome({
      showIntegrations: false,
      showProfile: false,
    });
    expect(screen.queryByText("Connect Integrations")).not.toBeInTheDocument();
    expect(screen.queryByText("Complete Your Profile")).not.toBeInTheDocument();
    expect(
      screen.queryByRole("heading", { name: "Quick Links" })
    ).not.toBeInTheDocument();
    expect(screen.queryByText("View feed")).not.toBeInTheDocument();
  });
});
